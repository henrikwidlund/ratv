//! Binary plist decoder. Decoded values must encode to bytes that decode to the same bytes again.
//!
//! The input is read two times. First as the parts of a plist (`check_built`): the target adds
//! the magic, the offset table and the trailer, which a short run does not find. Then as it is.
//!
//! Input of the first read, at least 12 bytes:
//!
//! - byte 0: size of an offset, 0 counts as 1
//! - byte 1: size of a reference, 0 counts as 1
//! - byte 2: number of objects `n`
//! - byte 3: index of the top object
//! - bytes 4 to 11: 8 offset bytes. Object `i` uses byte `i % 8`.
//! - rest: the object area
//!
//! An offset byte counts from the start of the object area: the target adds 8 for the magic,
//! modulo 256. So the bytes 248 to 255 give an offset inside the magic, which the decoder
//! refuses. The layout does not depend on `n`, so a change of `n` moves no other part.
//!
//! The sizes, `n`, the top index and the offsets are not made valid, so they can be wrong.
#![no_main]

use libfuzzer_sys::fuzz_target;
use ratv_codec::bplist::{self, Value};

/// `check` does not encode a value with more data bytes than this. Data objects can be shared,
/// so a small input can decode to a value that encodes to far more bytes.
const MAX_DATA_BYTES: usize = 1024 * 1024;

/// Sum of the lengths of all data objects in `value`. A shared object counts each time.
fn data_bytes(value: &Value<'_>) -> usize {
    match value {
        Value::Data(d) => d.len(),
        Value::Array(items) => items.iter().map(data_bytes).sum(),
        Value::Dict(entries) => entries.iter().map(|(_, v)| data_bytes(v)).sum(),
        _ => 0,
    }
}

/// Decodes `data`, encodes the value, and checks that the encoded bytes decode to a value that
/// encodes to the same bytes.
fn check(data: &[u8]) {
    let Ok(value) = bplist::decode(data) else {
        return;
    };
    if data_bytes(&value) > MAX_DATA_BYTES {
        return;
    }
    let first = value.encode();
    let again = bplist::decode(&first).expect("encoded value must decode");
    assert_eq!(first, again.encode());
}

/// Reads `data` as the parts of a plist, see the top of the file. Writes the magic, the object
/// area, the offset table and the trailer, and checks the result. Skips an input with fewer than
/// 12 bytes.
fn check_built(data: &[u8]) {
    let Some((&[offset_size, ref_size, count, top], rest)) = data.split_first_chunk::<4>() else {
        return;
    };
    let Some((offsets, objects)) = rest.split_first_chunk::<8>() else {
        return;
    };
    let (offset_size, ref_size) = (offset_size.max(1), ref_size.max(1));
    let mut built = Vec::with_capacity(8 + objects.len() + 8 * usize::from(count) + 32);
    built.extend_from_slice(b"bplist00");
    built.extend_from_slice(objects);
    let table = built.len() as u64;
    // The decoder refuses any other size before it reads the table.
    if matches!(offset_size, 1 | 2 | 4 | 8) {
        for offset in offsets.iter().cycle().take(usize::from(count)) {
            let offset = u64::from(offset.wrapping_add(8));
            built.extend_from_slice(&offset.to_be_bytes()[8 - usize::from(offset_size)..]);
        }
    }
    built.extend_from_slice(&[0; 6]);
    built.extend_from_slice(&[offset_size, ref_size]);
    built.extend_from_slice(&u64::from(count).to_be_bytes());
    built.extend_from_slice(&u64::from(top).to_be_bytes());
    built.extend_from_slice(&table.to_be_bytes());
    check(&built);
}

fuzz_target!(|data: &[u8]| {
    check_built(data);
    check(data);
});
