//! Feeds fuzz input to a stream decoder in chunks of changing size, and
//! checks that the result is the same as when the input comes in one piece.

use core::fmt::Debug;

/// Reads the chunk sizes from the start of `data`. The low two bits of the
/// first byte give the number of size bytes that follow, from 1 to 4. Returns
/// the sizes and the rest, or `None` if `data` is too short.
pub fn split_sizes(data: &[u8]) -> Option<(&[u8], &[u8])> {
    let (&first, rest) = data.split_first()?;
    let count = usize::from(first & 3) + 1;
    rest.split_at_checked(count)
}

/// Splits `data` into chunks. Each byte of `sizes` gives the size of one
/// chunk, from 1 to 64 bytes. The sizes are used one after the other, and
/// again from the first. `sizes` must not be empty.
pub fn chunks<'a>(sizes: &'a [u8], mut data: &'a [u8]) -> impl Iterator<Item = &'a [u8]> {
    let mut sizes = sizes.iter().cycle();
    std::iter::from_fn(move || {
        if data.is_empty() {
            return None;
        }
        let size = usize::from(sizes.next()? % 64) + 1;
        let (chunk, rest) = data.split_at(size.min(data.len()));
        data = rest;
        Some(chunk)
    })
}

/// A decoder that takes received bytes in parts.
pub trait Stream {
    /// Decoded item.
    type Item: PartialEq + Debug;
    /// Decode error.
    type Error: Debug;
    /// Adds received bytes.
    fn feed(&mut self, part: &[u8]);
    /// Returns the next complete item, if any.
    fn poll(&mut self) -> Result<Option<Self::Item>, Self::Error>;
}

/// Items from a decoder, and the error that stopped it.
pub struct Decoded<T, E> {
    pub items: Vec<T>,
    pub error: Option<E>,
}

/// Feeds `data` in one piece and polls until no item is left or an error
/// comes.
pub fn whole<S: Stream>(stream: &mut S, data: &[u8]) -> Decoded<S::Item, S::Error> {
    stream.feed(data);
    let mut items = Vec::new();
    loop {
        match stream.poll() {
            Ok(Some(item)) => items.push(item),
            Ok(None) => return Decoded { items, error: None },
            Err(e) => {
                return Decoded {
                    items,
                    error: Some(e),
                };
            }
        }
    }
}

/// Feeds `data` in chunks with sizes from `sizes` and polls after each
/// chunk. The items must be the same as in `expected`, in the same order.
/// An error must come after the same items and be equal to the error in
/// `expected`. Errors are compared by their `Debug` text, which holds the
/// kind and the values.
pub fn check<S: Stream>(
    stream: &mut S,
    sizes: &[u8],
    data: &[u8],
    expected: &Decoded<S::Item, S::Error>,
) {
    assert!(!sizes.is_empty());
    let mut count = 0;
    for part in chunks(sizes, data) {
        stream.feed(part);
        loop {
            match stream.poll() {
                Ok(Some(item)) => {
                    assert_eq!(expected.items.get(count), Some(&item));
                    count += 1;
                }
                Ok(None) => break,
                Err(e) => {
                    assert_eq!(count, expected.items.len(), "error {e:?} too early");
                    let want = expected.error.as_ref();
                    assert_eq!(want.map(|w| format!("{w:?}")), Some(format!("{e:?}")));
                    return;
                }
            }
        }
    }
    assert_eq!(count, expected.items.len());
    if let Some(e) = &expected.error {
        panic!("error {e:?} only in one piece");
    }
}
