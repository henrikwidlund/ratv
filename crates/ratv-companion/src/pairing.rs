//! HAP pairing over Companion frames.
//!
//! Pairing TLV8 is sent in the `_pd` field of an OPACK dictionary.
//! Pair-setup messages also carry `_pwTy: 1` (PIN), pair-verify messages `_auTy: 4`.
//! A device that refuses the pairing can answer with `_ec` and `_em`
//! and no `_pd`. Such a reply is read as [`Error::Device`].

use std::borrow::Cow;

use ratv_codec::opack::{self, Encoder, Value};

use crate::message::device_error;
use crate::{Error, Frame, FrameType};

/// Payload bytes shown in [`Error::PairingReply`].
const REPLY_HEAD: usize = 64;

/// Pairing flow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    /// Pair-setup (PIN).
    Setup,
    /// Pair-verify.
    Verify,
}

impl Flow {
    /// Frame type for the first (`first == true`) or a later message.
    #[must_use]
    pub const fn frame_type(self, first: bool) -> FrameType {
        match (self, first) {
            (Self::Setup, true) => FrameType::PAIR_SETUP_START,
            (Self::Setup, false) => FrameType::PAIR_SETUP_NEXT,
            (Self::Verify, true) => FrameType::PAIR_VERIFY_START,
            (Self::Verify, false) => FrameType::PAIR_VERIFY_NEXT,
        }
    }
}

/// Wraps pairing TLV8 in an OPACK payload.
pub fn encode(flow: Flow, tlv: &[u8], out: &mut Vec<u8>) {
    let (key, value) = match flow {
        Flow::Setup => ("_pwTy", 1),
        Flow::Verify => ("_auTy", 4),
    };
    Encoder::new(out).dict(2, |e| {
        e.str("_pd").data(tlv);
        e.str(key).int(value);
    });
}

/// Extracts the pairing TLV8 from a received payload.
///
/// A dictionary with `_pd` data gives the data, also when it has `_ec`.
///
/// # Errors
/// [`Error::Device`] for a dictionary without `_pd` data that has an integer
/// `_ec` or a string `_em`: the code is 0 without such an `_ec`, the domain
/// (`_ed`) and the message are empty when missing.
/// [`Error::InvalidField`] for every other payload without `_pd` data.
/// [`Error::Opack`] for a payload that is not valid OPACK.
pub fn decode(payload: &[u8]) -> Result<Cow<'_, [u8]>, Error> {
    let value = opack::decode(payload)?;
    let Value::Dict(mut entries) = value else {
        return Err(Error::InvalidField("_pd"));
    };
    let data = entries
        .iter()
        .position(|(k, v)| matches!((k, v), (Value::Str(k), Value::Data(_)) if k == "_pd"));
    if let Some(index) = data
        && let (_, Value::Data(data)) = entries.swap_remove(index)
    {
        return Ok(data);
    }
    Err(device_error(&Value::Dict(entries)).unwrap_or(Error::InvalidField("_pd")))
}

/// Extracts the pairing TLV8 from a reply frame.
///
/// # Errors
/// [`Error::Device`] as [`decode`] returns it. For every other error of
/// [`decode`], [`Error::PairingReply`] with the frame type, the length, the
/// first bytes and that error as the source.
pub fn decode_reply(frame: &Frame) -> Result<Cow<'_, [u8]>, Error> {
    let payload = &frame.payload;
    decode(payload).map_err(|e| match e {
        Error::Device { .. } => e,
        e => Error::PairingReply {
            ty: frame.ty.0,
            len: payload.len(),
            head: payload[..payload.len().min(REPLY_HEAD)].to_vec(),
            source: Box::new(e),
        },
    })
}

/// Device information sent to the Apple TV during pair-setup (M5).
#[derive(Debug, Clone, Copy)]
pub struct ClientInfo<'a> {
    /// Pairing identifier. Must match the HAP identifier.
    pub account_id: &'a str,
    /// Name shown in the Apple TV settings.
    pub name: &'a str,
    /// Device model, for example `iPhone10,6`.
    pub model: &'a str,
    /// MAC address bytes.
    pub mac: [u8; 6],
    /// Random 16-byte identity resolving key.
    pub alt_irk: [u8; 16],
}

impl ClientInfo<'_> {
    /// Encodes the info as OPACK for the HAP `NAME` item.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(128);
        Encoder::new(&mut out).dict(6, |e| {
            e.str("accountID").str(self.account_id);
            e.str("altIRK").data(&self.alt_irk);
            e.str("mac").data(&self.mac);
            e.str("model").str(self.model);
            e.str("name").str(self.name);
            e.str("wifiMAC").data(&self.mac);
        });
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_types() {
        assert_eq!(Flow::Setup.frame_type(true), FrameType::PAIR_SETUP_START);
        assert_eq!(Flow::Setup.frame_type(false), FrameType::PAIR_SETUP_NEXT);
        assert_eq!(Flow::Verify.frame_type(true), FrameType::PAIR_VERIFY_START);
        assert_eq!(Flow::Verify.frame_type(false), FrameType::PAIR_VERIFY_NEXT);
    }

    #[test]
    fn roundtrip() {
        for flow in [Flow::Setup, Flow::Verify] {
            let mut out = Vec::new();
            encode(flow, &[6, 1, 1], &mut out);
            assert_eq!(&*decode(&out).unwrap(), &[6, 1, 1]);
            let v = opack::decode(&out).unwrap();
            let expected = if flow == Flow::Setup {
                ("_pwTy", 1)
            } else {
                ("_auTy", 4)
            };
            assert_eq!(v.get(expected.0).and_then(Value::as_i64), Some(expected.1));
        }
    }

    #[test]
    fn decode_errors() {
        assert!(matches!(decode(&[0x09]), Err(Error::InvalidField("_pd"))));
        let mut out = Vec::new();
        Encoder::new(&mut out).dict(1, |e| {
            e.str("_pd").str("not data");
        });
        assert!(matches!(decode(&out), Err(Error::InvalidField("_pd"))));
        assert!(matches!(decode(&[0x00]), Err(Error::Opack(_))));
    }

    #[test]
    fn decode_reply_shows_frame() {
        let frame = Frame {
            ty: FrameType::PAIR_SETUP_NEXT,
            payload: vec![0xE1; 100].into(),
        };
        let err = decode_reply(&frame).unwrap_err();
        let Error::PairingReply { ty, len, head, .. } = &err else {
            panic!("{err:?}");
        };
        assert_eq!((*ty, *len, head.len()), (4, 100, 64));
        let text = err.to_string();
        assert!(text.contains("frame type 4, 100 bytes"), "{text}");
        assert!(text.ends_with(&"e1".repeat(64)), "{text}");

        let empty = Frame {
            ty: FrameType::PAIR_SETUP_NEXT,
            payload: bytes::Bytes::new(),
        };
        let text = decode_reply(&empty).unwrap_err().to_string();
        assert!(text.contains("unexpected end of input"), "{text}");
        assert!(text.ends_with("0 bytes, starts with "), "{text}");

        let ok = Frame {
            ty: FrameType::PAIR_SETUP_NEXT,
            payload: {
                let mut out = Vec::new();
                encode(Flow::Setup, &[6, 1, 2], &mut out);
                out.into()
            },
        };
        assert_eq!(&*decode_reply(&ok).unwrap(), &[6, 1, 2]);
    }

    /// Reply to pair-setup M1 of an Apple TV 4K (AppleTV18,1), tvOS 27.3.1,
    /// with "Allow Access" set to "Only People Sharing This Home".
    const HOME_ONLY_REPLY: [u8; 40] = [
        0xE2, 0x43, 0x5F, 0x65, 0x63, 0x31, 0x88, 0xE5, 0x43, 0x5F, 0x65, 0x6D, 0x5B, 0x4E, 0x6F,
        0x6E, 0x2D, 0x68, 0x6F, 0x6D, 0x65, 0x20, 0x61, 0x63, 0x63, 0x65, 0x73, 0x73, 0x20, 0x6E,
        0x6F, 0x74, 0x20, 0x61, 0x6C, 0x6C, 0x6F, 0x77, 0x65, 0x64,
    ];

    fn device(code: i64, domain: &str, message: &str) -> Error {
        Error::Device {
            code,
            domain: domain.to_owned(),
            message: message.to_owned(),
        }
    }

    #[test]
    fn decode_device_error_of_home_only_reply() {
        let value = opack::decode(&HOME_ONLY_REPLY).unwrap();
        assert_eq!(value.get("_ec"), Some(&Value::Int(58_760)));
        assert_eq!(value.get("_ed"), None);

        let expected = device(58_760, "", "Non-home access not allowed");
        assert_eq!(decode(&HOME_ONLY_REPLY), Err(expected.clone()));

        let frame = Frame {
            ty: FrameType::PAIR_SETUP_NEXT,
            payload: bytes::Bytes::from_static(&HOME_ONLY_REPLY),
        };
        assert_eq!(frame.ty.0, 4);
        let err = decode_reply(&frame).unwrap_err();
        assert_eq!(err, expected);
        assert_eq!(
            err.to_string(),
            "device error 58760: \"Non-home access not allowed\""
        );
    }

    #[test]
    fn decode_device_error_fields() {
        // Only a message.
        let mut out = Vec::new();
        Encoder::new(&mut out).dict(1, |e| {
            e.str("_em").str("refused");
        });
        assert_eq!(decode(&out), Err(device(0, "", "refused")));

        // Only a code.
        out.clear();
        Encoder::new(&mut out).dict(1, |e| {
            e.str("_ec").int(7);
        });
        assert_eq!(decode(&out), Err(device(7, "", "")));

        // Code, domain and message.
        out.clear();
        Encoder::new(&mut out).dict(3, |e| {
            e.str("_ec").int(-6727);
            e.str("_ed").str("domain");
            e.str("_em").str("refused");
        });
        assert_eq!(decode(&out), Err(device(-6727, "domain", "refused")));

        // A code that is not an integer counts as missing.
        out.clear();
        Encoder::new(&mut out).dict(2, |e| {
            e.str("_ec").str("7");
            e.str("_em").str("refused");
        });
        assert_eq!(decode(&out), Err(device(0, "", "refused")));

        // `_pd` that is not data is not pairing data.
        out.clear();
        Encoder::new(&mut out).dict(2, |e| {
            e.str("_pd").str("not data");
            e.str("_ec").int(7);
        });
        assert_eq!(decode(&out), Err(device(7, "", "")));
    }

    #[test]
    fn decode_data_with_error_code() {
        for data_first in [true, false] {
            let mut out = Vec::new();
            Encoder::new(&mut out).dict(3, |e| {
                if data_first {
                    e.str("_pd").data(&[6, 1, 2]);
                }
                e.str("_ec").int(58_760);
                e.str("_em").str("refused");
                if !data_first {
                    e.str("_pd").data(&[6, 1, 2]);
                }
            });
            assert_eq!(&*decode(&out).unwrap(), &[6, 1, 2]);
            let frame = Frame {
                ty: FrameType::PAIR_SETUP_NEXT,
                payload: out.into(),
            };
            assert_eq!(&*decode_reply(&frame).unwrap(), &[6, 1, 2]);
        }
    }

    #[test]
    fn decode_reply_without_data_and_error() {
        let replies: [&dyn Fn(&mut Encoder<'_>); 3] = [
            // No `_pd`, no `_ec` and no `_em`.
            &|e| {
                e.dict(1, |e| {
                    e.str("_ed").str("domain");
                });
            },
            // `_ec` and `_em` of the wrong type.
            &|e| {
                e.dict(2, |e| {
                    e.str("_ec").str("7");
                    e.str("_em").int(7);
                });
            },
            &|e| {
                e.dict(0, |_| {});
            },
        ];
        for reply in replies {
            let mut out = Vec::new();
            reply(&mut Encoder::new(&mut out));
            assert_eq!(decode(&out), Err(Error::InvalidField("_pd")));
            let frame = Frame {
                ty: FrameType::PAIR_SETUP_NEXT,
                payload: out.clone().into(),
            };
            let err = decode_reply(&frame).unwrap_err();
            let Error::PairingReply {
                ty,
                len,
                head,
                source,
            } = err
            else {
                panic!("{err:?}");
            };
            assert_eq!((ty, len, head), (4, out.len(), out));
            assert_eq!(*source, Error::InvalidField("_pd"));
        }
    }

    #[test]
    fn client_info() {
        let info = ClientInfo {
            account_id: "id",
            name: "ratv",
            model: "iPhone10,6",
            mac: [1, 2, 3, 4, 5, 6],
            alt_irk: [7; 16],
        };
        let v = opack::decode(&info.encode()).unwrap().into_owned();
        assert_eq!(v.get("accountID").and_then(Value::as_str), Some("id"));
        assert_eq!(v.get("name").and_then(Value::as_str), Some("ratv"));
        assert_eq!(
            v.get("wifiMAC").and_then(Value::as_bytes),
            Some(&[1, 2, 3, 4, 5, 6][..])
        );
        assert_eq!(
            v.get("altIRK").and_then(Value::as_bytes),
            Some(&[7; 16][..])
        );
    }
}
