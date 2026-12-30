//! Requests on the control connection and their bodies.
//!
//! Remote control setup order:
//!
//! 1. [`Session::pair_verify`] (two steps), then encrypt with
//!    [`keys::control`](crate::keys::control).
//! 2. [`Session::setup_events`], connect to the event port.
//! 3. [`Session::record`].
//! 4. [`Session::setup_data_stream`], connect to the data port.
//! 5. [`Session::feedback`] every 2 seconds.

use core::fmt;
use core::net::IpAddr;
use std::borrow::Cow;

use md5::{Digest, Md5};
use ratv_codec::bplist::{self, Value};
use ratv_hap::Zeroizing;

use crate::http::{Message, itoa};
use crate::{Channel, Error};

/// `User-Agent` sent with every request.
pub const USER_AGENT: &str = "AirPlay/550.10";

/// Client type UUID of Media Remote, used in the data stream SETUP.
pub const MEDIA_REMOTE_CLIENT_TYPE: &str = "1910A70F-DBC0-4242-AF95-115DB30604E1";

const RTSP: &str = "RTSP/1.0";
const HTTP: &str = "HTTP/1.1";
const PLIST: &str = "application/x-apple-binary-plist";
const OCTET_STREAM: &str = "application/octet-stream";

/// Client identity sent in [`Session::setup_events`].
#[derive(Debug, Clone, Copy)]
pub struct ClientInfo<'a> {
    /// Name shown on the device.
    pub name: &'a str,
    /// Model, for example `iPhone14,3`.
    pub model: &'a str,
    /// OS name, for example `iPhone OS`.
    pub os_name: &'a str,
    /// OS version, for example `17.0`.
    pub os_version: &'a str,
    /// OS build, for example `21A329`.
    pub os_build_version: &'a str,
    /// AirPlay source version, for example `550.10`.
    pub source_version: &'a str,
    /// Device id, `AA:BB:CC:DD:EE:FF`.
    pub device_id: &'a str,
    /// MAC address, same format as `device_id`.
    pub mac_address: &'a str,
    /// Random UUID for this session, upper case.
    pub session_uuid: &'a str,
}

/// Data stream parameters for [`Session::setup_data_stream`].
#[derive(Debug, Clone, Copy)]
pub struct DataStreamSetup<'a> {
    /// Random UUID, upper case.
    pub channel_id: &'a str,
    /// Random UUID, upper case.
    pub client_uuid: &'a str,
    /// Random seed. Also used in [`keys::data_stream`](crate::keys::data_stream).
    /// A seed above `i64::MAX` is sent as a negative 8-byte plist integer.
    /// The key salt always uses the unsigned decimal form.
    pub seed: u64,
}

/// User name in the `Authorization` header.
const USER: &str = "AirPlay";

/// Longest realm and longest nonce of a [`Challenge`], in bytes.
const MAX_CHALLENGE_VALUE_LEN: usize = 256;

/// Length of an MD5 hash as hex text.
const HEX_LEN: usize = 32;

/// Digest challenge of a 401 response.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Challenge<'a> {
    realm: &'a str,
    nonce: &'a str,
}

impl<'a> Challenge<'a> {
    /// Reads the password challenge of `resp`: status 401 and a
    /// `WWW-Authenticate` header with the scheme `Digest`, a quoted `realm`
    /// and a quoted `nonce`, no `qop`, no `opaque`, and `algorithm` missing
    /// or `MD5`. Only the first `WWW-Authenticate` header is read. Other
    /// parameters are ignored. A value that is not quoted must have no
    /// blank, no `"` and no `=` inside. The realm and the nonce must be
    /// printable ASCII without `"` and `\`, each at most 256 bytes.
    ///
    /// `None` for every other message: [`Session::set_password`] cannot
    /// answer it.
    #[must_use]
    pub fn parse(resp: &'a Message) -> Option<Self> {
        const BLANK: [char; 2] = [' ', '\t'];
        if resp.status() != Some(401) {
            return None;
        }
        let (scheme, mut params) = resp.header("WWW-Authenticate")?.split_once(BLANK)?;
        if !scheme.eq_ignore_ascii_case("Digest") {
            return None;
        }
        let (mut realm, mut nonce) = (None, None);
        loop {
            params = params.trim_start_matches([' ', '\t', ',']);
            if params.is_empty() {
                break;
            }
            let (name, after) = params.split_once('=')?;
            let name = name.trim_end_matches(BLANK);
            // A name with these would hide the parameter after it.
            if name.is_empty() || name.contains([' ', '\t', ',', '"']) {
                return None;
            }
            let after = after.trim_start_matches(BLANK);
            let (value, quoted) = if let Some(text) = after.strip_prefix('"') {
                let end = quoted_end(text)?;
                params = text[end + 1..].trim_start_matches(BLANK);
                if !params.is_empty() && !params.starts_with(',') {
                    return None;
                }
                (&text[..end], true)
            } else {
                let end = after.find(',').unwrap_or(after.len());
                params = &after[end..];
                let value = after[..end].trim_end_matches(BLANK);
                // A value with these would hide the parameter after it.
                if value.contains([' ', '\t', '"', '=']) {
                    return None;
                }
                (value, false)
            };
            let slot = if name.eq_ignore_ascii_case("realm") {
                &mut realm
            } else if name.eq_ignore_ascii_case("nonce") {
                &mut nonce
            } else if name.eq_ignore_ascii_case("qop") || name.eq_ignore_ascii_case("opaque") {
                return None;
            } else if name.eq_ignore_ascii_case("algorithm") {
                if !value.eq_ignore_ascii_case("MD5") {
                    return None;
                }
                continue;
            } else {
                continue;
            };
            let usable = value.len() <= MAX_CHALLENGE_VALUE_LEN
                && value
                    .bytes()
                    .all(|b| matches!(b, b' '..=b'~') && b != b'\\');
            if slot.is_some() || !quoted || !usable {
                return None;
            }
            *slot = Some(value);
        }
        Some(Self {
            realm: realm?,
            nonce: nonce?,
        })
    }
}

/// Index of the `"` that ends a quoted value. `text` starts after the
/// opening `"`. A `\` hides the byte after it.
fn quoted_end(text: &str) -> Option<usize> {
    let mut bytes = text.bytes().enumerate();
    while let Some((i, b)) = bytes.next() {
        match b {
            b'"' => return Some(i),
            b'\\' => {
                bytes.next()?;
            }
            _ => {}
        }
    }
    None
}

/// Finishes `hasher` and writes the hash as lower-case hex text to `out`.
fn finish_hex(hasher: Md5, out: &mut [u8; HEX_LEN]) {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    // Cleared on drop: it can hold the hash of the password.
    let mut raw = Zeroizing::new([0u8; HEX_LEN / 2]);
    hasher.finalize_into((&mut *raw).into());
    for (pair, byte) in out.as_chunks_mut::<2>().0.iter_mut().zip(raw.iter()) {
        pair[0] = DIGITS[usize::from(byte >> 4)];
        pair[1] = DIGITS[usize::from(byte & 0x0f)];
    }
}

/// `MD5(user:realm:password)` as hex text.
fn password_hash(user: &str, realm: &str, password: &str) -> Zeroizing<[u8; HEX_LEN]> {
    let mut hasher = Md5::new();
    for part in [user, ":", realm, ":", password] {
        hasher.update(part);
    }
    let mut out = Zeroizing::new([0; HEX_LEN]);
    finish_hex(hasher, &mut out);
    out
}

/// `MD5(hash:nonce:MD5(method:uri))` as hex text, with `hash` from
/// [`password_hash`].
fn digest_response(hash: &[u8; HEX_LEN], nonce: &str, method: &str, uri: &str) -> [u8; HEX_LEN] {
    let mut hasher = Md5::new();
    for part in [method, ":", uri] {
        hasher.update(part);
    }
    let mut request = [0; HEX_LEN];
    finish_hex(hasher, &mut request);
    let mut hasher = Md5::new();
    for part in [&hash[..], b":", nonce.as_bytes(), b":", &request] {
        hasher.update(part);
    }
    let mut out = [0; HEX_LEN];
    finish_hex(hasher, &mut out);
    out
}

/// Digest values of a session with a password.
struct Auth {
    realm: String,
    nonce: String,
    /// From [`password_hash`]. It can be used in place of the password for
    /// this device, so it is cleared on drop.
    hash: Zeroizing<[u8; HEX_LEN]>,
    /// Value of the `Authorization` header of the last request. The space
    /// is used again for each request.
    header: String,
}

impl Auth {
    /// Writes the header value for a request with `method` and `uri`.
    fn sign(&mut self, method: &str, uri: &str) {
        let response = digest_response(&self.hash, &self.nonce, method, uri);
        let parts = [
            "Digest username=\"",
            USER,
            "\", realm=\"",
            &self.realm,
            "\", nonce=\"",
            &self.nonce,
            "\", uri=\"",
            uri,
            "\", response=\"",
            str::from_utf8(&response).expect("hex digits"),
            "\"",
        ];
        self.header.clear();
        self.header.reserve(parts.iter().map(|p| p.len()).sum());
        for part in parts {
            self.header.push_str(part);
        }
    }
}

/// RTSP session state: sequence numbers and client identifiers.
pub struct Session {
    cseq: u32,
    url: String,
    dacp_id: String,
    active_remote: String,
    /// Set by [`Session::set_password`].
    auth: Option<Box<Auth>>,
}

/// Shows whether a password is set, not its hash or the header value.
impl fmt::Debug for Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Session")
            .field("cseq", &self.cseq)
            .field("url", &self.url)
            .field("dacp_id", &self.dacp_id)
            .field("active_remote", &self.active_remote)
            .field("password", &self.auth.is_some())
            .finish()
    }
}

impl Session {
    /// Creates a session. `local_ip` is our IP address as the device sees it,
    /// `session_id`, `dacp_id` and `active_remote` should be random.
    /// An IPv6 address is put in brackets.
    #[must_use]
    pub fn new(local_ip: IpAddr, session_id: u32, dacp_id: u64, active_remote: u32) -> Self {
        let url = match local_ip {
            IpAddr::V4(a) => format!("rtsp://{a}/{session_id}"),
            IpAddr::V6(a) => format!("rtsp://[{a}]/{session_id}"),
        };
        Self {
            cseq: 0,
            url,
            dacp_id: format!("{dacp_id:016X}"),
            active_remote: active_remote.to_string(),
            auth: None,
        }
    }

    /// Answers `challenge` with `password`: every later SETUP, RECORD,
    /// TEARDOWN and feedback request carries an `Authorization` header for
    /// its own method and URI. The session keeps a hash of the password,
    /// not the password.
    pub fn set_password(&mut self, challenge: &Challenge<'_>, password: &str) {
        self.auth = Some(Box::new(Auth {
            realm: challenge.realm.to_owned(),
            nonce: challenge.nonce.to_owned(),
            hash: password_hash(USER, challenge.realm, password),
            header: String::new(),
        }));
    }

    /// Session URL used in RTSP requests.
    #[must_use]
    pub fn url(&self) -> &str {
        &self.url
    }

    /// `POST /pair-verify` with a TLV8 body.
    pub fn pair_verify(&mut self, ch: &mut Channel, tlv: &[u8]) -> u32 {
        self.pair_request(ch, "/pair-verify", tlv, None)
    }

    /// `POST /pair-setup` with a TLV8 body. `client_name` is shown with the PIN.
    pub fn pair_setup(&mut self, ch: &mut Channel, tlv: &[u8], client_name: Option<&str>) -> u32 {
        self.pair_request(ch, "/pair-setup", tlv, client_name)
    }

    /// `POST /pair-pin-start`: asks the device to show a PIN.
    /// tvOS 27 shows the PIN only if `client_name` is set.
    pub fn pair_pin_start(&mut self, ch: &mut Channel, client_name: Option<&str>) -> u32 {
        self.pair_request(ch, "/pair-pin-start", b"", client_name)
    }

    fn pair_request(
        &mut self,
        ch: &mut Channel,
        path: &str,
        body: &[u8],
        client_name: Option<&str>,
    ) -> u32 {
        let cseq = self.next();
        let headers = [
            ("User-Agent", USER_AGENT),
            ("Connection", "keep-alive"),
            ("X-Apple-HKP", "3"),
            ("Content-Type", OCTET_STREAM),
            ("X-Apple-Client-Name", client_name.unwrap_or_default()),
        ];
        let n = if client_name.is_some() { 5 } else { 4 };
        ch.send_request("POST", path, HTTP, &headers[..n], body);
        cseq
    }

    /// SETUP for the event connection. See [`event_port`].
    pub fn setup_events(&mut self, ch: &mut Channel, info: &ClientInfo<'_>) -> u32 {
        let body = Value::Dict(vec![
            ("isRemoteControlOnly".into(), true.into()),
            ("osName".into(), info.os_name.into()),
            ("sourceVersion".into(), info.source_version.into()),
            ("timingProtocol".into(), "None".into()),
            ("model".into(), info.model.into()),
            ("deviceID".into(), info.device_id.into()),
            ("osVersion".into(), info.os_version.into()),
            ("osBuildVersion".into(), info.os_build_version.into()),
            ("macAddress".into(), info.mac_address.into()),
            ("sessionUUID".into(), info.session_uuid.into()),
            ("name".into(), info.name.into()),
        ])
        .encode();
        self.rtsp(ch, "SETUP", Some(PLIST), &body)
    }

    /// SETUP for the MRP data stream. See [`data_stream_port`].
    pub fn setup_data_stream(&mut self, ch: &mut Channel, setup: &DataStreamSetup<'_>) -> u32 {
        let stream = Value::Dict(vec![
            ("controlType".into(), Value::Int(2)),
            ("channelID".into(), setup.channel_id.into()),
            ("seed".into(), Value::Int(setup.seed.cast_signed())),
            ("clientUUID".into(), setup.client_uuid.into()),
            ("type".into(), Value::Int(130)),
            ("wantsDedicatedSocket".into(), true.into()),
            ("clientTypeUUID".into(), MEDIA_REMOTE_CLIENT_TYPE.into()),
        ]);
        let body =
            Value::Dict(vec![(Cow::Borrowed("streams"), Value::Array(vec![stream]))]).encode();
        self.rtsp(ch, "SETUP", Some(PLIST), &body)
    }

    /// RECORD, sent after the event connection is open.
    pub fn record(&mut self, ch: &mut Channel) -> u32 {
        self.rtsp(ch, "RECORD", None, b"")
    }

    /// TEARDOWN, ends the session.
    pub fn teardown(&mut self, ch: &mut Channel) -> u32 {
        self.rtsp(ch, "TEARDOWN", None, b"")
    }

    /// `POST /feedback` keep-alive.
    pub fn feedback(&mut self, ch: &mut Channel) -> u32 {
        const URI: &str = "/feedback";
        let cseq = self.next();
        let c = itoa(cseq.into());
        let mut headers = [("CSeq", c.as_str()), ("User-Agent", USER_AGENT), ("", "")];
        let mut n = 2;
        if let Some(auth) = &mut self.auth {
            auth.sign("POST", URI);
            headers[n] = ("Authorization", &auth.header);
            n += 1;
        }
        ch.send_request("POST", URI, RTSP, &headers[..n], b"");
        cseq
    }

    fn rtsp(
        &mut self,
        ch: &mut Channel,
        method: &str,
        content_type: Option<&str>,
        body: &[u8],
    ) -> u32 {
        let cseq = self.next();
        let c = itoa(cseq.into());
        if let Some(auth) = &mut self.auth {
            auth.sign(method, &self.url);
        }
        let mut headers = [
            ("CSeq", c.as_str()),
            ("User-Agent", USER_AGENT),
            ("DACP-ID", self.dacp_id.as_str()),
            ("Active-Remote", self.active_remote.as_str()),
            ("Client-Instance", self.dacp_id.as_str()),
            ("", ""),
            ("", ""),
        ];
        let mut n = 5;
        if let Some(t) = content_type {
            headers[n] = ("Content-Type", t);
            n += 1;
        }
        if let Some(auth) = &self.auth {
            headers[n] = ("Authorization", &auth.header);
            n += 1;
        }
        ch.send_request(method, &self.url, RTSP, &headers[..n], body);
        cseq
    }

    const fn next(&mut self) -> u32 {
        let c = self.cseq;
        self.cseq = self.cseq.wrapping_add(1);
        c
    }
}

/// Returns an error unless the response status is 200.
pub fn check(resp: &Message) -> Result<(), Error> {
    match resp.status() {
        Some(200) => Ok(()),
        Some(s) => Err(Error::Status(s)),
        None => Err(Error::InvalidMessage("not a response")),
    }
}

/// Event port from the [`Session::setup_events`] response.
pub fn event_port(resp: &Message) -> Result<u16, Error> {
    check(resp)?;
    let body = resp.body();
    let plist = bplist::decode(&body)?;
    plist
        .get("eventPort")
        .and_then(Value::as_u64)
        .and_then(|p| u16::try_from(p).ok())
        .ok_or(Error::MissingField("eventPort"))
}

/// Data port and stream id from the [`Session::setup_data_stream`] response.
pub fn data_stream_port(resp: &Message) -> Result<(u16, Option<u64>), Error> {
    check(resp)?;
    let body = resp.body();
    let plist = bplist::decode(&body)?;
    let stream = plist
        .get("streams")
        .and_then(Value::as_array)
        .and_then(<[_]>::first)
        .ok_or(Error::MissingField("streams"))?;
    let port = stream
        .get("dataPort")
        .and_then(Value::as_u64)
        .and_then(|p| u16::try_from(p).ok())
        .ok_or(Error::MissingField("dataPort"))?;
    Ok((port, stream.get("streamID").and_then(Value::as_u64)))
}

#[cfg(test)]
mod tests {
    use core::net::Ipv4Addr;

    use bytes::BytesMut;

    use super::*;

    fn sent(ch: &mut Channel) -> Message {
        let mut b = ch.take_transmit();
        Message::parse(&mut b).unwrap().unwrap()
    }

    fn info() -> ClientInfo<'static> {
        ClientInfo {
            name: "ratv",
            model: "iPhone14,3",
            os_name: "iPhone OS",
            os_version: "17.0",
            os_build_version: "21A329",
            source_version: "550.10",
            device_id: "AA:BB:CC:DD:EE:FF",
            mac_address: "AA:BB:CC:DD:EE:FF",
            session_uuid: "11111111-2222-3333-4444-555555555555",
        }
    }

    #[test]
    fn session_url() {
        let url = |ip: &str| Session::new(ip.parse().unwrap(), 7, 1, 1).url;
        assert_eq!(url("10.0.0.5"), "rtsp://10.0.0.5/7");
        assert_eq!(url("fe80::1"), "rtsp://[fe80::1]/7");
        assert_eq!(url("::ffff:10.0.0.5"), "rtsp://[::ffff:10.0.0.5]/7");
    }

    #[test]
    fn rtsp_requests() {
        let mut ch = Channel::new();
        let mut s = Session::new(Ipv4Addr::new(10, 0, 0, 5).into(), 1234, 0xAB, 99);
        assert_eq!(s.url(), "rtsp://10.0.0.5/1234");

        assert_eq!(s.setup_events(&mut ch, &info()), 0);
        let m = sent(&mut ch);
        assert_eq!(m.method(), Some("SETUP"));
        assert_eq!(m.uri(), Some("rtsp://10.0.0.5/1234"));
        assert_eq!(m.cseq(), Some(0));
        assert_eq!(m.header("DACP-ID"), Some("00000000000000AB"));
        assert_eq!(m.header("Client-Instance"), Some("00000000000000AB"));
        assert_eq!(m.header("Active-Remote"), Some("99"));
        assert_eq!(m.header("Content-Type"), Some(PLIST));
        let body = bplist::decode(&m.body()).unwrap().into_owned();
        assert_eq!(
            body.get("isRemoteControlOnly").and_then(Value::as_bool),
            Some(true)
        );
        assert_eq!(
            body.get("timingProtocol").and_then(Value::as_str),
            Some("None")
        );
        assert_eq!(body.get("name").and_then(Value::as_str), Some("ratv"));

        s.record(&mut ch);
        let m = sent(&mut ch);
        assert_eq!(m.method(), Some("RECORD"));
        assert_eq!(m.cseq(), Some(1));
        assert_eq!(m.header("Content-Type"), None);

        s.setup_data_stream(
            &mut ch,
            &DataStreamSetup {
                channel_id: "C",
                client_uuid: "U",
                seed: u64::MAX,
            },
        );
        let m = sent(&mut ch);
        let body = bplist::decode(&m.body()).unwrap().into_owned();
        let stream = &body.get("streams").and_then(Value::as_array).unwrap()[0];
        assert_eq!(stream.get("type").and_then(Value::as_i64), Some(130));
        assert_eq!(stream.get("seed").and_then(Value::as_i64), Some(-1));
        assert_eq!(
            stream.get("clientTypeUUID").and_then(Value::as_str),
            Some(MEDIA_REMOTE_CLIENT_TYPE)
        );

        s.feedback(&mut ch);
        let m = sent(&mut ch);
        assert_eq!(m.uri(), Some("/feedback"));
        assert_eq!(m.cseq(), Some(3));

        s.teardown(&mut ch);
        assert_eq!(sent(&mut ch).method(), Some("TEARDOWN"));
    }

    #[test]
    fn pairing_requests() {
        let mut ch = Channel::new();
        let mut s = Session::new(Ipv4Addr::LOCALHOST.into(), 1, 1, 1);
        s.pair_pin_start(&mut ch, Some("Living Room Remote"));
        let m = sent(&mut ch);
        assert_eq!(m.uri(), Some("/pair-pin-start"));
        assert_eq!(m.protocol(), "HTTP/1.1");
        assert_eq!(m.header("X-Apple-Client-Name"), Some("Living Room Remote"));
        s.pair_setup(&mut ch, b"\x06\x01\x01", None);
        let m = sent(&mut ch);
        assert_eq!(m.uri(), Some("/pair-setup"));
        assert_eq!(m.header("X-Apple-Client-Name"), None);
        s.pair_verify(&mut ch, b"\x06\x01\x01");
        let m = sent(&mut ch);
        assert_eq!(m.header("X-Apple-HKP"), Some("3"));
        assert_eq!(&m.body()[..], b"\x06\x01\x01");
    }

    /// A 401 response with `headers`.
    fn unauthorized(headers: &[(&str, &str)]) -> Message {
        let mut b = BytesMut::new();
        crate::http::write_response(RTSP, 401, "Unauthorized", headers, b"", &mut b);
        Message::parse(&mut b).unwrap().unwrap()
    }

    /// Realm and nonce of a 401 response with the challenge `value`.
    fn parse(value: &str) -> Option<(String, String)> {
        let m = unauthorized(&[("WWW-Authenticate", value)]);
        Challenge::parse(&m).map(|c| (c.realm.to_owned(), c.nonce.to_owned()))
    }

    /// A session that answered the challenge `realm="airplay"`,
    /// `nonce="abc123"` with `password`.
    fn session_with_password(password: &str) -> Session {
        let mut s = Session::new(Ipv4Addr::new(10, 0, 0, 5).into(), 1234, 0xAB, 99);
        let m = unauthorized(&[(
            "WWW-Authenticate",
            r#"Digest realm="airplay", nonce="abc123""#,
        )]);
        s.set_password(&Challenge::parse(&m).unwrap(), password);
        s
    }

    #[test]
    fn challenge_of_the_device() {
        let nonce = "QUJDREVGR0hJSktMTU5PUFFSU1RVVldYWVo=";
        assert_eq!(nonce.len(), 36);
        let found = parse(&format!(r#"Digest realm="airplay", nonce="{nonce}""#));
        assert_eq!(found, Some(("airplay".into(), nonce.into())));
        let pair = Some(("r".to_owned(), "n".to_owned()));
        for value in [
            r#"digest realm="r", nonce="n""#,
            r#"DIGEST realm="r", nonce="n""#,
            r#"Digest nonce="n",realm="r""#,
            "Digest \t realm = \"r\" ,\tNONCE=\"n\" ,",
            r#"Digest realm="r", nonce="n", algorithm=MD5"#,
            r#"Digest realm="r", nonce="n", algorithm="md5""#,
            r#"Digest realm="r", nonce="n", stale=false"#,
            "Digest realm=\"r\", nonce=\"n\", stale=false \t, x=",
            r#"Digest domain="a, b=\"c\"", realm="r", nonce="n""#,
        ] {
            assert_eq!(parse(value), pair, "{value}");
        }
        // Empty values are taken as they are.
        let empty = Some((String::new(), String::new()));
        assert_eq!(parse(r#"Digest realm="", nonce="""#), empty);
    }

    #[test]
    fn challenge_that_is_not_answered() {
        for value in [
            r#"Basic realm="airplay""#,
            r#"Basic realm="r", nonce="n""#,
            "Digest",
            "Digest ",
            r#"Digest realm="r""#,
            r#"Digest nonce="n""#,
            r#"Digest realm=r, nonce="n""#,
            r#"Digest realm="r", nonce=n"#,
            r#"Digest realm="r", nonce="n", qop="auth""#,
            r#"Digest realm="r", nonce="n", qop=auth"#,
            r#"Digest realm="r", nonce="n", QOP="""#,
            r#"Digest realm="r", nonce="n", opaque="o""#,
            r#"Digest realm="r", nonce="n", Opaque=o"#,
            r#"Digest realm="r", nonce="n", algorithm=SHA-256"#,
            r#"Digest realm="r", nonce="n", algorithm="MD5-sess""#,
            r#"Digest realm="r", nonce="n", algorithm="#,
            r#"Digest realm="r", realm="r", nonce="n""#,
            r#"Digest realm="r", nonce="n", nonce="n""#,
            r#"Digest realm="r", nonce="n"#,
            r#"Digest realm="r" x, nonce="n""#,
            r#"Digest realm="r", nonce="n", stale"#,
            r#"Digest realm="r", nonce="n", x, qop="auth""#,
            r#"Digest realm="r", nonce="n", x, opaque="o""#,
            r#"Digest realm="r", nonce="n", x algorithm=SHA-256"#,
            r#"Digest realm="r", nonce="n", x, y=1"#,
            r#"Digest realm="r", nonce="n", ="v""#,
            r#"Digest realm="r", nonce="n", "x"=1"#,
            r#"Digest realm="r", nonce="n", stale=false qop="auth""#,
            r#"Digest realm="r", nonce="n", stale=false opaque=o"#,
            "Digest realm=\"r\", nonce=\"n\", stale=false\talgorithm=SHA-256",
            r#"Digest realm="r", nonce="n", stale=a"b"#,
            r#"Digest realm="r", nonce="n", stale=a=b"#,
            r#"Digest stale=false realm="r", nonce="n""#,
            r#"Digest realm="a\"b", nonce="n""#,
            r#"Digest realm="r", nonce="a\\b""#,
            r#"Digest realm="r", nonce="n", x="a\"#,
            "Digest realm=\"a\u{7f}b\", nonce=\"n\"",
            "Digest realm=\"a\tb\", nonce=\"n\"",
            "Digest realm=\"r\", nonce=\"\u{e9}\"",
        ] {
            assert_eq!(parse(value), None, "{value}");
        }

        // The limit of the realm and the nonce.
        let (max, long) = ("a".repeat(256), "a".repeat(257));
        let realm = |r: &str| parse(&format!(r#"Digest realm="{r}", nonce="n""#));
        let nonce = |n: &str| parse(&format!(r#"Digest realm="r", nonce="{n}""#));
        assert_eq!(realm(&max), Some((max.clone(), "n".into())));
        assert_eq!(nonce(&max), Some(("r".into(), max.clone())));
        assert_eq!(realm(&long), None);
        assert_eq!(nonce(&long), None);

        // Only a 401 response with the header is a challenge.
        let digest = ("WWW-Authenticate", r#"Digest realm="r", nonce="n""#);
        let basic = ("WWW-Authenticate", r#"Basic realm="r""#);
        assert!(Challenge::parse(&unauthorized(&[])).is_none());
        let mut b = BytesMut::new();
        crate::http::write_response(RTSP, 200, "OK", &[digest], b"", &mut b);
        assert!(Challenge::parse(&Message::parse(&mut b).unwrap().unwrap()).is_none());
        crate::http::write_request("GET", "/", RTSP, &[digest], b"", &mut b);
        assert!(Challenge::parse(&Message::parse(&mut b).unwrap().unwrap()).is_none());

        // Only the first header is read.
        assert!(Challenge::parse(&unauthorized(&[basic, digest])).is_none());
        assert!(Challenge::parse(&unauthorized(&[digest, basic])).is_some());
    }

    /// The example of RFC 2069. The value printed in the RFC is wrong.
    #[test]
    fn digest_of_rfc_2069() {
        let hash = password_hash("Mufasa", "testrealm@host.com", "CircleOfLife");
        let nonce = "dcd98b7102dd2f0e8b11d0f600bfb0c093";
        let response = digest_response(&hash, nonce, "GET", "/dir/index.html");
        assert_eq!(&response, b"1949323746fe6a43ef61f9606e7febea");
    }

    #[test]
    fn authorization_header() {
        let mut ch = Channel::new();
        let mut s = session_with_password("secret");
        s.feedback(&mut ch);
        let known = sent(&mut ch);
        assert_eq!(
            known.header("Authorization"),
            Some(
                r#"Digest username="AirPlay", realm="airplay", nonce="abc123", uri="/feedback", response="1f7606b1c14627a67991ec0ceb336c71""#
            )
        );
        assert_eq!(known.cseq(), Some(0));

        // An empty password is hashed as it is.
        let mut s = session_with_password("");
        s.feedback(&mut ch);
        let empty = sent(&mut ch);
        let value = empty.header("Authorization").unwrap();
        assert!(
            value.starts_with("Digest username=\"AirPlay\", "),
            "{value}"
        );
        assert_ne!(empty.header("Authorization"), known.header("Authorization"));
    }

    #[test]
    fn requests_with_and_without_a_password() {
        let data = DataStreamSetup {
            channel_id: "C",
            client_uuid: "U",
            seed: 1,
        };
        let mut ch = Channel::new();
        let mut requests = |s: &mut Session| {
            s.setup_events(&mut ch, &info());
            s.record(&mut ch);
            s.setup_data_stream(&mut ch, &data);
            s.feedback(&mut ch);
            s.teardown(&mut ch);
            let mut b = ch.take_transmit();
            std::iter::from_fn(|| Message::parse(&mut b).unwrap()).collect::<Vec<_>>()
        };

        let mut plain = Session::new(Ipv4Addr::new(10, 0, 0, 5).into(), 1234, 0xAB, 99);
        let without = requests(&mut plain);
        assert_eq!(without.len(), 5);
        for m in &without {
            assert_eq!(m.header("Authorization"), None, "{:?}", m.method());
        }

        let mut s = session_with_password("secret");
        let with = requests(&mut s);
        let hash = password_hash("AirPlay", "airplay", "secret");
        let mut values = Vec::new();
        for (m, plain) in with.iter().zip(&without) {
            let (method, uri) = (m.method().unwrap(), m.uri().unwrap());
            let response = digest_response(&hash, "abc123", method, uri);
            let response = str::from_utf8(&response).unwrap();
            let expected = format!(
                r#"Digest username="AirPlay", realm="airplay", nonce="abc123", uri="{uri}", response="{response}""#
            );
            assert_eq!(m.header("Authorization"), Some(&expected[..]), "{method}");
            // The other headers and the body stay the same.
            assert_eq!((m.method(), m.uri()), (plain.method(), plain.uri()));
            assert_eq!(m.header("Content-Type"), plain.header("Content-Type"));
            assert_eq!(m.headers().count(), plain.headers().count() + 1);
            assert_eq!(m.body(), plain.body());
            values.push(expected);
        }
        let methods: Vec<_> = with.iter().map(|m| m.method().unwrap()).collect();
        assert_eq!(methods, ["SETUP", "RECORD", "SETUP", "POST", "TEARDOWN"]);
        assert_eq!(with[3].uri(), Some("/feedback"));
        // The response is made for the method and the URI of each request.
        assert_eq!(values[0], values[2]);
        assert_ne!(values[0], values[1]);
        assert_ne!(values[0], values[3]);
        assert_ne!(values[0], values[4]);
        assert_ne!(values[1], values[4]);

        // A new challenge replaces the values.
        let m = unauthorized(&[("WWW-Authenticate", r#"Digest realm="r2", nonce="n2""#)]);
        s.set_password(&Challenge::parse(&m).unwrap(), "secret");
        s.feedback(&mut ch);
        let value = sent(&mut ch).header("Authorization").unwrap().to_owned();
        assert!(value.contains(r#"realm="r2", nonce="n2""#), "{value}");

        // Pairing requests carry no answer.
        s.pair_verify(&mut ch, b"\x06\x01\x01");
        assert_eq!(sent(&mut ch).header("Authorization"), None);
    }

    #[test]
    fn debug_shows_no_password_values() {
        let mut ch = Channel::new();
        let mut s = session_with_password("secret");
        s.feedback(&mut ch);
        let text = format!("{s:?}");
        assert!(text.contains("password: true"), "{text}");
        let hash = password_hash("AirPlay", "airplay", "secret");
        for hidden in [
            "secret",
            str::from_utf8(&hash[..]).unwrap(),
            "1f7606b1c14627a67991ec0ceb336c71",
            "Digest",
            "abc123",
        ] {
            assert!(!text.contains(hidden), "{hidden}: {text}");
        }
        let plain = Session::new(Ipv4Addr::LOCALHOST.into(), 1, 1, 1);
        assert!(format!("{plain:?}").contains("password: false"));
    }

    fn response(status: u16, body: &Value<'_>) -> Message {
        let mut b = BytesMut::new();
        crate::http::write_response(RTSP, status, "OK", &[], &body.encode(), &mut b);
        Message::parse(&mut b).unwrap().unwrap()
    }

    #[test]
    fn parse_responses() {
        let r = response(
            200,
            &Value::Dict(vec![("eventPort".into(), Value::Int(50123))]),
        );
        assert_eq!(event_port(&r).unwrap(), 50123);
        let r = response(200, &Value::Dict(vec![]));
        assert!(matches!(
            event_port(&r),
            Err(Error::MissingField("eventPort"))
        ));

        let stream = Value::Dict(vec![
            ("dataPort".into(), Value::Int(4000)),
            ("streamID".into(), Value::Int(7)),
        ]);
        let r = response(
            200,
            &Value::Dict(vec![("streams".into(), Value::Array(vec![stream]))]),
        );
        assert_eq!(data_stream_port(&r).unwrap(), (4000, Some(7)));
        let r = response(
            200,
            &Value::Dict(vec![("streams".into(), Value::Array(vec![]))]),
        );
        assert!(matches!(
            data_stream_port(&r),
            Err(Error::MissingField("streams"))
        ));

        let r = response(470, &Value::Dict(vec![]));
        assert!(matches!(event_port(&r), Err(Error::Status(470))));
        let mut b = BytesMut::new();
        crate::http::write_request("GET", "/", RTSP, &[], b"", &mut b);
        let req = Message::parse(&mut b).unwrap().unwrap();
        assert!(matches!(check(&req), Err(Error::InvalidMessage(_))));
    }
}
