//! Keyboard text over the RTI service.
//!
//! [`TextInputStart`](crate::message::TextInputStart) returns the focused text
//! field as an `NSKeyedArchiver` plist in `_tiD`, which [`payload`] reads.
//! Text is changed with a [`TextInputCommand`] event with an archived
//! `RTITextOperations` object, which [`edit_text`] builds.

use std::borrow::Cow;

use ratv_codec::bplist::{self, Value};
use ratv_codec::opack::Encoder;

use crate::Error;
use crate::message::{Message, MessageType, Outgoing};

/// Text field data that the device sends in `_tiD`.
///
/// It comes in the `_tiStart` answer and in the `_tiStarted` and `_tiC`
/// events. Each part is `None` if the payload does not have it. The parts are
/// those that the iPhone remote of iOS 27.3.1 reads.
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct TextPayload {
    /// `_tiV`. `None` if it is missing or not an integer. The iPhone remote
    /// of iOS 27.3.1 uses a payload only with version 1.
    pub version: Option<i64>,
    /// Session UUID, the target of text operations. `None` if it does not
    /// have 16 bytes.
    pub uuid: Option<[u8; 16]>,
    /// Texts of the document state, if the payload has one.
    pub document: Option<TextDocument>,
    /// Document traits, if the payload has them.
    pub traits: Option<TextTraits>,
}

/// Shows lengths only: the texts and the title are text input.
impl core::fmt::Debug for TextPayload {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let document = self.document.as_ref();
        let traits = self.traits.as_ref();
        f.debug_struct("TextPayload")
            .field("version", &self.version)
            .field("uuid", &self.uuid.is_some())
            .field("text_before_len", &document.map(|d| d.before.len()))
            .field("text_after_len", &document.map(|d| d.after.len()))
            .field(
                "title_len",
                &traits.and_then(|t| t.title.as_deref()).map(str::len),
            )
            .field("secure", &traits.and_then(|t| t.secure))
            .finish()
    }
}

/// Texts of the document state of a [`TextPayload`].
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct TextDocument {
    /// Text before the cursor (`contextBeforeInput`). Empty if it is not set.
    pub before: String,
    /// Text after the cursor (`contextAfterInput`). Empty if it is not set.
    pub after: String,
}

/// Shows lengths only: the texts are text input.
impl core::fmt::Debug for TextDocument {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("TextDocument")
            .field("before_len", &self.before.len())
            .field("after_len", &self.after.len())
            .finish()
    }
}

/// Document traits of a [`TextPayload`].
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct TextTraits {
    /// `prompt` of the field, else its `title`, as the iPhone remote of iOS
    /// 27.3.1 reads it. `None` if neither is set.
    pub title: Option<String>,
    /// True for a password field: the `secureTextEntry` bit in `flags` of
    /// `tiTraits`, as `TextInput` of iOS and tvOS 27.3.1 reads it. `None` if
    /// the traits have no `tiTraits` with an integer `flags`.
    pub secure: Option<bool>,
}

/// Shows the length of the title only: it is text input.
impl core::fmt::Debug for TextTraits {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("TextTraits")
            .field("title_len", &self.title.as_deref().map(str::len))
            .field("secure", &self.secure)
            .finish()
    }
}

/// Reads the text field data in `_tiD` of a `_tiStart` answer or of a
/// `_tiStarted` or `_tiC` event, as rapportd of tvOS 27.3.1 sends it.
///
/// `None` if the message has no `_tiD` of the data type. If `_tiV` is an
/// integer other than 1, the archive is not decoded and the payload has only
/// the version. Else a `_tiD` that is not a binary plist is an error, and the
/// payload has the parts that the archive has.
pub fn payload(msg: &Message<'_>) -> Result<Option<TextPayload>, Error> {
    let Some(data) = msg
        .field("_tiD")
        .and_then(ratv_codec::opack::Value::as_bytes)
    else {
        return Ok(None);
    };
    let version = msg.field("_tiV").and_then(ratv_codec::opack::Value::as_i64);
    let mut payload = TextPayload {
        version,
        uuid: None,
        document: None,
        traits: None,
    };
    if version.is_some_and(|v| v != 1) {
        return Ok(Some(payload));
    }
    let archive = bplist::decode(data).map_err(|_| Error::InvalidField("_tiD"))?;
    let (Some(objects), Some(top)) = (
        archive.get("$objects").and_then(Value::as_array),
        archive.get("$top"),
    ) else {
        return Ok(Some(payload));
    };
    payload.uuid = member(objects, top, "sessionUUID")
        .and_then(Value::as_bytes)
        .and_then(|uuid| uuid.try_into().ok());
    payload.document = dict_member(objects, top, "documentState").map(|state| {
        let texts = member(objects, state, "docSt");
        let text = |key| {
            texts
                .and_then(|texts| member(objects, texts, key))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        TextDocument {
            before: text("contextBeforeInput"),
            after: text("contextAfterInput"),
        }
    });
    payload.traits = dict_member(objects, top, "documentTraits").map(|traits| {
        let text = |key| member(objects, traits, key).and_then(Value::as_str);
        TextTraits {
            title: text("prompt").or_else(|| text("title")).map(str::to_owned),
            secure: secure(objects, traits),
        }
    });
    Ok(Some(payload))
}

/// Mask of `secureTextEntry` in `flags` of `tiTraits`.
const SECURE: i64 = 0x0100_0000;

/// Mask of `secureTextEntry` when `version` of `tiTraits` is 1 or missing.
const SECURE_V1: i64 = 0x0020_0000;

/// The secure flag in `tiTraits` of the document traits `traits`. `None`
/// without `tiTraits` or without an integer `flags` in it.
fn secure(objects: &[Value<'_>], traits: &Value<'_>) -> Option<bool> {
    let ti = dict_member(objects, traits, "tiTraits")?;
    let int = |key| match member(objects, ti, key) {
        Some(Value::Int(value)) => Some(*value),
        _ => None,
    };
    let flags = int("flags")?;
    let mask = match int("version") {
        None | Some(1) => SECURE_V1,
        Some(_) => SECURE,
    };
    Some(flags & mask != 0)
}

/// Value of `key` in the dictionary `parent`, resolving a UID reference into
/// `objects`. `None` if the field is not set.
fn member<'v, 'a>(
    objects: &'v [Value<'a>],
    parent: &'v Value<'a>,
    key: &str,
) -> Option<&'v Value<'a>> {
    bplist::resolve(objects, parent.get(key)?)
}

/// As [`member`], and `None` if the value is not a dictionary.
fn dict_member<'v, 'a>(
    objects: &'v [Value<'a>],
    parent: &'v Value<'a>,
    key: &str,
) -> Option<&'v Value<'a>> {
    member(objects, parent, key).filter(|value| value.as_dict().is_some())
}

/// Sends archived text operations (`_tiC`).
#[derive(Debug, Clone, Copy)]
pub struct TextInputCommand<'a> {
    /// Output of [`edit_text`].
    pub data: &'a [u8],
}

impl Outgoing for TextInputCommand<'_> {
    const ID: &str = "_tiC";
    const TYPE: MessageType = MessageType::Event;

    fn content(&self, e: &mut Encoder<'_>) {
        e.dict(2, |e| {
            e.str("_tiV").int(1);
            e.str("_tiD").data(self.data);
        });
    }
}

/// Class object of a keyed archive for a class below `NSObject`.
fn class(name: &'static str) -> Value<'static> {
    Value::Dict(vec![
        ("$classname".into(), Value::from(name)),
        (
            "$classes".into(),
            Value::Array(vec![Value::from(name), Value::from("NSObject")]),
        ),
    ])
}

/// Archived `NSUUID`. `class_uid` is the place of its class object.
fn uuid_object(uuid: &[u8], class_uid: u64) -> Value<'_> {
    Value::Dict(vec![
        ("NS.uuidbytes".into(), Value::Data(Cow::Borrowed(uuid))),
        ("$class".into(), Value::Uid(class_uid)),
    ])
}

/// Encodes a keyed archive whose `$top` has `textOperations` as object 1.
fn archive(objects: Vec<Value<'_>>) -> Vec<u8> {
    Value::Dict(vec![
        ("$version".into(), Value::Int(100_000)),
        ("$archiver".into(), Value::from("RTIKeyedArchiver")),
        (
            "$top".into(),
            Value::Dict(vec![("textOperations".into(), Value::Uid(1))]),
        ),
        ("$objects".into(), Value::Array(objects)),
    ])
    .encode()
}

/// One change of the text before the cursor, for [`edit_text`].
#[derive(Clone, Copy)]
pub struct TextEdit<'a> {
    /// `deletionCount`: how much text before the cursor is deleted, in
    /// grapheme clusters, as the search field of the Apple TV counts it
    /// (tvOS 27.3; the password dialog of Settings removes less for an
    /// emoji). For a count above the length of the text before the cursor,
    /// the Apple TV deletes all of that text. 0 leaves the key out.
    pub delete: u32,
    /// `insertionText`: text to insert at the cursor, after the delete.
    /// Empty leaves the key out.
    pub insert: &'a str,
    /// `sourceRevision`, written as given, also when negative. 0 leaves the
    /// key out.
    pub revision: i64,
}

/// Shows the length of `insert` only: it is text input.
impl core::fmt::Debug for TextEdit<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("TextEdit")
            .field("delete", &self.delete)
            .field("insert_len", &self.insert.len())
            .field("revision", &self.revision)
            .finish()
    }
}

/// Archived `RTITextOperations` object that applies `edit` to the text field
/// of the session `uuid`.
///
/// The keys have the order in which iOS 27.3.1 writes them: `keyboardOutput`,
/// `targetSessionUUID`, `isExplicitAutoFillInvocation` false,
/// `isAutoFillTextOperation` false and `sourceRevision`; in the
/// `TIKeyboardOutput` object `deletionCount`, then `insertionText`.
/// `inputSourceState` and `textToAssert` are not written.
#[must_use]
pub fn edit_text(uuid: &[u8; 16], edit: &TextEdit<'_>) -> Vec<u8> {
    let has_text = !edit.insert.is_empty();
    // The text, if any, is object 3. The other objects follow it.
    let output_class = if has_text { 4 } else { 3 };
    let uuid_uid = output_class + 1;
    let uuid_class = output_class + 2;
    let ops_class = output_class + 3;

    let mut output = Vec::with_capacity(3);
    if edit.delete != 0 {
        output.push(("deletionCount".into(), Value::Int(i64::from(edit.delete))));
    }
    if has_text {
        output.push(("insertionText".into(), Value::Uid(3)));
    }
    output.push(("$class".into(), Value::Uid(output_class)));

    let mut ops = Vec::with_capacity(6);
    ops.push(("$class".into(), Value::Uid(ops_class)));
    ops.push(("keyboardOutput".into(), Value::Uid(2)));
    ops.push(("targetSessionUUID".into(), Value::Uid(uuid_uid)));
    ops.push(("isExplicitAutoFillInvocation".into(), Value::Bool(false)));
    ops.push(("isAutoFillTextOperation".into(), Value::Bool(false)));
    if edit.revision != 0 {
        ops.push(("sourceRevision".into(), Value::Int(edit.revision)));
    }

    let mut objects = Vec::with_capacity(8);
    objects.push(Value::from("$null"));
    objects.push(Value::Dict(ops));
    objects.push(Value::Dict(output));
    if has_text {
        objects.push(Value::from(edit.insert));
    }
    objects.push(class("TIKeyboardOutput"));
    objects.push(uuid_object(uuid, uuid_class));
    objects.push(class("NSUUID"));
    objects.push(class("RTITextOperations"));
    archive(objects)
}

#[cfg(test)]
mod tests {
    use super::*;

    const UUID: [u8; 16] = [7; 16];

    fn start_response(archive: Option<&[u8]>) -> Message<'static> {
        let mut out = Vec::new();
        Encoder::new(&mut out).dict(3, |e| {
            e.str("_x").int(1);
            e.str("_t").int(3);
            e.str("_c");
            match archive {
                Some(a) => e.dict(1, |e| {
                    e.str("_tiD").data(a);
                }),
                None => e.dict(0, |_| {}),
            };
        });
        Message::decode(&out).unwrap().into_owned()
    }

    /// Follows `path` from `$top`, resolving UID references into `$objects`.
    /// `None` if a field on the path is not set.
    fn archived<'v, 'a>(archive: &'v Value<'a>, path: &[&str]) -> Option<&'v Value<'a>> {
        let objects = archive.get("$objects")?.as_array()?;
        let mut element = archive.get("$top")?;
        for key in path {
            element = bplist::resolve(objects, element.get(key)?)?;
        }
        Some(element)
    }

    /// A part of a test archive: `None` leaves the key out, `Some(None)`
    /// sets it to `$null`.
    type Part<T> = Option<Option<T>>;

    /// What a test archive of the device holds.
    #[derive(Clone, Copy)]
    struct Fields<'a> {
        uuid: Part<&'a [u8]>,
        /// `contextBeforeInput` and `contextAfterInput`.
        document: Part<[Part<&'a str>; 2]>,
        /// `prompt` and `title`.
        traits: Part<[Part<&'a str>; 2]>,
        /// `version` and `flags` of `tiTraits` in the traits.
        ti: Part<[Option<i64>; 2]>,
    }

    /// `flags` that tvOS 27.3 sends for a search field.
    const SEARCH_FLAGS: i64 = 0x5480_4a86;

    /// `flags` that tvOS 27.3 sends for a password field.
    const PASSWORD_FLAGS: i64 = 0x5502_4014;

    /// Every part set.
    const FULL: Fields<'static> = Fields {
        uuid: Some(Some(&UUID)),
        document: Some(Some([Some(Some("typed secret")), Some(Some("after"))])),
        traits: Some(Some([Some(Some("Search")), Some(Some("Title"))])),
        ti: Some(Some([Some(2), Some(SEARCH_FLAGS)])),
    };

    /// Adds `part` to `dict` under `key`, as a UID reference into `objects`.
    fn put<'a>(
        objects: &mut Vec<Value<'a>>,
        dict: &mut Vec<(Cow<'a, str>, Value<'a>)>,
        key: &'static str,
        part: Part<Value<'a>>,
    ) {
        let Some(value) = part else { return };
        let uid = value.map_or(0, |value| {
            objects.push(value);
            u64::try_from(objects.len()).unwrap() - 1
        });
        dict.push((key.into(), Value::Uid(uid)));
    }

    /// Dictionary entries with the texts `parts` under `keys`.
    fn texts<'a>(
        objects: &mut Vec<Value<'a>>,
        keys: [&'static str; 2],
        parts: [Part<&'a str>; 2],
    ) -> Vec<(Cow<'a, str>, Value<'a>)> {
        let mut dict = Vec::new();
        for (key, part) in keys.into_iter().zip(parts) {
            put(
                objects,
                &mut dict,
                key,
                part.map(|text| text.map(Value::from)),
            );
        }
        dict
    }

    /// Archive with the form that tvOS sends in `_tiD`.
    fn payload_archive(fields: Fields<'_>) -> Vec<u8> {
        let mut objects = vec![Value::from("$null")];
        let mut top = Vec::new();
        let uuid = fields
            .uuid
            .map(|uuid| uuid.map(|uuid| Value::Data(Cow::Borrowed(uuid))));
        put(&mut objects, &mut top, "sessionUUID", uuid);
        let document = fields.document.map(|document| {
            document.map(|parts| {
                let keys = ["contextBeforeInput", "contextAfterInput"];
                let doc_st = Value::Dict(texts(&mut objects, keys, parts));
                let mut state = Vec::new();
                put(&mut objects, &mut state, "docSt", Some(Some(doc_st)));
                Value::Dict(state)
            })
        });
        put(&mut objects, &mut top, "documentState", document);
        let traits = fields.traits.map(|traits| {
            traits.map(|parts| {
                let mut dict = texts(&mut objects, ["prompt", "title"], parts);
                let ti = fields.ti.map(|ti| {
                    ti.map(|ints| {
                        let ints = ["version", "flags"].into_iter().zip(ints);
                        let ints = ints.filter_map(|(key, int)| Some((key.into(), int?.into())));
                        Value::Dict(ints.collect())
                    })
                });
                put(&mut objects, &mut dict, "tiTraits", ti);
                Value::Dict(dict)
            })
        });
        put(&mut objects, &mut top, "documentTraits", traits);
        Value::Dict(vec![
            ("$top".into(), Value::Dict(top)),
            ("$objects".into(), Value::Array(objects)),
        ])
        .encode()
    }

    /// `_tiC` event of the device with `len` content fields, written by
    /// `content`.
    fn device_event(len: usize, content: impl FnOnce(&mut Encoder<'_>)) -> Message<'static> {
        let mut out = Vec::new();
        Encoder::new(&mut out).dict(3, |e| {
            e.str("_i").str("_tiC");
            e.str("_t").int(1);
            e.str("_c").dict(len, content);
        });
        Message::decode(&out).unwrap().into_owned()
    }

    /// Event with `data` in `_tiD` and, if given, `version` in `_tiV`.
    fn payload_event(version: Option<i64>, data: &[u8]) -> Message<'static> {
        device_event(1 + usize::from(version.is_some()), |e| {
            if let Some(version) = version {
                e.str("_tiV").int(version);
            }
            e.str("_tiD").data(data);
        })
    }

    /// Reads `fields` as a payload with `_tiV` 1.
    fn read(fields: Fields<'_>) -> TextPayload {
        payload(&payload_event(Some(1), &payload_archive(fields)))
            .unwrap()
            .unwrap()
    }

    /// The payload that [`FULL`] gives with `version`.
    fn full_payload(version: Option<i64>) -> TextPayload {
        TextPayload {
            version,
            uuid: Some(UUID),
            document: Some(TextDocument {
                before: "typed secret".into(),
                after: "after".into(),
            }),
            traits: Some(TextTraits {
                title: Some("Search".into()),
                secure: Some(false),
            }),
        }
    }

    #[test]
    fn payload_needs_data() {
        assert_eq!(payload(&device_event(0, |_| {})).unwrap(), None);
        // `_tiD` that is not of the data type, also with a version.
        let msg = device_event(2, |e| {
            e.str("_tiV").int(1);
            e.str("_tiD").str("text");
        });
        assert_eq!(payload(&msg).unwrap(), None);
        // The `_tiStart` answer has the same form.
        assert_eq!(payload(&start_response(None)).unwrap(), None);
        let archive = payload_archive(FULL);
        assert_eq!(
            payload(&start_response(Some(&archive))).unwrap(),
            Some(full_payload(None))
        );
    }

    #[test]
    fn payload_version() {
        let archive = payload_archive(FULL);
        assert_eq!(
            payload(&payload_event(Some(1), &archive)).unwrap(),
            Some(full_payload(Some(1)))
        );
        // Without a version the archive is read.
        assert_eq!(
            payload(&payload_event(None, &archive)).unwrap(),
            Some(full_payload(None))
        );
        // A version of a wrong type counts as missing.
        let msg = device_event(2, |e| {
            e.str("_tiV").str("1");
            e.str("_tiD").data(&archive);
        });
        assert_eq!(payload(&msg).unwrap(), Some(full_payload(None)));
        // Another version: only the version, the archive is not decoded.
        let only_version = |version| TextPayload {
            version: Some(version),
            uuid: None,
            document: None,
            traits: None,
        };
        for version in [2, 0, -1] {
            assert_eq!(
                payload(&payload_event(Some(version), &archive)).unwrap(),
                Some(only_version(version))
            );
            assert_eq!(
                payload(&payload_event(Some(version), b"not a plist")).unwrap(),
                Some(only_version(version))
            );
        }
    }

    #[test]
    fn payload_not_a_plist() {
        for version in [Some(1), None] {
            assert!(matches!(
                payload(&payload_event(version, b"not a plist")),
                Err(Error::InvalidField("_tiD"))
            ));
        }
    }

    #[test]
    fn payload_parts() {
        assert_eq!(read(FULL), full_payload(Some(1)));

        // Each part missing or `$null`: the other parts are read.
        for uuid in [None, Some(None)] {
            let p = read(Fields { uuid, ..FULL });
            assert_eq!(p.uuid, None);
            assert_eq!(p.document, full_payload(None).document);
            assert_eq!(p.traits, full_payload(None).traits);
        }
        for document in [None, Some(None)] {
            let p = read(Fields { document, ..FULL });
            assert_eq!(p.document, None);
            assert_eq!(p.uuid, Some(UUID));
            assert_eq!(p.traits, full_payload(None).traits);
        }
        for traits in [None, Some(None)] {
            let p = read(Fields { traits, ..FULL });
            assert_eq!(p.traits, None);
            assert_eq!(p.uuid, Some(UUID));
            assert_eq!(p.document, full_payload(None).document);
        }

        // A text that is missing or `$null` is empty.
        for text in [None, Some(None)] {
            let document = Some(Some([text, Some(Some("after"))]));
            let p = read(Fields { document, ..FULL });
            let d = p.document.unwrap();
            assert_eq!((d.before.as_str(), d.after.as_str()), ("", "after"));

            let document = Some(Some([Some(Some("before")), text]));
            let p = read(Fields { document, ..FULL });
            let d = p.document.unwrap();
            assert_eq!((d.before.as_str(), d.after.as_str()), ("before", ""));
        }

        // A document state without `docSt` has two empty texts.
        let archive = Value::Dict(vec![
            (
                "$top".into(),
                Value::Dict(vec![("documentState".into(), Value::Uid(1))]),
            ),
            (
                "$objects".into(),
                Value::Array(vec![Value::from("$null"), Value::Dict(Vec::new())]),
            ),
        ])
        .encode();
        let p = payload(&payload_event(Some(1), &archive)).unwrap().unwrap();
        let d = p.document.unwrap();
        assert_eq!((d.before.as_str(), d.after.as_str()), ("", ""));
        assert_eq!((p.uuid, p.traits), (None, None));

        // A plist that is no keyed archive has no part.
        let archive = Value::Dict(Vec::new()).encode();
        let p = payload(&payload_event(Some(1), &archive)).unwrap().unwrap();
        assert_eq!(
            p,
            TextPayload {
                version: Some(1),
                uuid: None,
                document: None,
                traits: None,
            }
        );
    }

    #[test]
    fn payload_title() {
        let title = |prompt, title| {
            let traits = Some(Some([prompt, title]));
            let traits = read(Fields { traits, ..FULL }).traits.unwrap();
            assert_eq!(traits.secure, Some(false));
            traits.title
        };
        let (prompt, name) = (Some(Some("Search")), Some(Some("Title")));
        // The prompt wins.
        assert_eq!(title(prompt, name).as_deref(), Some("Search"));
        assert_eq!(title(prompt, None).as_deref(), Some("Search"));
        // Only a title.
        assert_eq!(title(None, name).as_deref(), Some("Title"));
        assert_eq!(title(Some(None), name).as_deref(), Some("Title"));
        // Neither.
        assert_eq!(title(None, None), None);
        assert_eq!(title(Some(None), Some(None)), None);
    }

    #[test]
    fn payload_secure() {
        let secure = |ti| read(Fields { ti, ..FULL }).traits.unwrap().secure;
        let ints = |version, flags| secure(Some(Some([version, flags])));
        // Flags of tvOS 27.3.
        assert_eq!(ints(Some(2), Some(PASSWORD_FLAGS)), Some(true));
        assert_eq!(ints(Some(2), Some(SEARCH_FLAGS)), Some(false));
        // Bit 24 for each version other than 1.
        assert_eq!(ints(Some(2), Some(0x0100_0000)), Some(true));
        assert_eq!(ints(Some(3), Some(0x0100_0000)), Some(true));
        assert_eq!(ints(Some(2), Some(0x0020_0000)), Some(false));
        assert_eq!(ints(Some(2), Some(!0x0100_0000)), Some(false));
        // Bit 21 for version 1 and for no version.
        assert_eq!(ints(Some(1), Some(0x0020_0000)), Some(true));
        assert_eq!(ints(None, Some(0x0020_0000)), Some(true));
        assert_eq!(ints(Some(1), Some(0x0100_0000)), Some(false));
        assert_eq!(ints(None, Some(0x0100_0000)), Some(false));
        // No `flags`, a `$null` `tiTraits` and no `tiTraits`.
        assert_eq!(ints(Some(2), None), None);
        assert_eq!(secure(Some(None)), None);
        assert_eq!(secure(None), None);
        // `flags` that is not an integer.
        let mut objects = vec![Value::from("$null")];
        let mut top = Vec::new();
        let ti = Value::Dict(vec![("flags".into(), Value::from("1"))]);
        let mut traits = Vec::new();
        put(&mut objects, &mut traits, "tiTraits", Some(Some(ti)));
        put(
            &mut objects,
            &mut top,
            "documentTraits",
            Some(Some(Value::Dict(traits))),
        );
        let archive = Value::Dict(vec![
            ("$top".into(), Value::Dict(top)),
            ("$objects".into(), Value::Array(objects)),
        ])
        .encode();
        let p = payload(&payload_event(Some(1), &archive)).unwrap().unwrap();
        assert_eq!(p.traits.unwrap().secure, None);
    }

    #[test]
    fn payload_uuid_needs_16_bytes() {
        for len in [0, 15, 17] {
            let bytes = [7; 17];
            let uuid = Some(Some(&bytes[..len]));
            let p = read(Fields { uuid, ..FULL });
            assert_eq!(p.uuid, None);
            assert_eq!(p.document, full_payload(None).document);
        }
    }

    #[test]
    fn payload_debug_shows_lengths_only() {
        let full = TextPayload {
            version: Some(1),
            uuid: Some(UUID),
            document: Some(TextDocument {
                before: "typed secret".into(),
                after: String::new(),
            }),
            traits: Some(TextTraits {
                title: Some("Search".into()),
                secure: Some(true),
            }),
        };
        assert_eq!(
            format!("{full:?}"),
            "TextPayload { version: Some(1), uuid: true, text_before_len: Some(12), \
             text_after_len: Some(0), title_len: Some(6), secure: Some(true) }"
        );
        let only_uuid = TextPayload {
            version: None,
            uuid: Some(UUID),
            document: None,
            traits: None,
        };
        assert_eq!(
            format!("{only_uuid:?}"),
            "TextPayload { version: None, uuid: true, text_before_len: None, \
             text_after_len: None, title_len: None, secure: None }"
        );
        assert_eq!(
            format!("{:?}", full.document.unwrap()),
            "TextDocument { before_len: 12, after_len: 0 }"
        );
        assert_eq!(
            format!("{:?}", full.traits.unwrap()),
            "TextTraits { title_len: Some(6), secure: Some(true) }"
        );
    }

    /// Decodes an [`edit_text`] archive and checks the parts that every edit
    /// has. Returns the count, the text and the revision.
    fn decode_edit(data: &[u8]) -> (Option<i64>, Option<String>, Option<i64>) {
        let v = bplist::decode(data).unwrap();
        assert_eq!(
            v.get("$top").and_then(Value::as_dict).map(<[_]>::len),
            Some(1)
        );
        let ops = archived(&v, &["textOperations"]).unwrap();
        let keys: Vec<&str> = ops.as_dict().unwrap().iter().map(|(k, _)| &**k).collect();
        let revision = ops.get("sourceRevision").and_then(Value::as_i64);
        let mut expected = vec![
            "$class",
            "keyboardOutput",
            "targetSessionUUID",
            "isExplicitAutoFillInvocation",
            "isAutoFillTextOperation",
        ];
        expected.extend(revision.map(|_| "sourceRevision"));
        // No `textToAssert` and no `inputSourceState`.
        assert_eq!(keys, expected);
        for flag in ["isExplicitAutoFillInvocation", "isAutoFillTextOperation"] {
            assert_eq!(ops.get(flag).and_then(Value::as_bool), Some(false));
        }
        let at = |path: &[&str]| {
            let mut full = vec!["textOperations"];
            full.extend_from_slice(path);
            archived(&v, &full)
        };
        assert_eq!(
            at(&["$class", "$classname"]).and_then(Value::as_str),
            Some("RTITextOperations")
        );
        assert_eq!(
            at(&["targetSessionUUID", "NS.uuidbytes"]).and_then(Value::as_bytes),
            Some(&UUID[..])
        );
        assert_eq!(
            at(&["targetSessionUUID", "$class", "$classname"]).and_then(Value::as_str),
            Some("NSUUID")
        );
        assert_eq!(
            at(&["keyboardOutput", "$class", "$classname"]).and_then(Value::as_str),
            Some("TIKeyboardOutput")
        );
        let output = at(&["keyboardOutput"]).unwrap();
        let count = output.get("deletionCount").and_then(Value::as_i64);
        let text = at(&["keyboardOutput", "insertionText"])
            .and_then(Value::as_str)
            .map(str::to_owned);
        // Only set fields, the count first.
        let keys: Vec<&str> = output
            .as_dict()
            .unwrap()
            .iter()
            .map(|(k, _)| &**k)
            .collect();
        let mut expected = Vec::new();
        expected.extend(count.map(|_| "deletionCount"));
        expected.extend(text.as_ref().map(|_| "insertionText"));
        expected.push("$class");
        assert_eq!(keys, expected);
        // Each object is used.
        let objects = v.get("$objects").and_then(Value::as_array).unwrap();
        assert_eq!(objects.len(), 7 + usize::from(text.is_some()));
        (count, text, revision)
    }

    #[test]
    fn builds_edit() {
        let edit = |delete, insert, revision| {
            decode_edit(&edit_text(
                &UUID,
                &TextEdit {
                    delete,
                    insert,
                    revision,
                },
            ))
        };
        // Delete only, insert only, both, neither.
        assert_eq!(edit(3, "", 1), (Some(3), None, Some(1)));
        assert_eq!(edit(0, "abc", 1), (None, Some("abc".into()), Some(1)));
        assert_eq!(edit(2, "abc", 1), (Some(2), Some("abc".into()), Some(1)));
        assert_eq!(edit(0, "", 1), (None, None, Some(1)));
        assert_eq!(
            edit(u32::MAX, "", 1),
            (Some(i64::from(u32::MAX)), None, Some(1))
        );
        // The revision is written as given. 0 leaves the key out.
        let high = 0x1234_5678_0000_0001;
        assert_eq!(edit(1, "", high), (Some(1), None, Some(high)));
        // Top bit set.
        let negative = i64::from_ne_bytes(0x8765_4321_0000_0002_u64.to_ne_bytes());
        assert!(negative < 0);
        assert_eq!(edit(1, "", negative), (Some(1), None, Some(negative)));
        assert_eq!(edit(1, "", i64::MIN), (Some(1), None, Some(i64::MIN)));
        assert_eq!(edit(1, "a", 0), (Some(1), Some("a".into()), None));
        // A character outside the BMP.
        let text = "a\u{1F600}é";
        assert_eq!(edit(0, text, 1), (None, Some(text.into()), Some(1)));
    }

    #[test]
    fn edit_debug_shows_length_only() {
        let edit = TextEdit {
            delete: 3,
            insert: "de",
            revision: 1,
        };
        assert_eq!(
            format!("{edit:?}"),
            "TextEdit { delete: 3, insert_len: 2, revision: 1 }"
        );
    }

    #[test]
    fn command_event() {
        let mut out = Vec::new();
        crate::message::encode(&TextInputCommand { data: b"x" }, 5, &mut out);
        let m = Message::decode(&out).unwrap();
        assert_eq!(m.id(), Some("_tiC"));
        assert_eq!(m.kind(), Some(MessageType::Event));
        assert_eq!(
            m.field("_tiV").and_then(ratv_codec::opack::Value::as_i64),
            Some(1)
        );
    }
}
