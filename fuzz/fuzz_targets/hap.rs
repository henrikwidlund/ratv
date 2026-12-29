//! HAP pairing messages from the device. They are read before the session
//! is encrypted. The first byte selects the mode. The target runs pair-setup
//! against the accessory of the library up to M4 one time for each process
//! and keeps the accessory and the session key.
//!
//! With bit 3 clear, the input holds the message. With bit 2 set, the rest
//! is the content of the encrypted part of pair-setup M6: the client starts
//! from the kept session key, and the target encrypts the content for the
//! client, so the client reads it. With bit 2 clear, the low two bits select
//! the mode:
//!
//! - 0 and 1: pair-setup M2, then the SRP step with a fixed PIN, then M4. The next two bytes are
//!   the length of M2 (little-endian), and the bytes after M2 are M4. Mode 1 is transient
//!   pair-setup.
//! - 2: the rest is pair-verify M2.
//! - 3: the rest is the content of the encrypted part of pair-verify M2. The target encrypts it for
//!   the client, so the client reads it.
//!
//! With bit 3 set, the accessory of the library makes the message, so the
//! client reads a valid signature. The low three bits select the mode:
//!
//! - 0 and 1: the client state after M4 comes from the kept session key. In mode 1 it is transient
//!   and ends with the session key. In mode 0 it makes M5.
//! - 2: the accessory answers the pair-verify M1 of the client with M2. The client must accept it.
//!   The input after the change byte (see below) is the M4 part (see below).
//! - 3: the target builds the content of the encrypted part of pair-verify M2 from the two items of
//!   the accessory: the identifier and the signature. The input after the pick byte, the two bytes
//!   of its bit 4 if it is set, and the bytes of the items (see below) is the M4 part (see below).
//! - 4 and 6: the client starts from the kept session key, and the accessory answers its M5 with
//!   M6. The client must give the credentials of the accessory.
//! - 5 and 7: the target builds the content of the encrypted part of pair-setup M6 from the three
//!   items of the accessory: the identifier, the public key and the signature.
//!
//! With bit 3 set, in the modes 2, 4 and 6 the next byte, if it is not 0,
//! changes one byte of the message: the byte is combined with XOR into the
//! byte at the position that the two bytes after it give (little-endian,
//! modulo the length of the message). The client must then reject the
//! message. In mode 2, if that byte is 0, the input after it is the M4 part.
//!
//! With bit 3 set, in the modes 3, 5 and 7 the next byte holds 2 bits for
//! each item, in the order above from bit 0:
//!
//! - 0: the value of the accessory.
//! - 1: a field of the input: one length byte `L`, then `L % 32` bytes, or fewer at the end of the
//!   input.
//! - 2: the value of the accessory with one byte changed. Two input bytes: the position (modulo the
//!   length) and a value that is combined with XOR.
//! - 3: the item is left out.
//!
//! In mode 3, bit 4 of that byte changes one byte of the accessory key in
//! the credentials of the client. Its two input bytes, as for the value 2,
//! come before the items. The client must accept the message if each value
//! is the one of the accessory, and reject it if not.
//!
//! In the modes 2 and 3 the M4 part starts with one byte. With its bit 0
//! set, M4 is the state item of M4 (`06 01 04`) and then the rest of the
//! input. With bit 0 clear, M4 is the rest of the input.
//!
//! A byte that is missing counts as 0.
//!
//! With bit 3 clear, a valid pair-setup M2 in the modes 0 and 1 runs the SRP
//! step, so these runs are slow. The other modes do not run it for each
//! input.
#![no_main]

use std::cell::RefCell;

use libfuzzer_sys::fuzz_target;
use ratv_codec::tlv8::{Tlv8, Writer, tag};
use ratv_hap::accessory::{self, PairSetupServer, PairVerifyServer, TestRng, pair_verify_m2};
use ratv_hap::cipher::open_message;
use ratv_hap::kdf::label;
use ratv_hap::pair_setup::ClientIdentity;
use ratv_hap::{Credentials, SharedSecret, pair_setup, pair_verify};

/// Length of M3: state, SRP public key (384 bytes in two items) and proof
/// (64 bytes).
const M3_LEN: usize = 3 + 4 + 384 + 2 + 64;

/// Long-term secret key of the accessory.
const LTSK: [u8; 32] = [0x22; 32];

/// Key of the accessory for a pair-verify exchange.
const EPHEMERAL: [u8; 32] = [0x33; 32];

const IDENTITY: ClientIdentity<'static> = ClientIdentity {
    id: b"client",
    metadata: None,
};

/// The accessory of the library after pair-setup M4 with the client.
struct Paired {
    device: PairSetupServer,
    /// SRP session key of the two sides.
    key: SharedSecret,
    /// Long-term public key of the accessory.
    ltpk: [u8; 32],
    /// Signature of the accessory in pair-setup M6.
    signature: [u8; 64],
    /// Pair-verify side of the accessory, with the same long-term key.
    verify: PairVerifyServer,
    /// Signature of the accessory in pair-verify M2, for a client that
    /// starts with `TestRng(1)`.
    verify_signature: [u8; 64],
    /// Shared secret of pair-verify, for a client that starts with
    /// `TestRng(1)`.
    verify_secret: SharedSecret,
}

/// Credentials of the client for an accessory with the key `ltpk`.
fn client_credentials(ltpk: [u8; 32]) -> Credentials {
    Credentials::new(
        ltpk,
        [0x11; 32].into(),
        b"device".to_vec(),
        b"client".to_vec(),
    )
}

/// Opens the encrypted part of `msg` and returns the signature in it.
fn signature_in(msg: &[u8], key: &[u8; 32], label: &[u8; 8]) -> [u8; 64] {
    let msg = Tlv8::decode(msg).expect("message of the library");
    let sealed = msg
        .get(tag::ENCRYPTED_DATA)
        .expect("message of the library");
    let sub = open_message(key, label, sealed).expect("message of the library");
    let sub = Tlv8::decode(&sub).expect("message of the library");
    sub.get(tag::SIGNATURE)
        .and_then(|s| s.try_into().ok())
        .expect("signature of the library")
}

thread_local! {
    static PAIRED: RefCell<Paired> = RefCell::new(paired());
}

/// Runs pair-setup up to M4, then one M5 and M6 and one pair-verify exchange
/// for the kept signatures and the kept secret.
fn paired() -> Paired {
    let mut rng = TestRng(1);
    let mut device = PairSetupServer::new(b"device", &LTSK, "1234", [5; 16], &[0xBB; 32]);
    let (m1, state) = pair_setup::start(false);
    let m2 = device.handle(&m1).expect("M1 of the library");
    let need_pin = state.handle_m2(&m2).expect("M2 of the library");
    let (m3, state) = need_pin.submit_pin("1234", &mut rng).expect("valid M2");
    let m4 = device.handle(&m3).expect("M3 of the library");
    let _ = state.handle_m4(&m4).expect("M4 of the library");
    let key = device.srp_key().expect("session key after M3");
    let ltpk = device.ltpk();
    // The signature covers the session key, the identifier and the public
    // key, so it is the same in each M6.
    let (m5, _) = accessory::verified(&key, false).exchange(IDENTITY, &mut rng);
    let m6 = device.handle(&m5).expect("M5 of the library");
    let enc_key = key.derive(
        label::PAIR_SETUP_ENCRYPT_SALT,
        label::PAIR_SETUP_ENCRYPT_INFO,
    );
    let signature = signature_in(&m6, &enc_key, label::PS_MSG06);
    // The accessory never reads a pair-verify M3 here, so the key of the
    // controller is not used.
    let mut verify = PairVerifyServer::new(b"device", &LTSK, b"client", [0; 32], EPHEMERAL);
    // The signature covers the two public keys of the exchange. They are
    // the same for each client that starts with `TestRng(1)`.
    let credentials = client_credentials(ltpk);
    let (m1, state) = pair_verify::start(&credentials, &mut TestRng(1));
    let m2 = verify.handle(&m1).expect("M1 of the library");
    let (_, state) = state.handle_m2(&m2).expect("M2 of the library");
    let m4 = Writer::new().byte(tag::STATE, 4).finish();
    let verify_secret = state.handle_m4(&m4).expect("valid M4");
    let enc_key = verify_secret.derive(
        label::PAIR_VERIFY_ENCRYPT_SALT,
        label::PAIR_VERIFY_ENCRYPT_INFO,
    );
    let verify_signature = signature_in(&m2, &enc_key, label::PV_MSG02);
    Paired {
        device,
        key,
        ltpk,
        signature,
        verify,
        verify_signature,
        verify_secret,
    }
}

/// Changes one byte of `msg` if the first byte of `rest` is not 0. Returns
/// the input after that byte if `msg` is not changed.
fn change<'a>(msg: &mut [u8], rest: &'a [u8]) -> Option<&'a [u8]> {
    let (&xor, rest) = rest.split_first().unwrap_or((&0, &[]));
    if xor == 0 {
        return Some(rest);
    }
    let byte = |i: usize| usize::from(rest.get(i).copied().unwrap_or(0));
    let pos = (byte(0) | byte(1) << 8) % msg.len();
    msg[pos] ^= xor;
    None
}

/// Takes `N` bytes from the start of `data`. A byte that is missing counts
/// as 0.
fn take<const N: usize>(data: &mut &[u8]) -> [u8; N] {
    let mut out = [0; N];
    let (head, rest) = data.split_at(N.min(data.len()));
    out[..head.len()].copy_from_slice(head);
    *data = rest;
    out
}

/// Takes one field from the start of `data`: a length byte `L`, then `L % 32`
/// bytes, or fewer at the end of `data`. Empty when `data` is empty.
fn field<'a>(data: &mut &'a [u8]) -> &'a [u8] {
    let Some((&len, rest)) = data.split_first() else {
        return &[];
    };
    let (field, rest) = rest.split_at(usize::from(len % 32).min(rest.len()));
    *data = rest;
    field
}

/// Adds one item of the content of a message, as the low two bits of `pick`
/// say. `real` is the value of the accessory, 1 to 64 bytes. Clears
/// `same` if the item does not have that value.
fn item(w: Writer, ty: u8, pick: u8, real: &[u8], data: &mut &[u8], same: &mut bool) -> Writer {
    match pick & 3 {
        0 => w.item(ty, real),
        1 => {
            let value = field(data);
            *same &= value == real;
            w.item(ty, value)
        }
        2 => {
            let [pos, xor] = take(data);
            let mut buf = [0; 64];
            let value = &mut buf[..real.len()];
            value.copy_from_slice(real);
            value[usize::from(pos) % real.len()] ^= xor;
            *same &= xor == 0;
            w.item(ty, value)
        }
        _ => {
            *same = false;
            w
        }
    }
}

/// Checks the credentials that the client gives after the M6 of the
/// accessory.
fn check_credentials(credentials: &Credentials, paired: &Paired) {
    assert_eq!(credentials.accessory_id(), b"device");
    assert_eq!(credentials.accessory_ltpk(), &paired.ltpk);
    assert_eq!(credentials.client_id(), b"client");
}

/// Reads the M4 part `data` as pair-verify M4: with bit 0 of the first byte
/// set, the state item of M4 comes before the rest of `data`. The client
/// and the accessory have the same keys for each input, so a secret that
/// the client gives must be the kept one.
fn check_secret(state: pair_verify::AwaitingM4, data: &[u8], paired: &Paired) {
    let (&build, rest) = data.split_first().unwrap_or((&0, &[]));
    let built;
    let m4 = if build & 1 == 0 {
        rest
    } else {
        built = [&[tag::STATE, 1, 4], rest].concat();
        &built
    };
    if let Ok(secret) = state.handle_m4(m4) {
        assert_eq!(secret.as_bytes(), paired.verify_secret.as_bytes());
    }
}

/// Reads messages that the accessory of the library makes (bit 3 of the
/// mode).
fn check_real(paired: &mut Paired, mode: u8, rest: &[u8], rng: &mut TestRng) {
    if mode & 5 == 5 {
        let (_, state) = accessory::verified(&paired.key, false).exchange(IDENTITY, rng);
        let mut data = rest;
        let [pick] = take(&mut data);
        let mut same = true;
        let mut w = Writer::with_capacity(108);
        w = item(w, tag::IDENTIFIER, pick, b"device", &mut data, &mut same);
        w = item(
            w,
            tag::PUBLIC_KEY,
            pick >> 2,
            &paired.ltpk,
            &mut data,
            &mut same,
        );
        w = item(
            w,
            tag::SIGNATURE,
            pick >> 4,
            &paired.signature,
            &mut data,
            &mut same,
        );
        let m6 = paired
            .device
            .pair_setup_m6(&w.finish())
            .expect("session key after M3");
        match state.handle_m6(&m6) {
            Ok(credentials) => {
                assert!(same);
                check_credentials(&credentials, paired);
            }
            Err(_) => assert!(!same),
        }
    } else if mode & 4 != 0 {
        let (m5, state) = accessory::verified(&paired.key, false).exchange(IDENTITY, rng);
        let mut m6 = paired.device.handle(&m5).expect("M5 of the library");
        if change(&mut m6, rest).is_none() {
            assert!(state.handle_m6(&m6).is_err());
            return;
        }
        let credentials = state.handle_m6(&m6).expect("M6 of the library");
        check_credentials(&credentials, paired);
    } else if mode & 3 == 3 {
        let mut data = rest;
        let [pick] = take(&mut data);
        let mut same = true;
        let mut ltpk = paired.ltpk;
        if pick & 0x10 != 0 {
            let [pos, xor] = take(&mut data);
            ltpk[usize::from(pos) % 32] ^= xor;
            same = xor == 0;
        }
        let mut w = Writer::with_capacity(74);
        w = item(w, tag::IDENTIFIER, pick, b"device", &mut data, &mut same);
        w = item(
            w,
            tag::SIGNATURE,
            pick >> 2,
            &paired.verify_signature,
            &mut data,
            &mut same,
        );
        let credentials = client_credentials(ltpk);
        // `rng` is new, so the client has the keys of the kept signature.
        let (m1, state) = pair_verify::start(&credentials, rng);
        let m2 = pair_verify_m2(EPHEMERAL, &m1, &w.finish()).expect("M1 of the library");
        match state.handle_m2(&m2) {
            Ok((_, state)) => {
                assert!(same);
                check_secret(state, data, paired);
            }
            Err(_) => assert!(!same),
        }
    } else if mode & 2 != 0 {
        let credentials = client_credentials(paired.ltpk);
        let (m1, state) = pair_verify::start(&credentials, rng);
        let mut m2 = paired.verify.handle(&m1).expect("M1 of the library");
        let Some(m4) = change(&mut m2, rest) else {
            assert!(state.handle_m2(&m2).is_err());
            return;
        };
        let (_, state) = state.handle_m2(&m2).expect("M2 of the library");
        check_secret(state, m4, paired);
    } else {
        let transient = mode & 1 != 0;
        let verified = accessory::verified(&paired.key, transient);
        assert_eq!(verified.is_transient(), transient);
        if transient {
            let key = verified.into_transient();
            assert_eq!(key.as_bytes(), paired.key.as_bytes());
        } else {
            let _ = verified.exchange(IDENTITY, rng);
        }
    }
}

fuzz_target!(|data: &[u8]| {
    let Some((&mode, msg)) = data.split_first() else {
        return;
    };
    let mut rng = TestRng(1);
    if mode & 8 != 0 {
        PAIRED.with_borrow_mut(|paired| check_real(paired, mode, msg, &mut rng));
    } else if mode & 4 != 0 {
        PAIRED.with_borrow(|paired| {
            let (_, state) = accessory::verified(&paired.key, false).exchange(IDENTITY, &mut rng);
            let m6 = paired
                .device
                .pair_setup_m6(msg)
                .expect("session key after M3");
            // The keys are fixed, so an input can hold the signature of the
            // device.
            if let Ok(credentials) = state.handle_m6(&m6) {
                assert_eq!(credentials.client_id(), b"client");
            }
        });
    } else if mode & 2 == 0 {
        let Some((len, rest)) = msg.split_first_chunk::<2>() else {
            return;
        };
        let (m2, m4) = rest.split_at(usize::from(u16::from_le_bytes(*len)).min(rest.len()));
        let (_, state) = pair_setup::start(mode & 1 != 0);
        let Ok(need_pin) = state.handle_m2(m2) else {
            return;
        };
        let Ok((m3, state)) = need_pin.submit_pin("1234", &mut rng) else {
            return;
        };
        assert_eq!(m3.len(), M3_LEN);
        // Only an input with the proof for this session key passes.
        let Ok(verified) = state.handle_m4(m4) else {
            return;
        };
        assert_eq!(verified.is_transient(), mode & 1 != 0);
        if verified.is_transient() {
            let _ = verified.into_transient();
        } else {
            let _ = verified.exchange(IDENTITY, &mut rng);
        }
    } else {
        // No one has the secret key for this device key, so no input holds
        // a valid signature.
        let credentials = Credentials::new(
            [0x22; 32],
            [0x11; 32].into(),
            b"device".to_vec(),
            b"client".to_vec(),
        );
        let (m1, state) = pair_verify::start(&credentials, &mut rng);
        if mode & 1 == 0 {
            assert!(state.handle_m2(msg).is_err());
        } else {
            let m2 = pair_verify_m2([0x33; 32], &m1, msg).expect("M1 of the library");
            assert!(state.handle_m2(&m2).is_err());
        }
    }
});
