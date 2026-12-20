//! Checks allocations of encode and decode calls. A test fails if a change
//! adds allocations. The counter is per thread.

use std::borrow::Cow;
use std::hint::black_box;

use allocation_counter::measure;
use ratv_codec::tlv8::{self, Tlv8};
use ratv_codec::{bplist, opack};

/// Runs `work` and fails if it allocates more than `max` times.
fn assert_allocations(what: &str, max: u64, work: impl FnOnce()) {
    let info = measure(work);
    assert!(
        info.count_total <= max,
        "{what} allocated {info:?}, expected at most {max}"
    );
}

/// Companion event similar to a `_iMC` media control update.
fn opack_message() -> opack::Value<'static> {
    use opack::Value::{Dict, Int, Str};
    let s = |v: &'static str| Str(Cow::Borrowed(v));
    let content = (0..16)
        .map(|i| (s("key"), if i % 2 == 0 { Int(i) } else { s("value") }))
        .collect();
    Dict(vec![
        (s("_i"), s("_iMC")),
        (s("_x"), Int(123_456)),
        (s("_t"), Int(1)),
        (s("_c"), Dict(content)),
    ])
}

/// Array of 40 strings, each written twice. The object table gets larger
/// than the size from which the encoder and the decoder look up values by
/// hash.
fn opack_large_table() -> opack::Value<'static> {
    let items = (0..40)
        .map(|i| opack::Value::Str(Cow::Owned(format!("app{i}"))))
        .collect::<Vec<_>>();
    let mut all = items.clone();
    all.extend(items);
    opack::Value::Array(all)
}

/// AirPlay data stream SETUP body.
fn bplist_message() -> bplist::Value<'static> {
    use bplist::Value::{Array, Bool, Dict, Int, String};
    let s = |v: &'static str| String(Cow::Borrowed(v));
    Dict(vec![(
        "streams".into(),
        Array(vec![Dict(vec![
            ("controlType".into(), Int(2)),
            (
                "channelID".into(),
                s("2B3F4C5D-1A2B-3C4D-5E6F-708192A3B4C5"),
            ),
            ("seed".into(), Int(0x1234_5678_9ABC)),
            (
                "clientUUID".into(),
                s("6A7B8C9D-1A2B-3C4D-5E6F-708192A3B4C5"),
            ),
            ("type".into(), Int(130)),
            ("wantsDedicatedSocket".into(), Bool(true)),
            (
                "clientTypeUUID".into(),
                s("1910A70F-DBC0-4242-AF95-115DB30604E1"),
            ),
        ])]),
    )])
}

#[test]
fn opack() {
    let msg = opack_message();
    let mut out = Vec::new();
    msg.encode_into(&mut out);
    let bytes = out.clone();
    out.clear();
    assert_allocations("opack encode into used buffer", 0, || {
        black_box(&msg).encode_into(&mut out);
    });
    assert_eq!(out, bytes);
    out.clear();
    assert_allocations("opack encoder", 0, || {
        opack::Encoder::new(&mut out).dict(2, |e| {
            e.str("_i").str("_iMC").str("_x").int(123_456);
        });
    });
    let short = opack::Value::Dict(vec![
        ("_i".into(), "_iMC".into()),
        ("_x".into(), opack::Value::Int(123_456)),
    ]);
    assert_eq!(out, short.encode());
    let scalar = opack::Value::from("_iMC").encode();
    let mut value = None;
    assert_allocations("opack decode scalar", 0, || {
        value = Some(opack::decode(black_box(&scalar)).unwrap());
    });
    assert_eq!(value, Some(opack::Value::from("_iMC")));
    let mut value = None;
    // One for each container. The endless inner dict grows once.
    assert_allocations("opack decode", 3, || {
        value = Some(opack::decode(black_box(&bytes)).unwrap());
    });
    assert_eq!(value, Some(msg));
}

#[test]
fn opack_large_table_decode() {
    let msg = opack_large_table();
    let bytes = msg.encode();
    let mut value = None;
    // The endless array allocates 4 times, the table entries after the first
    // 16 allocate 4 times, and the hash set once.
    assert_allocations("opack decode large table", 9, || {
        value = Some(opack::decode(black_box(&bytes)).unwrap());
    });
    assert_eq!(value, Some(msg));
}

#[test]
fn opack_large_table_encode() {
    let msg = opack_large_table();
    let mut out = Vec::new();
    msg.encode_into(&mut out);
    let bytes = out.clone();
    out.clear();
    let info = measure(|| black_box(&msg).encode_into(&mut out));
    // The table entries after the first 16 allocate 4 times, and the hash
    // map once.
    assert_eq!(
        info.count_total, 5,
        "opack encode large table allocated {info:?}"
    );
    assert_eq!(out, bytes);
}

#[test]
fn tlv8() {
    let mut small = Vec::new();
    tlv8::write(&mut small, 6, &[2]);
    tlv8::write(&mut small, 3, &[7; 32]);
    tlv8::write(&mut small, 5, &[9; 120]);
    let mut fragmented = small.clone();
    tlv8::write(&mut fragmented, 9, &[1; 600]);

    let mut out = Vec::with_capacity(1024);
    assert_allocations("tlv8 write into sized buffer", 0, || {
        tlv8::write(&mut out, 9, black_box(&[1; 600]));
    });
    assert_eq!(Tlv8::decode(&out).unwrap().get(9), Some(&[1; 600][..]));
    let mut items = None;
    // The item list.
    assert_allocations("tlv8 decode", 1, || {
        items = Some(Tlv8::decode(black_box(&small)).unwrap());
    });
    let items = items.unwrap();
    assert_eq!(items.get(6), Some(&[2][..]));
    assert_eq!(items.get(3), Some(&[7; 32][..]));
    assert_eq!(items.get(5), Some(&[9; 120][..]));
    let mut items = None;
    // The item list, and 3 for joining the fragments.
    assert_allocations("tlv8 decode fragmented", 4, || {
        items = Some(Tlv8::decode(black_box(&fragmented)).unwrap());
    });
    let items = items.unwrap();
    assert_eq!(items.get(6), Some(&[2][..]));
    assert_eq!(items.get(5), Some(&[9; 120][..]));
    assert_eq!(items.get(9), Some(&[1; 600][..]));
}

#[test]
fn bplist() {
    let msg = bplist_message();
    let mut out = Vec::new();
    msg.encode_into(&mut out);
    let bytes = out.clone();
    out.clear();
    // The offset table.
    assert_allocations("bplist encode into used buffer", 1, || {
        black_box(&msg).encode_into(&mut out);
    });
    assert_eq!(out, bytes);
    let mut value = None;
    // One for each container.
    assert_allocations("bplist decode", 3, || {
        value = Some(bplist::decode(black_box(&bytes)).unwrap());
    });
    assert_eq!(value, Some(msg));
}

/// Plist with one container that holds `len` references to itself.
/// `marker` is `0xA0` for an array and `0xD0` for a dictionary.
fn bplist_self_reference(marker: u8, len: u32) -> Vec<u8> {
    let refs = len as usize * if marker == 0xD0 { 2 } else { 1 };
    let mut data = b"bplist00".to_vec();
    data.extend_from_slice(&[marker | 0xF, 0x12]);
    data.extend_from_slice(&len.to_be_bytes());
    data.resize(data.len() + refs, 0);
    let table = data.len() as u64;
    // The offset table: the container is object 0, at offset 8.
    data.push(8);
    let mut trailer = [0u8; 32];
    trailer[6] = 1;
    trailer[7] = 1;
    trailer[15] = 1;
    trailer[24..].copy_from_slice(&table.to_be_bytes());
    data.extend_from_slice(&trailer);
    data
}

#[test]
fn bplist_container_capacity_is_limited() {
    let item = size_of::<bplist::Value<'_>>();
    let entry = size_of::<(Cow<'_, str>, bplist::Value<'_>)>();
    for (marker, size) in [(0xA0, item), (0xD0, entry)] {
        // Each nesting level reads the same container again.
        let data = bplist_self_reference(marker, 90_000);
        let mut result = None;
        let info = measure(|| result = Some(bplist::decode(black_box(&data))));
        assert_eq!(result, Some(Err(bplist::Error::TooDeep)));
        // All levels together reserve at most `MAX_VALUES` items.
        let max = (bplist::MAX_VALUES * size) as u64;
        assert!(
            info.bytes_total <= max,
            "marker {marker:#x} allocated {info:?}, expected at most {max} bytes"
        );
    }
}
