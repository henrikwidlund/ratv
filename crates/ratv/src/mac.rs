//! MAC address type.

use std::fmt;
use std::str::FromStr;

use crate::{Argument, Error};

/// Length of `AA:BB:CC:DD:EE:FF`.
pub(crate) const TEXT_LEN: usize = 17;

/// A MAC address, for example `AA:BB:CC:DD:EE:FF`.
///
/// Parsing takes six pairs of hex digits in upper or lower case, separated by
/// `:` or by `-`. All five separators must be the same. Other text, also
/// spaces, fails with [`Error::InvalidArgument`] with
/// [`Argument::MacAddress`].
///
/// `Display` writes upper case hex digits with `:`.
///
/// ```
/// # #[cfg(any(feature = "companion", feature = "mrp"))]
/// # {
/// use ratv::MacAddress;
///
/// let mac: MacAddress = "aa-bb-cc-dd-ee-0f".parse().unwrap();
/// assert_eq!(mac, MacAddress([0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0x0F]));
/// assert_eq!(mac.to_string(), "AA:BB:CC:DD:EE:0F");
/// # }
/// ```
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct MacAddress(pub [u8; 6]);

impl MacAddress {
    /// Writes `AA:BB:CC:DD:EE:FF` to `buf` and returns it as text.
    pub(crate) fn encode(self, buf: &mut [u8; TEXT_LEN]) -> &str {
        const HEX: &[u8; 16] = b"0123456789ABCDEF";
        for (i, b) in self.0.into_iter().enumerate() {
            let at = i * 3;
            buf[at] = HEX[usize::from(b >> 4)];
            buf[at + 1] = HEX[usize::from(b & 0x0F)];
            if i < 5 {
                buf[at + 2] = b':';
            }
        }
        std::str::from_utf8(buf).expect("ASCII")
    }
}

/// The value of an ASCII hex digit.
const fn hex_digit(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

impl FromStr for MacAddress {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self, Error> {
        let invalid = || Error::InvalidArgument(Argument::MacAddress);
        let s: &[u8; TEXT_LEN] = s.as_bytes().try_into().map_err(|_| invalid())?;
        let sep = s[2];
        if sep != b':' && sep != b'-' {
            return Err(invalid());
        }
        let mut mac = [0; 6];
        for (i, byte) in mac.iter_mut().enumerate() {
            let at = i * 3;
            if i > 0 && s[at - 1] != sep {
                return Err(invalid());
            }
            let (Some(high), Some(low)) = (hex_digit(s[at]), hex_digit(s[at + 1])) else {
                return Err(invalid());
            };
            *byte = high << 4 | low;
        }
        Ok(Self(mac))
    }
}

impl fmt::Display for MacAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(self.encode(&mut [0; TEXT_LEN]))
    }
}

impl fmt::Debug for MacAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "MacAddress({self})")
    }
}

impl From<[u8; 6]> for MacAddress {
    fn from(bytes: [u8; 6]) -> Self {
        Self(bytes)
    }
}

impl From<MacAddress> for [u8; 6] {
    fn from(mac: MacAddress) -> Self {
        mac.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(s: &str) -> Option<MacAddress> {
        match s.parse() {
            Ok(mac) => Some(mac),
            Err(Error::InvalidArgument(Argument::MacAddress)) => None,
            Err(err) => panic!("{s:?}: {err}"),
        }
    }

    #[test]
    fn parses_valid_text() {
        let mac = MacAddress([0xAA, 0xBB, 0xCC, 0x0D, 0xE0, 0xFF]);
        for s in [
            "AA:BB:CC:0D:E0:FF",
            "aa:bb:cc:0d:e0:ff",
            "Aa:bB:cC:0d:E0:fF",
            "AA-BB-CC-0D-E0-FF",
            "aa-bb-cc-0d-e0-ff",
        ] {
            assert_eq!(parse(s), Some(mac), "{s}");
        }
        assert_eq!(parse("00:00:00:00:00:00"), Some(MacAddress([0; 6])));
        assert_eq!(parse("FF:FF:FF:FF:FF:FF"), Some(MacAddress([0xFF; 6])));
        assert_eq!(
            parse("09:af:AF:90:Fa:0f"),
            Some(MacAddress([9, 0xAF, 0xAF, 0x90, 0xFA, 0x0F]))
        );
    }

    #[test]
    fn refuses_invalid_text() {
        for s in [
            "",
            "AA:BB:CC:DD:EE",
            "AA:BB:CC:DD:EE:F",
            "AA:BB:CC:DD:EE:FF:",
            "AA:BB:CC:DD:EE:FF:00",
            ":AA:BB:CC:DD:EE:FF",
            "AA:BB:CC:DD:EE:FG",
            "GA:BB:CC:DD:EE:FF",
            "AA:BB:CC:DD:EE:+F",
            "AA:BB:CC:DD:EE:-F",
            "AA:BB:CC:DD:EE::F",
            "AA::B:CC:DD:EE:FF",
            "AA:BB:CC:DD:EEE:F",
            "A:BB:CC:DD:EE:FFF",
            "AA-BB:CC:DD:EE:FF",
            "AA:BB:CC:DD:EE-FF",
            "AA.BB.CC.DD.EE.FF",
            "AA BB CC DD EE FF",
            "AABBCCDDEEFF",
            "AABB.CCDD.EEFF",
            " AA:BB:CC:DD:EE:F",
            "AA:BB:CC:DD:EE:FF ",
            " AA:BB:CC:DD:EE:FF",
            "AA:BB:CC:DD:EE:\u{e9}",
            "\u{e9}:BB:CC:DD:EE:FF",
            "AA:BB:CC:DD:EE\u{e9}F",
            ":::::::::::::::::",
            "-----------------",
        ] {
            assert_eq!(parse(s), None, "{s:?}");
        }
    }

    #[test]
    fn display() {
        let mac = MacAddress([0xAA, 1, 2, 0x3C, 4, 0xFF]);
        assert_eq!(mac.to_string(), "AA:01:02:3C:04:FF");
        assert_eq!(format!("{mac:>19}"), "  AA:01:02:3C:04:FF");
        assert_eq!(format!("{mac:?}"), "MacAddress(AA:01:02:3C:04:FF)");
        assert_eq!(MacAddress([0; 6]).to_string(), "00:00:00:00:00:00");
    }

    #[test]
    fn display_parses_back() {
        let mut state = 0x9E37_79B9_7F4A_7C15_u64;
        for _ in 0..1000 {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            let bytes: [u8; 6] = state.to_le_bytes()[2..].try_into().unwrap();
            let mac = MacAddress(bytes);
            let text = mac.to_string();
            assert_eq!(parse(&text), Some(mac), "{text}");
            assert_eq!(parse(&text.to_ascii_lowercase()), Some(mac), "{text}");
            assert_eq!(parse(&text.replace(':', "-")), Some(mac), "{text}");
        }
    }

    #[test]
    fn bytes_convert() {
        let bytes = [1, 2, 3, 4, 5, 6];
        assert_eq!(<[u8; 6]>::from(MacAddress::from(bytes)), bytes);
    }

    #[test]
    fn invalid_display() {
        let err = "x".parse::<MacAddress>().unwrap_err();
        assert_eq!(err.to_string(), "invalid MAC address");
        assert!(!err.is_transient());
    }
}
