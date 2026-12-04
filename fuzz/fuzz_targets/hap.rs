//! HAP pairing messages from the device. They are read before the session
//! is encrypted. The first byte selects the mode. With bit 2 set, the rest
//! is the content of the encrypted part of pair-setup M6: the target runs
//! pair-setup against the accessory of the library and encrypts the content
//! for the client, so the client reads it. With bit 2 clear, the low two
//! bits select the mode:
//!
//! - 0 and 1: pair-setup M2, then the SRP step with a fixed PIN, then M4.
//!   The next two bytes are the length of M2 (little-endian), and the bytes
//!   after M2 are M4. Mode 1 is transient pair-setup.
//! - 2: the rest is pair-verify M2.
//! - 3: the rest is the content of the encrypted part of pair-verify M2.
//!   The target encrypts it for the client, so the client reads it.
//!
//! A valid pair-setup M2 runs the SRP step, so these runs are slow. Each
//! run with bit 2 set runs the SRP step on both sides.
#![no_main]

use libfuzzer_sys::fuzz_target;
use ratv_hap::accessory::{PairSetupServer, TestRng, pair_verify_m2};
use ratv_hap::pair_setup::ClientIdentity;
use ratv_hap::{Credentials, pair_setup, pair_verify};

/// Length of M3: state, SRP public key (384 bytes in two items) and proof
/// (64 bytes).
const M3_LEN: usize = 3 + 4 + 384 + 2 + 64;

fuzz_target!(|data: &[u8]| {
    let Some((&mode, msg)) = data.split_first() else {
        return;
    };
    let mut rng = TestRng(1);
    if mode & 4 != 0 {
        let mut device = PairSetupServer::new(b"device", &[0x22; 32], "1234", [5; 16], &[0xBB; 32]);
        let (m1, state) = pair_setup::start(false);
        let m2 = device.handle(&m1).expect("M1 of the library");
        let need_pin = state.handle_m2(&m2).expect("M2 of the library");
        let (m3, state) = need_pin.submit_pin("1234", &mut rng).expect("valid M2");
        let m4 = device.handle(&m3).expect("M3 of the library");
        let verified = state.handle_m4(&m4).expect("M4 of the library");
        let identity = ClientIdentity {
            id: b"client",
            metadata: None,
        };
        let (_, state) = verified.exchange(identity, &mut rng);
        let m6 = device.pair_setup_m6(msg).expect("session key after M3");
        // The keys are fixed, so an input can hold the signature of the
        // device.
        if let Ok(credentials) = state.handle_m6(&m6) {
            assert_eq!(credentials.client_id(), b"client");
        }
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
            let identity = ClientIdentity {
                id: b"client",
                metadata: None,
            };
            let _ = verified.exchange(identity, &mut rng);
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
