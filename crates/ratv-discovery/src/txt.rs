/// Parsed TXT record: `key=value` pairs. Keys compare case-insensitively.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Txt {
    entries: Vec<(String, String)>,
}

impl Txt {
    /// Parses raw TXT data (length-prefixed strings). Malformed tails are ignored.
    #[must_use]
    pub fn parse(data: &[u8]) -> Self {
        let mut entries = Vec::new();
        let mut pos = 0;
        while let Some(&len) = data.get(pos) {
            let Some(item) = data.get(pos + 1..pos + 1 + usize::from(len)) else {
                break;
            };
            pos += 1 + usize::from(len);
            if item.is_empty() {
                continue;
            }
            let (k, v) = item
                .iter()
                .position(|&b| b == b'=')
                .map_or((item, &[][..]), |i| (&item[..i], &item[i + 1..]));
            entries.push((
                String::from_utf8_lossy(k).into_owned(),
                String::from_utf8_lossy(v).into_owned(),
            ));
        }
        Self { entries }
    }

    /// Returns the value for `key`.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&str> {
        self.entries
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v.as_str())
    }

    /// Iterates over all entries.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.entries.iter().map(|(k, v)| (k.as_str(), v.as_str()))
    }

    /// Number of entries.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns true if there are no entries.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Parses AirPlay `features`: `0xLOW` or `0xLOW,0xHIGH` into one 64-bit value.
/// Each part is a hex number that fits in 32 bits, with or without `0x`
/// before it. White space around a part is ignored.
#[must_use]
pub(crate) fn parse_features(s: &str) -> Option<u64> {
    let mut parts = s.split(',');
    let parse = |p: &str| {
        let p = p.trim();
        let hex = p
            .strip_prefix("0x")
            .or_else(|| p.strip_prefix("0X"))
            .unwrap_or(p);
        // `from_str_radix` alone takes a sign.
        if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        u32::from_str_radix(hex, 16).ok()
    };
    let low = parse(parts.next()?)?;
    let high = match parts.next() {
        Some(p) => parse(p)?,
        None => 0,
    };
    if parts.next().is_some() {
        return None;
    }
    Some(u64::from(high) << 32 | u64::from(low))
}

/// Parses AirPlay `flags` and Companion `rpFl`: one hex number that fits in
/// 64 bits, with or without `0x` before it.
#[must_use]
pub(crate) fn parse_flags(s: &str) -> Option<u64> {
    let hex = s
        .strip_prefix("0x")
        .or_else(|| s.strip_prefix("0X"))
        .unwrap_or(s);
    // `from_str_radix` alone takes a sign.
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u64::from_str_radix(hex, 16).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_entries() {
        let t = Txt::parse(b"\x07model=X\x04flag\x00\x05a=b=c");
        assert_eq!(t.get("MODEL"), Some("X"));
        assert_eq!(t.get("flag"), Some(""));
        assert_eq!(t.get("a"), Some("b=c"));
        assert_eq!(t.len(), 3);
        assert!(!t.is_empty());
        assert_eq!(t.iter().count(), 3);
        assert!(Txt::parse(b"\x09short").is_empty());
        assert_eq!(Txt::default().get("x"), None);
    }

    #[test]
    fn invalid_utf8_becomes_replacement_char() {
        let t = Txt::parse(b"\x06n\xFFm=\xC3x");
        assert_eq!(t.iter().collect::<Vec<_>>(), [("n\u{FFFD}m", "\u{FFFD}x")]);
    }

    #[test]
    fn features() {
        assert_eq!(
            parse_features("0x4A7FDFD5,0xBC157FDE"),
            Some(0xBC15_7FDE_4A7F_DFD5)
        );
        assert_eq!(parse_features("0x5A7FFFF7"), Some(0x5A7F_FFF7));
        assert_eq!(parse_features("zz"), None);
        assert_eq!(parse_features("0x1,zz"), None);
        assert_eq!(parse_features("0X1, 2 "), Some(0x2_0000_0001));
        for bad in [
            "",
            "0x",
            "+80",
            "-80",
            "0x+80",
            "0x0x80",
            "0x1,+80",
            "0x1,0x0X2",
            "0x1,",
            ",0x2",
            "0x1,0x2,0x3",
            "0x1,0x2,",
            "0x1,0x2,zz",
        ] {
            assert_eq!(parse_features(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn flags() {
        assert_eq!(parse_flags("0x18644"), Some(0x1_8644));
        assert_eq!(parse_flags("0X184C4"), Some(0x1_84C4));
        assert_eq!(parse_flags("184c4"), Some(0x1_84C4));
        assert_eq!(parse_flags("0xFFFFFFFFFFFFFFFF"), Some(u64::MAX));
        assert_eq!(parse_flags("0x00000000000000080"), Some(0x80));
        assert_eq!(parse_flags("0x10000000000000000"), None);
        for bad in [
            "", "0x", "+80", "-80", "0x+80", "0x8z", "0x80 ", "0x0x80", "0x1,0x80",
        ] {
            assert_eq!(parse_flags(bad), None, "{bad:?}");
        }
    }
}
