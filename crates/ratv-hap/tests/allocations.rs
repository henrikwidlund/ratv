//! Checks allocations on hot paths. A test fails if a change adds
//! allocations. The counter is per thread.

use std::hint::black_box;

use allocation_counter::measure;
use ratv_hap::cipher::{NonceLayout, SessionCipher};

#[test]
fn session_cipher() {
    let mut sender = SessionCipher::new(&[1; 32], &[2; 32], NonceLayout::CounterFirst);
    let mut receiver = SessionCipher::new(&[2; 32], &[1; 32], NonceLayout::CounterFirst);
    let plain = vec![7u8; 1024];
    let mut buf = plain.clone();
    let mut tag = None;
    let info = measure(|| tag = Some(sender.seal_in_place(b"aad", black_box(&mut buf))));
    assert_eq!(info.count_total, 0, "seal allocated {info:?}");
    assert_ne!(buf, plain);
    let tag = tag.unwrap();
    let mut opened = None;
    let info = measure(|| opened = Some(receiver.open_in_place(b"aad", black_box(&mut buf), &tag)));
    assert_eq!(info.count_total, 0, "open allocated {info:?}");
    opened.unwrap().unwrap();
    assert_eq!(buf, plain);
}
