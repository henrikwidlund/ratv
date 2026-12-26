//! Checks of a Companion text payload that the fuzz targets share.

use ratv_companion::text_input::TextPayload;

/// Fails if a text or the title of `payload` is longer than an input of
/// `input_len` bytes allows, or if a payload with a version other than 1
/// has a part. UTF-16 text decodes to at most 1.5 times as many bytes.
pub fn check(payload: &TextPayload, input_len: usize) {
    let max = input_len + input_len / 2;
    if let Some(document) = &payload.document {
        assert!(document.before.len() <= max);
        assert!(document.after.len() <= max);
    }
    let title = payload.traits.as_ref().and_then(|t| t.title.as_ref());
    assert!(title.is_none_or(|title| title.len() <= max));
    if payload.version.is_some_and(|v| v != 1) {
        assert_eq!(payload.uuid, None);
        assert_eq!(payload.document, None);
        assert_eq!(payload.traits, None);
    }
}
