use bytes::{Buf, Bytes, BytesMut};
use prost::encoding::{
    WireType, decode_key, decode_varint, encode_key, encode_varint, encoded_len_varint, key_len,
};

use crate::{ActivePlayer, Error, Payload, proto};

const TYPE: u32 = 1;
const IDENTIFIER: u32 = 2;
const AUTH_TOKEN: u32 = 3;
const ERROR_CODE: u32 = 4;
const TIMESTAMP: u32 = 5;
const ERROR_DESCRIPTION: u32 = 78;
const UNIQUE_IDENTIFIER: u32 = 85;

/// A `ProtocolMessage` with decoded header fields and an encoded payload.
///
/// Decoding does not copy: strings and the payload are slices of the input.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Envelope {
    kind: i32,
    identifier: Option<Bytes>,
    error_code: i32,
    timestamp: Option<u64>,
    error_description: Option<Bytes>,
    unique_identifier: Option<Bytes>,
    payload: Option<(u32, Bytes)>,
}

impl Envelope {
    /// Decodes one message without the length prefix.
    pub fn decode(mut buf: Bytes) -> Result<Self, Error> {
        let mut env = Self::default();
        while buf.has_remaining() {
            let (tag, wire) = decode_key(&mut buf)?;
            match wire {
                WireType::Varint => {
                    let v = decode_varint(&mut buf)?;
                    match tag {
                        TYPE => env.kind = to_i32(v),
                        ERROR_CODE => env.error_code = to_i32(v),
                        TIMESTAMP => env.timestamp = Some(v),
                        _ => {}
                    }
                }
                WireType::LengthDelimited => {
                    let len = usize::try_from(decode_varint(&mut buf)?)
                        .ok()
                        .filter(|&n| n <= buf.len())
                        .ok_or(Error::Truncated)?;
                    let field = buf.split_to(len);
                    match tag {
                        IDENTIFIER => env.identifier = Some(utf8(field)?),
                        ERROR_DESCRIPTION => env.error_description = Some(utf8(field)?),
                        UNIQUE_IDENTIFIER => env.unique_identifier = Some(utf8(field)?),
                        AUTH_TOKEN => {}
                        _ if env.payload.is_none() => env.payload = Some((tag, field)),
                        _ => {}
                    }
                }
                WireType::SixtyFourBit => skip(&mut buf, 8)?,
                WireType::ThirtyTwoBit => skip(&mut buf, 4)?,
                other => return Err(Error::WireType(other as u64)),
            }
        }
        Ok(env)
    }

    /// `ProtocolMessage.type`.
    #[must_use]
    pub const fn kind(&self) -> i32 {
        self.kind
    }

    /// Request identifier. Responses repeat the identifier of the request.
    #[must_use]
    pub fn identifier(&self) -> Option<&str> {
        self.identifier
            .as_deref()
            .and_then(|b| str::from_utf8(b).ok())
    }

    /// Usually an [`ErrorCodes`](crate::proto::ErrorCodes) value, 0 for no error.
    #[must_use]
    pub const fn error_code(&self) -> i32 {
        self.error_code
    }

    /// Error text sent with a non-zero error code.
    #[must_use]
    pub fn error_description(&self) -> Option<&str> {
        self.error_description
            .as_deref()
            .and_then(|b| str::from_utf8(b).ok())
    }

    /// Sender timestamp.
    #[must_use]
    pub const fn timestamp(&self) -> Option<u64> {
        self.timestamp
    }

    /// The request identifier as UUID bytes. `None` if it is not a UUID.
    ///
    /// Takes the 36 character form with hyphens, in upper case, lower case
    /// or a mix of both.
    #[must_use]
    pub fn identifier_uuid(&self) -> Option<[u8; 16]> {
        let text: &[u8; UUID_TEXT_LEN] = self.identifier.as_deref()?.try_into().ok()?;
        let mut bytes = [0; 16];
        let mut at = 0;
        for (i, byte) in bytes.iter_mut().enumerate() {
            if is_group_start(i) {
                if text[at] != b'-' {
                    return None;
                }
                at += 1;
            }
            *byte = (hex_value(text[at])? << 4) | hex_value(text[at + 1])?;
            at += 2;
        }
        Some(bytes)
    }

    /// Unique message identifier.
    #[must_use]
    pub fn unique_identifier(&self) -> Option<&str> {
        self.unique_identifier
            .as_deref()
            .and_then(|b| str::from_utf8(b).ok())
    }

    /// Field number of the payload.
    #[must_use]
    pub fn payload_field(&self) -> Option<u32> {
        self.payload.as_ref().map(|(f, _)| *f)
    }

    /// Encoded payload.
    #[must_use]
    pub fn payload_bytes(&self) -> Option<&Bytes> {
        self.payload.as_ref().map(|(_, b)| b)
    }

    /// True if the payload is a `P`.
    #[must_use]
    pub fn is<P: Payload>(&self) -> bool {
        self.payload_field() == Some(P::FIELD)
    }

    /// Decodes the payload as `P`.
    pub fn payload<P: Payload>(&self) -> Result<P, Error> {
        match &self.payload {
            Some((field, bytes)) if *field == P::FIELD => Ok(P::decode(bytes.clone())?),
            other => Err(Error::UnexpectedPayload {
                expected: P::FIELD,
                actual: other.as_ref().map(|(f, _)| *f),
            }),
        }
    }

    /// Returns the device error, if the error code is not 0.
    #[must_use]
    pub fn error(&self) -> Option<Error> {
        (self.error_code != 0).then(|| Error::Device {
            code: self.error_code,
            description: self.error_description().unwrap_or_default().to_owned(),
        })
    }
}

/// Length of a UUID as text.
const UUID_TEXT_LEN: usize = 36;

/// True if a hyphen comes before byte `i` of a UUID.
const fn is_group_start(i: usize) -> bool {
    matches!(i, 4 | 6 | 8 | 10)
}

/// Value of a hex digit in upper or lower case.
const fn hex_value(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'A'..=b'F' => Some(c - b'A' + 10),
        b'a'..=b'f' => Some(c - b'a' + 10),
        _ => None,
    }
}

/// Header fields of a message to send.
///
/// ```
/// use ratv_mrp::{Header, UuidText};
///
/// let id = UuidText::new([1; 16]);
/// let unique = UuidText::new([2; 16]);
/// let header = Header {
///     identifier: Some(id.as_str()),
///     unique_identifier: Some(unique.as_str()),
/// };
/// assert_ne!(header, Header::default());
/// ```
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Header<'a> {
    /// Set for a request that expects a response.
    pub identifier: Option<&'a str>,
    /// Unique id of the message. iOS sends a UUID in upper case.
    pub unique_identifier: Option<&'a str>,
}

/// A UUID as text: 36 characters, upper case.
///
/// The bytes are written as they are. The version and variant bits are
/// not set.
///
/// ```
/// use ratv_mrp::UuidText;
///
/// let text = UuidText::new([0xAB; 16]);
/// assert_eq!(text.as_str(), "ABABABAB-ABAB-ABAB-ABAB-ABABABABABAB");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UuidText([u8; UUID_TEXT_LEN]);

impl UuidText {
    /// Formats `bytes` without an allocation.
    #[must_use]
    pub const fn new(bytes: [u8; 16]) -> Self {
        const HEX: &[u8; 16] = b"0123456789ABCDEF";
        let mut text = [b'-'; UUID_TEXT_LEN];
        let mut at = 0;
        let mut i = 0;
        while i < bytes.len() {
            // The hyphen is already there.
            if is_group_start(i) {
                at += 1;
            }
            text[at] = HEX[(bytes[i] >> 4) as usize];
            text[at + 1] = HEX[(bytes[i] & 0x0F) as usize];
            at += 2;
            i += 1;
        }
        Self(text)
    }

    /// The text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        str::from_utf8(&self.0).expect("hex digits and hyphens")
    }
}

/// Appends `payload` as a length-prefixed `ProtocolMessage`.
///
/// Set [`Header::identifier`] for requests that expect a response.
pub fn encode<P: Payload>(payload: &P, header: Header<'_>, out: &mut BytesMut) {
    let _ = try_encode(payload, header, usize::MAX, out);
}

/// Like [`encode`], but only if the message with its length prefix is at
/// most `max` bytes. Otherwise returns that length and writes nothing.
///
/// # Errors
///
/// Returns the length of the message with its length prefix if it is over
/// `max`.
pub fn try_encode<P: Payload>(
    payload: &P,
    header: Header<'_>,
    max: usize,
    out: &mut BytesMut,
) -> Result<(), usize> {
    write_message(payload, header, None, max, out)
}

/// Largest encoded player path that is sent.
pub const MAX_PLAYER_PATH_LEN: usize = 12_288;

const ORIGIN_TYPE: u32 = 1;
const ORIGIN_DISPLAY_NAME: u32 = 2;
const ORIGIN_IDENTIFIER: u32 = 3;
const PATH_ORIGIN: u32 = 1;
const PATH_CLIENT: u32 = 2;
const PATH_PLAYER: u32 = 3;

/// An encoded `PlayerPath`, as iOS sends it. Cheap to clone.
/// `Debug` shows only the length.
#[derive(Clone, PartialEq, Eq)]
pub struct PlayerPathBytes(Bytes);

/// Shows only the length: the path has the name of the device and what it
/// said about its apps.
impl core::fmt::Debug for PlayerPathBytes {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("PlayerPathBytes")
            .field("len", &self.0.len())
            .finish()
    }
}

impl PlayerPathBytes {
    /// Origin of type 2 (`Custom`) with the name of the device and an
    /// identifier that is fixed for one connection, then the client and the
    /// player. The name and the identifier of the origin are always
    /// written. `None` if the result is over [`MAX_PLAYER_PATH_LEN`].
    #[must_use]
    pub fn new(
        origin_name: &str,
        origin_identifier: i32,
        player: ActivePlayer<'_>,
    ) -> Option<Self> {
        let custom = proto::origin::Type::Custom as u64;
        let identifier = i64::from(origin_identifier).cast_unsigned();
        let origin = key_len(ORIGIN_TYPE)
            + encoded_len_varint(custom)
            + text_len(ORIGIN_DISPLAY_NAME, origin_name)
            + key_len(ORIGIN_IDENTIFIER)
            + encoded_len_varint(identifier);
        let len = key_len(PATH_ORIGIN)
            + encoded_len_varint(origin as u64)
            + origin
            + prost::encoding::message::encoded_len(PATH_CLIENT, player.client)
            + player
                .player
                .map_or(0, |p| prost::encoding::message::encoded_len(PATH_PLAYER, p));
        if len > MAX_PLAYER_PATH_LEN {
            return None;
        }
        let mut out = BytesMut::with_capacity(len);
        encode_key(PATH_ORIGIN, WireType::LengthDelimited, &mut out);
        encode_varint(origin as u64, &mut out);
        encode_key(ORIGIN_TYPE, WireType::Varint, &mut out);
        encode_varint(custom, &mut out);
        write_text(ORIGIN_DISPLAY_NAME, origin_name, &mut out);
        encode_key(ORIGIN_IDENTIFIER, WireType::Varint, &mut out);
        encode_varint(identifier, &mut out);
        prost::encoding::message::encode(PATH_CLIENT, player.client, &mut out);
        if let Some(p) = player.player {
            prost::encoding::message::encode(PATH_PLAYER, p, &mut out);
        }
        debug_assert_eq!(out.len(), len);
        let bytes = out.freeze();
        // The first clone moves the buffer to shared storage, which
        // allocates. Done here, so no later clone pays for it.
        drop(bytes.clone());
        Some(Self(bytes))
    }

    /// The encoded `PlayerPath` message.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

/// A message with a `playerPath` field.
pub trait PathPayload: Payload {
    /// Field number of `playerPath`.
    const PLAYER_PATH_FIELD: u32;
    /// True if the message has its own `playerPath`.
    fn has_player_path(&self) -> bool;
}

impl PathPayload for proto::SendCommandMessage {
    const PLAYER_PATH_FIELD: u32 = 3;

    fn has_player_path(&self) -> bool {
        self.player_path.is_some()
    }
}

impl PathPayload for proto::PlaybackQueueRequestMessage {
    const PLAYER_PATH_FIELD: u32 = 14;

    fn has_player_path(&self) -> bool {
        self.player_path.is_some()
    }
}

/// Like [`try_encode`], with `path` appended as the `playerPath` field.
///
/// Nothing is appended if the payload has its own path. The result decodes
/// to the same message as a payload with the field set. Allocates nothing
/// for the path.
///
/// # Errors
///
/// Returns the length of the message with its length prefix and the path
/// if it is over `max`.
pub fn try_encode_with_path<P: PathPayload>(
    payload: &P,
    header: Header<'_>,
    path: Option<&PlayerPathBytes>,
    max: usize,
    out: &mut BytesMut,
) -> Result<(), usize> {
    let path = path
        .filter(|_| !payload.has_player_path())
        .map(|p| (P::PLAYER_PATH_FIELD, p.as_bytes()));
    write_message(payload, header, path, max, out)
}

/// Writes `payload` if the message with its length prefix is at most `max`
/// bytes. `extra` is a field number and the bytes of an encoded message
/// that is appended to the payload as that field.
fn write_message<P: Payload>(
    payload: &P,
    header: Header<'_>,
    extra: Option<(u32, &[u8])>,
    max: usize,
    out: &mut BytesMut,
) -> Result<(), usize> {
    let extra_len = extra.map_or(0, |(field, bytes)| {
        key_len(field) + encoded_len_varint(bytes.len() as u64) + bytes.len()
    });
    let body = payload.encoded_len() + extra_len;
    let field = key_len(P::FIELD) + encoded_len_varint(body as u64) + body;
    let len = message_len(P::TYPE, header, field);
    let total = encoded_len_varint(len as u64) + len;
    if total > max {
        return Err(total);
    }
    write_header(P::TYPE, header, len, out);
    encode_key(P::FIELD, WireType::LengthDelimited, out);
    encode_varint(body as u64, out);
    payload.encode_raw(out);
    if let Some((field, bytes)) = extra {
        encode_key(field, WireType::LengthDelimited, out);
        encode_varint(bytes.len() as u64, out);
        out.extend_from_slice(bytes);
    }
    Ok(())
}

/// Appends a length-prefixed `ProtocolMessage` that has only a type,
/// for example `GET_KEYBOARD_SESSION_MESSAGE`.
pub fn encode_type(kind: proto::protocol_message::Type, header: Header<'_>, out: &mut BytesMut) {
    let len = message_len(kind as i32, header, 0);
    write_header(kind as i32, header, len, out);
}

/// Length of a text field with its key and length.
const fn text_len(field: u32, text: &str) -> usize {
    key_len(field) + encoded_len_varint(text.len() as u64) + text.len()
}

fn write_text(field: u32, text: &str, out: &mut BytesMut) {
    encode_key(field, WireType::LengthDelimited, out);
    encode_varint(text.len() as u64, out);
    out.extend_from_slice(text.as_bytes());
}

/// Length of a `ProtocolMessage` without its length prefix. `rest` is the
/// length of what follows the type and the fields of `header`.
fn message_len(kind: i32, header: Header<'_>, rest: usize) -> usize {
    let kind = i64::from(kind).cast_unsigned();
    let mut len = key_len(TYPE) + encoded_len_varint(kind) + rest;
    if let Some(id) = header.identifier {
        len += text_len(IDENTIFIER, id);
    }
    if let Some(id) = header.unique_identifier {
        len += text_len(UNIQUE_IDENTIFIER, id);
    }
    len
}

/// Writes the length prefix, the type and the fields of `header`. `len` is
/// the length of the message from [`message_len`].
fn write_header(kind: i32, header: Header<'_>, len: usize, out: &mut BytesMut) {
    let kind = i64::from(kind).cast_unsigned();
    out.reserve(encoded_len_varint(len as u64) + len);
    encode_varint(len as u64, out);
    encode_key(TYPE, WireType::Varint, out);
    encode_varint(kind, out);
    if let Some(id) = header.identifier {
        write_text(IDENTIFIER, id, out);
    }
    if let Some(id) = header.unique_identifier {
        write_text(UNIQUE_IDENTIFIER, id, out);
    }
}

/// Splits length-prefixed messages.
pub const fn frames(data: Bytes) -> Frames {
    Frames { buf: data }
}

/// Iterator returned by [`frames`]. Stops after the first error.
#[derive(Debug)]
pub struct Frames {
    buf: Bytes,
}

impl Iterator for Frames {
    type Item = Result<Envelope, Error>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.buf.is_empty() {
            return None;
        }
        let result = next_frame(&mut self.buf).and_then(Envelope::decode);
        if result.is_err() {
            self.buf.clear();
        }
        Some(result)
    }
}

fn next_frame(buf: &mut Bytes) -> Result<Bytes, Error> {
    let len = usize::try_from(decode_varint(buf)?)
        .ok()
        .filter(|&n| n <= buf.len())
        .ok_or(Error::Truncated)?;
    Ok(buf.split_to(len))
}

fn skip(buf: &mut Bytes, n: usize) -> Result<(), Error> {
    if buf.len() < n {
        return Err(Error::Truncated);
    }
    buf.advance(n);
    Ok(())
}

fn utf8(b: Bytes) -> Result<Bytes, Error> {
    str::from_utf8(&b).map_err(|_| Error::Utf8)?;
    Ok(b)
}

/// Protobuf `int32` and enums are sign-extended to 64 bits.
const fn to_i32(v: u64) -> i32 {
    v.cast_signed() as i32
}

/// Encodes `payload` and reads it back as one envelope.
#[cfg(test)]
pub(crate) fn test_envelope<P: Payload>(payload: &P, identifier: Option<&str>) -> Envelope {
    let header = Header {
        identifier,
        ..Header::default()
    };
    let mut out = BytesMut::new();
    encode(payload, header, &mut out);
    let mut it = frames(out.freeze());
    let env = it.next().unwrap().unwrap();
    assert!(it.next().is_none());
    env
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use prost::Message as _;

    use super::*;

    fn roundtrip<P: Payload>(p: &P, id: Option<&str>) -> Envelope {
        test_envelope(p, id)
    }

    /// A header with only the request identifier.
    const fn id(identifier: &str) -> Header<'_> {
        Header {
            identifier: Some(identifier),
            unique_identifier: None,
        }
    }

    /// Bytes 0x01, 0x23, 0x45 and so on, and their UUID text.
    const UUID_BYTES: [u8; 16] = [
        0x01, 0x23, 0x45, 0x67, 0x89, 0xAB, 0xCD, 0xEF, 0xFE, 0xDC, 0xBA, 0x98, 0x76, 0x54, 0x32,
        0x10,
    ];
    const UUID_TEXT: &str = "01234567-89AB-CDEF-FEDC-BA9876543210";

    fn decode_one(bytes: BytesMut) -> Envelope {
        let mut it = frames(bytes.freeze());
        let env = it.next().unwrap().unwrap();
        assert!(it.next().is_none());
        env
    }

    #[test]
    fn encode_decode() {
        let msg = proto::SendButtonEventMessage {
            usage_page: Some(1),
            usage: Some(0x89),
            button_down: Some(true),
        };
        let env = roundtrip(&msg, Some("abc"));
        assert_eq!(env.kind(), 39);
        assert_eq!(env.identifier(), Some("abc"));
        assert_eq!(env.payload_field(), Some(43));
        assert!(env.is::<proto::SendButtonEventMessage>());
        assert_eq!(env.payload::<proto::SendButtonEventMessage>().unwrap(), msg);
        assert!(env.error().is_none());
    }

    #[test]
    fn try_encode_limit() {
        let msg = proto::SetConnectionStateMessage { state: Some(2) };
        let mut full = BytesMut::new();
        encode(&msg, id("id"), &mut full);
        let mut out = BytesMut::from(&b"ab"[..]);
        assert_eq!(
            try_encode(&msg, id("id"), full.len() - 1, &mut out),
            Err(full.len())
        );
        assert_eq!(&out[..], b"ab");
        assert_eq!(try_encode(&msg, id("id"), full.len(), &mut out), Ok(()));
        assert_eq!(&out[2..], &full[..]);
    }

    /// The size check counts the unique identifier.
    #[test]
    fn try_encode_limit_counts_unique_identifier() {
        let msg = proto::SetConnectionStateMessage { state: Some(2) };
        let both = Header {
            identifier: Some("id"),
            unique_identifier: Some(UUID_TEXT),
        };
        let mut without = BytesMut::new();
        encode(&msg, id("id"), &mut without);
        let mut full = BytesMut::new();
        encode(&msg, both, &mut full);
        // Key of two bytes, length and text.
        assert_eq!(full.len(), without.len() + 2 + 1 + 36);
        let mut out = BytesMut::from(&b"ab"[..]);
        // Fits without field 85 and not with it.
        assert_eq!(try_encode(&msg, id("id"), without.len(), &mut out), Ok(()));
        out.truncate(2);
        assert_eq!(
            try_encode(&msg, both, without.len(), &mut out),
            Err(full.len())
        );
        assert_eq!(
            try_encode(&msg, both, full.len() - 1, &mut out),
            Err(full.len())
        );
        assert_eq!(&out[..], b"ab");
        assert_eq!(try_encode(&msg, both, full.len(), &mut out), Ok(()));
        assert_eq!(&out[2..], &full[..]);
    }

    #[test]
    fn both_header_fields() {
        let msg = proto::SendButtonEventMessage {
            usage_page: Some(1),
            usage: Some(0x89),
            button_down: Some(true),
        };
        let header = Header {
            identifier: Some("abc"),
            unique_identifier: Some(UUID_TEXT),
        };
        let mut out = BytesMut::new();
        encode(&msg, header, &mut out);
        let full = proto::ProtocolMessage {
            r#type: Some(39),
            identifier: Some("abc".into()),
            unique_identifier: Some(UUID_TEXT.into()),
            send_button_event_message: Some(msg),
            ..Default::default()
        };
        assert_eq!(
            proto::ProtocolMessage::decode_length_delimited(&out[..]).unwrap(),
            full
        );
        let env = decode_one(out);
        assert_eq!(env.identifier(), Some("abc"));
        assert_eq!(env.unique_identifier(), Some(UUID_TEXT));
        assert_eq!(env.payload::<proto::SendButtonEventMessage>().unwrap(), msg);
    }

    #[test]
    fn empty_header() {
        let msg = proto::SetConnectionStateMessage { state: Some(2) };
        let mut out = BytesMut::new();
        encode(&msg, Header::default(), &mut out);
        let full = proto::ProtocolMessage {
            r#type: Some(38),
            set_connection_state_message: Some(msg),
            ..Default::default()
        };
        assert_eq!(&out[..], &full.encode_length_delimited_to_vec()[..]);
        let env = decode_one(out);
        assert_eq!(env.identifier(), None);
        assert_eq!(env.unique_identifier(), None);
    }

    #[test]
    fn only_unique_identifier() {
        let msg = proto::SetConnectionStateMessage { state: Some(3) };
        let header = Header {
            identifier: None,
            unique_identifier: Some(UUID_TEXT),
        };
        let mut out = BytesMut::new();
        encode(&msg, header, &mut out);
        let env = decode_one(out);
        assert_eq!(env.identifier(), None);
        assert_eq!(env.unique_identifier(), Some(UUID_TEXT));
        assert_eq!(
            env.payload::<proto::SetConnectionStateMessage>().unwrap(),
            msg
        );
    }

    #[test]
    fn uuid_text() {
        let text = UuidText::new(UUID_BYTES);
        assert_eq!(text.as_str(), UUID_TEXT);
        assert_eq!(text.as_str().len(), 36);
        assert_eq!(
            UuidText::new([0; 16]).as_str(),
            "00000000-0000-0000-0000-000000000000"
        );
        assert_eq!(
            UuidText::new([0xFF; 16]).as_str(),
            "FFFFFFFF-FFFF-FFFF-FFFF-FFFFFFFFFFFF"
        );
    }

    #[test]
    fn identifier_uuid_round_trip() {
        let msg = proto::SetConnectionStateMessage { state: Some(2) };
        let text = UuidText::new(UUID_BYTES);
        let env = roundtrip(&msg, Some(text.as_str()));
        assert_eq!(env.identifier_uuid(), Some(UUID_BYTES));
        let lower = UUID_TEXT.to_ascii_lowercase();
        assert_eq!(
            roundtrip(&msg, Some(&lower)).identifier_uuid(),
            Some(UUID_BYTES)
        );
        let mixed = "01234567-89ab-CDEF-fedc-Ba9876543210";
        assert_eq!(
            roundtrip(&msg, Some(mixed)).identifier_uuid(),
            Some(UUID_BYTES)
        );
    }

    #[test]
    fn identifier_uuid_rejects_other_text() {
        let msg = proto::SetConnectionStateMessage { state: Some(2) };
        assert_eq!(roundtrip(&msg, None).identifier_uuid(), None);
        for text in [
            "",
            "7",
            "item",
            // A character that is no hex digit.
            "0123456G-89AB-CDEF-FEDC-BA9876543210",
            // A hyphen in the wrong place.
            "012345678-9AB-CDEF-FEDC-BA9876543210",
            "01234567-89AB-CDEF-FEDC0BA9876543210",
            "01234567089AB-CDEF-FEDC-BA9876543210",
            // A hyphen in place of a digit.
            "0123456--89AB-CDEF-FEDC-BA9876543210",
            // 35, 37 and 32 characters.
            "01234567-89AB-CDEF-FEDC-BA987654321",
            "01234567-89AB-CDEF-FEDC-BA98765432100",
            "0123456789ABCDEFFEDCBA9876543210",
        ] {
            assert_eq!(
                roundtrip(&msg, Some(text)).identifier_uuid(),
                None,
                "{text}"
            );
        }
    }

    #[test]
    fn matches_prost_encoding() {
        let msg = proto::SetConnectionStateMessage { state: Some(2) };
        let mut ours = BytesMut::new();
        encode(&msg, id("id"), &mut ours);
        let full = proto::ProtocolMessage {
            r#type: Some(38),
            identifier: Some("id".into()),
            set_connection_state_message: Some(msg),
            ..Default::default()
        };
        let reference = full.encode_length_delimited_to_vec();
        assert_eq!(&ours[..], &reference[..]);
    }

    #[test]
    fn decodes_header_fields() {
        let full = proto::ProtocolMessage {
            r#type: Some(2),
            identifier: Some("x".into()),
            authentication_token: Some("t".into()),
            error_code: Some(6),
            timestamp: Some(99),
            error_description: Some("bad".into()),
            unique_identifier: Some("u".into()),
            send_command_result_message: Some(proto::SendCommandResultMessage::default()),
            ..Default::default()
        };
        let env = Envelope::decode(full.encode_to_vec().into()).unwrap();
        assert_eq!(env.kind(), 2);
        assert_eq!(env.identifier(), Some("x"));
        assert_eq!(env.error_code(), 6);
        assert_eq!(env.timestamp(), Some(99));
        assert_eq!(env.error_description(), Some("bad"));
        assert_eq!(env.unique_identifier(), Some("u"));
        assert!(env.is::<proto::SendCommandResultMessage>());
        match env.error().unwrap() {
            Error::Device { code, description } => {
                assert_eq!(code, 6);
                assert_eq!(description, "bad");
            }
            other => panic!("unexpected {other}"),
        }
    }

    #[test]
    fn negative_enum() {
        let mut out = BytesMut::new();
        encode_key(TYPE, WireType::Varint, &mut out);
        encode_varint((-1i64).cast_unsigned(), &mut out);
        assert_eq!(Envelope::decode(out.freeze()).unwrap().kind(), -1);
    }

    #[test]
    fn skips_fixed_fields() {
        let mut out = BytesMut::new();
        encode_key(200, WireType::SixtyFourBit, &mut out);
        out.extend_from_slice(&[0; 8]);
        encode_key(201, WireType::ThirtyTwoBit, &mut out);
        out.extend_from_slice(&[0; 4]);
        encode_key(TYPE, WireType::Varint, &mut out);
        encode_varint(5, &mut out);
        let env = Envelope::decode(out.freeze()).unwrap();
        assert_eq!(env.kind(), 5);
        assert_eq!(env.payload_field(), None);
    }

    #[test]
    fn type_only() {
        let mut out = BytesMut::new();
        encode_type(
            proto::protocol_message::Type::GetKeyboardSessionMessage,
            id("k"),
            &mut out,
        );
        let env = frames(out.freeze()).next().unwrap().unwrap();
        assert_eq!(env.kind(), 24);
        assert_eq!(env.identifier(), Some("k"));
        assert_eq!(env.unique_identifier(), None);
        assert_eq!(env.payload_field(), None);
    }

    #[test]
    fn type_only_with_both_fields() {
        let header = Header {
            identifier: Some("k"),
            unique_identifier: Some(UUID_TEXT),
        };
        let mut out = BytesMut::new();
        encode_type(
            proto::protocol_message::Type::GetKeyboardSessionMessage,
            header,
            &mut out,
        );
        let full = proto::ProtocolMessage {
            r#type: Some(24),
            identifier: Some("k".into()),
            unique_identifier: Some(UUID_TEXT.into()),
            ..Default::default()
        };
        assert_eq!(&out[..], &full.encode_length_delimited_to_vec()[..]);
        let env = decode_one(out);
        assert_eq!(env.kind(), 24);
        assert_eq!(env.identifier(), Some("k"));
        assert_eq!(env.unique_identifier(), Some(UUID_TEXT));
        assert_eq!(env.payload_field(), None);
    }

    #[test]
    fn wrong_payload() {
        let env = roundtrip(&proto::SetConnectionStateMessage::default(), None);
        assert!(matches!(
            env.payload::<proto::SetStateMessage>(),
            Err(Error::UnexpectedPayload {
                expected: 9,
                actual: Some(_)
            })
        ));
        assert_eq!(env.identifier(), None);
    }

    #[test]
    fn errors() {
        assert!(matches!(
            Envelope::decode(Bytes::from_static(&[0x12, 0x05, b'a'])),
            Err(Error::Truncated)
        ));
        assert!(matches!(
            Envelope::decode(Bytes::from_static(&[0x12, 0x01, 0xff])),
            Err(Error::Utf8)
        ));
        assert!(matches!(
            Envelope::decode(Bytes::from_static(&[0x0b])),
            Err(Error::WireType(3))
        ));
        assert!(matches!(
            Envelope::decode(Bytes::from_static(&[0x09, 0x00])),
            Err(Error::Truncated)
        ));
        let mut it = frames(Bytes::from_static(&[0x05, 0x08]));
        assert!(matches!(it.next(), Some(Err(Error::Truncated))));
        assert!(it.next().is_none());
    }

    #[test]
    fn multiple_frames() {
        let mut out = BytesMut::new();
        encode_type(
            proto::protocol_message::Type::GetKeyboardSessionMessage,
            id("1"),
            &mut out,
        );
        encode(
            &proto::SetConnectionStateMessage { state: Some(2) },
            Header::default(),
            &mut out,
        );
        let kinds: Vec<i32> = frames(out.freeze()).map(|e| e.unwrap().kind()).collect();
        assert_eq!(kinds, [24, 38]);
    }

    fn app_client() -> proto::NowPlayingClient {
        proto::NowPlayingClient {
            process_identifier: Some(42),
            bundle_identifier: Some("app".into()),
            display_name: Some("App".into()),
            ..Default::default()
        }
    }

    fn app_player() -> proto::NowPlayingPlayer {
        proto::NowPlayingPlayer {
            identifier: Some("player-1".into()),
            display_name: Some("Player".into()),
            ..Default::default()
        }
    }

    /// The four characters `ABCD`, first character in the highest byte.
    const ORIGIN_ID: i32 = 0x4142_4344;

    fn path_bytes(name: &str) -> Option<PlayerPathBytes> {
        let (client, player) = (app_client(), app_player());
        let active = ActivePlayer {
            client: &client,
            player: Some(&player),
        };
        PlayerPathBytes::new(name, ORIGIN_ID, active)
    }

    /// The path of [`path_bytes`] as a message.
    fn path_message(name: &str) -> proto::PlayerPath {
        proto::PlayerPath {
            origin: Some(proto::Origin {
                r#type: Some(2),
                display_name: Some(name.into()),
                identifier: Some(ORIGIN_ID),
                device_info: None,
                is_locally_hosted: None,
            }),
            client: Some(app_client()),
            player: Some(app_player()),
        }
    }

    #[test]
    fn player_path_bytes() {
        let bytes = path_bytes("TV").unwrap();
        let path = proto::PlayerPath::decode(bytes.as_bytes()).unwrap();
        assert_eq!(path, path_message("TV"));
        assert_eq!(path.encoded_len(), bytes.as_bytes().len());

        // Without a player the path has no player part.
        let client = app_client();
        let active = ActivePlayer {
            client: &client,
            player: None,
        };
        let bytes = PlayerPathBytes::new("TV", ORIGIN_ID, active).unwrap();
        let path = proto::PlayerPath::decode(bytes.as_bytes()).unwrap();
        assert_eq!(path.player, None);
        assert_eq!(path.client, Some(app_client()));
        assert_eq!(path.origin, path_message("TV").origin);

        // An empty name and the identifier 0 are written.
        let bytes = PlayerPathBytes::new("", 0, active).unwrap();
        let origin = proto::PlayerPath::decode(bytes.as_bytes())
            .unwrap()
            .origin
            .unwrap();
        assert_eq!(origin.display_name.as_deref(), Some(""));
        assert_eq!(origin.identifier, Some(0));
        assert_eq!(origin.r#type, Some(2));
    }

    #[test]
    fn player_path_bound() {
        // The shortest name that is over the bound.
        let over = (12_000..13_000)
            .find(|&n| path_bytes(&"a".repeat(n)).is_none())
            .unwrap();
        let name = "a".repeat(over);
        assert_eq!(path_message(&name).encoded_len(), MAX_PLAYER_PATH_LEN + 1);
        let name = "a".repeat(over - 1);
        let bytes = path_bytes(&name).unwrap();
        assert_eq!(bytes.as_bytes().len(), MAX_PLAYER_PATH_LEN);
        assert_eq!(
            proto::PlayerPath::decode(bytes.as_bytes()).unwrap(),
            path_message(&name)
        );
    }

    #[test]
    fn player_path_debug_shows_only_the_length() {
        let (client, player) = (app_client(), app_player());
        let active = ActivePlayer {
            client: &client,
            player: Some(&player),
        };
        let bytes = PlayerPathBytes::new("TV", ORIGIN_ID, active).unwrap();
        let text = format!("{bytes:?}");
        assert_eq!(
            text,
            format!("PlayerPathBytes {{ len: {} }}", bytes.as_bytes().len())
        );
        assert!(!text.contains("TV") && !text.contains("app"), "{text}");
    }

    /// Encodes `msg` with `path` appended and decodes the payload.
    fn with_path<P: PathPayload>(msg: &P, path: Option<&PlayerPathBytes>) -> P {
        let header = Header {
            identifier: Some(UUID_TEXT),
            unique_identifier: Some(UUID_TEXT),
        };
        let mut out = BytesMut::new();
        try_encode_with_path(msg, header, path, usize::MAX, &mut out).unwrap();
        let env = decode_one(out);
        assert_eq!(env.identifier(), Some(UUID_TEXT));
        assert_eq!(env.unique_identifier(), Some(UUID_TEXT));
        env.payload().unwrap()
    }

    #[test]
    fn appended_path_is_the_player_path_field() {
        let bytes = path_bytes("TV").unwrap();
        let play = crate::messages::command(proto::Command::Play);
        let expected = proto::SendCommandMessage {
            player_path: Some(path_message("TV")),
            ..play.clone()
        };
        assert_eq!(with_path(&play, Some(&bytes)), expected);

        let request = crate::messages::playback_queue_item();
        let expected = proto::PlaybackQueueRequestMessage {
            player_path: Some(path_message("TV")),
            ..request.clone()
        };
        assert_eq!(with_path(&request, Some(&bytes)), expected);
    }

    #[test]
    fn own_path_is_kept() {
        let bytes = path_bytes("TV").unwrap();
        let own = proto::SendCommandMessage {
            player_path: Some(path_message("Other")),
            ..crate::messages::command(proto::Command::Play)
        };
        assert_eq!(with_path(&own, Some(&bytes)), own);
        // One path field: the output is the one of `try_encode`.
        let (mut plain, mut out) = (BytesMut::new(), BytesMut::new());
        try_encode(&own, id("x"), usize::MAX, &mut plain).unwrap();
        try_encode_with_path(&own, id("x"), Some(&bytes), usize::MAX, &mut out).unwrap();
        assert_eq!(out, plain);
    }

    #[test]
    fn no_path_bytes_is_try_encode() {
        let request = crate::messages::playback_queue_details(10);
        let play = crate::messages::command(proto::Command::Play);
        let (mut plain, mut out) = (BytesMut::new(), BytesMut::new());
        try_encode(&request, id("x"), usize::MAX, &mut plain).unwrap();
        try_encode(&play, id("y"), usize::MAX, &mut plain).unwrap();
        try_encode_with_path(&request, id("x"), None, usize::MAX, &mut out).unwrap();
        try_encode_with_path(&play, id("y"), None, usize::MAX, &mut out).unwrap();
        assert_eq!(out, plain);
    }

    /// The size check, the length of the message and the length of the
    /// payload count the appended field.
    #[test]
    fn path_counts_in_the_size_check() {
        let bytes = path_bytes("TV").unwrap();
        let play = crate::messages::command(proto::Command::Play);
        let mut plain = BytesMut::new();
        try_encode(&play, id("x"), usize::MAX, &mut plain).unwrap();
        let mut full = BytesMut::new();
        try_encode_with_path(&play, id("x"), Some(&bytes), usize::MAX, &mut full).unwrap();
        // Key, length and bytes of the path.
        assert_eq!(full.len(), plain.len() + 1 + 1 + bytes.as_bytes().len());
        let mut out = BytesMut::from(&b"ab"[..]);
        assert_eq!(
            try_encode_with_path(&play, id("x"), Some(&bytes), plain.len(), &mut out),
            Err(full.len())
        );
        assert_eq!(
            try_encode_with_path(&play, id("x"), Some(&bytes), full.len() - 1, &mut out),
            Err(full.len())
        );
        assert_eq!(&out[..], b"ab");
        assert_eq!(
            try_encode_with_path(&play, id("x"), Some(&bytes), full.len(), &mut out),
            Ok(())
        );
        assert_eq!(&out[2..], &full[..]);
        // The frame prefix covers the path: one frame, and nothing after it.
        let env = decode_one(full);
        let decoded: proto::SendCommandMessage = env.payload().unwrap();
        assert_eq!(decoded.player_path, Some(path_message("TV")));
    }

    proptest! {
        #[test]
        fn decode_never_panics(data in proptest::collection::vec(any::<u8>(), 0..256)) {
            let _ = Envelope::decode(Bytes::from(data.clone()));
            let _ = frames(Bytes::from(data)).count();
        }
    }
}
