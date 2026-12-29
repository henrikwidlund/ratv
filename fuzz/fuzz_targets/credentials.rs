//! Credentials text. Parsed credentials must give the same text back, in lower case.
//!
//! The input is read two times. First as the bytes of credentials (`check_built`): the target
//! writes them as hex text, which a short run does not find. Then as text, as it is.
//!
//! Input of the first read, at least 69 bytes:
//!
//! - byte 0: case mask
//! - bytes 1 to 2: position of the change, little-endian
//! - byte 3: byte of the change: bits 0 to 6 are the character. Bit 7 clear: the character takes
//!   the place of the one at the position. Bit 7 set: it is put in before the position.
//! - bytes 4 to 35: public key of the device
//! - bytes 36 to 67: secret key of the client
//! - byte 68: length of the id of the device, at most the bytes that are left
//! - rest: the id of the device, then the id of the client
#![no_main]

use libfuzzer_sys::fuzz_target;
use ratv_hap::{Credentials, ExposeSecret};

/// Parses `text`. Parsed credentials must give the same text back, in lower case, and that text
/// must parse to the same credentials.
fn check(text: &str) {
    let Ok(credentials) = text.parse::<Credentials>() else {
        return;
    };
    let again = credentials.to_secret_string();
    assert_eq!(again.expose_secret(), text.trim().to_ascii_lowercase());
    assert_eq!(
        again.expose_secret().parse::<Credentials>().unwrap(),
        credentials
    );
}

/// Reads `data` as the bytes of credentials, see the top of the file, and writes them as hex
/// text with `:` between the four parts. The hex character at position `p` of the text is upper
/// case when bit `p % 8` of the case mask is set.
///
/// The text must parse to the same four parts and give the same text back in lower case. Then
/// one character of the text is changed, and the changed text is checked as any other text.
fn check_built(data: &[u8]) {
    let Some((&[mask, low, high, change], rest)) = data.split_first_chunk::<4>() else {
        return;
    };
    let Some((ltpk, rest)) = rest.split_first_chunk::<32>() else {
        return;
    };
    let Some((ltsk, rest)) = rest.split_first_chunk::<32>() else {
        return;
    };
    let Some((&id_len, rest)) = rest.split_first() else {
        return;
    };
    let (accessory_id, client_id) = rest.split_at(usize::from(id_len).min(rest.len()));

    let mut text = String::with_capacity(2 * data.len());
    for (i, part) in [&ltpk[..], &ltsk[..], accessory_id, client_id]
        .into_iter()
        .enumerate()
    {
        if i > 0 {
            text.push(':');
        }
        for nibble in part.iter().flat_map(|b| [b >> 4, b & 0xF]) {
            let c = char::from(b"0123456789abcdef"[usize::from(nibble)]);
            let upper = mask >> (text.len() % 8) & 1 != 0;
            text.push(if upper { c.to_ascii_uppercase() } else { c });
        }
    }

    let parsed = text.parse::<Credentials>().expect("built text must parse");
    let expected = Credentials::new(
        *ltpk,
        (*ltsk).into(),
        accessory_id.to_vec(),
        client_id.to_vec(),
    );
    assert_eq!(parsed, expected);
    assert_eq!(
        parsed.to_secret_string().expose_secret(),
        text.to_ascii_lowercase()
    );

    // The text is ASCII and stays ASCII, so each position is a character.
    let c = char::from(change & 0x7F);
    let at = usize::from(u16::from_le_bytes([low, high]));
    if change & 0x80 == 0 {
        // The character takes the place of another one.
        let at = at % text.len();
        text.remove(at);
        text.insert(at, c);
    } else {
        // The character is put in, also after the end.
        text.insert(at % (text.len() + 1), c);
    }
    check(&text);
}

fuzz_target!(|data: &[u8]| {
    check_built(data);
    let Ok(text) = core::str::from_utf8(data) else {
        return;
    };
    check(text);
});
