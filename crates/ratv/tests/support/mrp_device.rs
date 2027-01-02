// Fake AirPlay device with MRP. Included with `include!` by the tests that use it.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bytes::BytesMut;
use ed25519_dalek::SigningKey;
use prost::Message as _;
use ratv::mrp::{self, Button, Client, ClientOptions, Command, PairOptions, PlaybackState};
use ratv::{Credentials, Error};
use ratv_airplay::Channel;
use ratv_airplay::datastream::DataStream;
use ratv_airplay::http::Message;
use ratv_airplay::keys::{self, Side};
use ratv_codec::bplist::{self, Value};
use ratv_hap::SharedSecret;
use ratv_hap::accessory::{PairSetupServer, PairVerifyServer, PairedController};
use ratv_mrp::{Envelope, Payload, frames, proto};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

include!("close.rs");
include!("watched.rs");

const DEVICE_ID: &[u8] = b"58:55:CA:00:00:02";
const DEVICE_LTSK: [u8; 32] = [0x42; 32];
const CLIENT_SEED: [u8; 32] = [0x11; 32];
const CLIENT_ID: &[u8] = b"client-1";
/// Starts with 0, so a logged whole number cannot match it by chance.
const PIN: &str = "0428";

#[allow(clippy::struct_excessive_bools, reason = "test flags and results, not a state machine")]
#[derive(Default, Debug)]
struct Log {
    /// `deviceID` and `macAddress` of each event SETUP.
    device_ids: Vec<(String, String)>,
    /// The device info of the connect.
    device_info: Option<proto::DeviceInfoMessage>,
    /// The updates request of the connect.
    updates: Option<proto::ClientUpdatesConfigMessage>,
    /// Type and identifiers of each message on the data stream, in the
    /// order they came.
    headers: Vec<Sent>,
    /// Each command with its options and its player path. Same order as
    /// `commands`.
    command_messages: Vec<proto::SendCommandMessage>,
    /// Identifier and message of each queue request.
    queue_requests: Vec<(Option<String>, proto::PlaybackQueueRequestMessage)>,
    /// Each `SET_CONNECTION_STATE` message.
    connection_states: Vec<ConnectionState>,
    /// Each set volume message.
    volume_messages: Vec<proto::SetVolumeMessage>,
    /// Each mute message.
    mute_messages: Vec<proto::SetVolumeMutedMessage>,
    /// Name in the device info. `None` gives "Fake TV".
    name: Option<String>,
    /// The state at connect names no player.
    no_player: bool,
    /// How set volume and mute messages are answered.
    volume_answer: VolumeAnswer,
    /// Answers carry the identifier of the request in lower case.
    lower_case_ids: bool,
    /// The answers to the next two `GetVolumeMessage` requests are sent in
    /// the other order, after the second request.
    swap_answers: bool,
    /// The first answer, kept for `swap_answers`.
    held_answer: Option<Vec<u8>>,
    buttons: Vec<(u32, u32, bool)>,
    commands: Vec<i32>,
    /// Positions of seek commands.
    seeks: Vec<f64>,
    /// `language_option` of language commands.
    language_options: Vec<bytes::Bytes>,
    /// Voice registrations.
    voice_devices: usize,
    /// Sample time and size of each voice packet.
    voice: Vec<(f64, usize)>,
    volume: Option<f32>,
    /// Output device UID of each set volume and mute message.
    volume_uids: Vec<String>,
    /// Kind and output device UID of each volume query. The UID is empty
    /// for a query without one.
    volume_queries: Vec<(&'static str, String)>,
    event_acks: usize,
    feedback: usize,
    teardown: bool,
    /// The control connection ended with the end of the stream, not an error.
    control_eof: bool,
    /// Siri does not start recording.
    no_recording: bool,
    /// The device cannot change the volume.
    no_volume_control: bool,
    /// Where the current item is missing.
    no_item: NoItem,
    /// Nothing plays: the device sends no state at connect.
    idle: bool,
    /// The item is paused at 100 s.
    paused: bool,
    /// Does not answer `CLIENT_UPDATES_CONFIG`.
    no_updates_reply: bool,
    /// Queue requests for one item without artwork.
    item_requests: usize,
    /// Answers queue requests with an error.
    fail_queue: bool,
    /// Does not answer queue requests.
    no_queue_answer: bool,
    /// Sent on the data stream after the next read.
    push: Option<Vec<u8>>,
    /// Sent on the data stream as soon as it is set.
    push_now: Option<Vec<u8>>,
    /// From the next command on, the data stream is not read while this is set.
    stop_reading: bool,
    /// Closes the connection with a reset while it does not read.
    hang_up: bool,
    /// `SkipBackward` fails with a send error.
    fail_skip: bool,
    /// The command list is not in the first state. It comes just before the
    /// answer to `SkipForward`, `Stop` or `BeginRewind`, which fails with
    /// handler status 404.
    late_commands: bool,
    /// Commands get a reply that is no command result.
    odd_command_reply: bool,
    /// Commands that fail with handler status 404, without a command list.
    /// Checked before `late_commands`.
    not_supported: Vec<i32>,
    /// Answers with an error to chosen commands. Checked before the other
    /// command flags.
    command_faults: Vec<CommandFault>,
    /// When each command came. Same order as `commands`.
    command_times: Vec<Instant>,
    /// How the client closed the control, event and data connections.
    closes: ClientCloses,
    /// `WWW-Authenticate` value of the 401 answer to a SETUP without
    /// `Authorization`. `None`: the device asks for no password.
    challenge: Option<&'static str>,
    /// The password of the device. A request with an `Authorization` value
    /// other than the answer to [`CHALLENGE`] with this password gets 401.
    password: Option<&'static str>,
    /// Each request on the control connection after pair-verify.
    requests: Vec<Request>,
    /// Number of pair-verify requests on the control connection.
    verify_requests: usize,
}

/// Realm of [`CHALLENGE`].
const REALM: &str = "airplay";
/// Nonce of [`CHALLENGE`].
const NONCE: &str = "QUJDREVGR0hJSktMTU5PUFFSU1RVVldYWVo=";
/// The password challenge, in the form of a real device.
const CHALLENGE: &str = r#"Digest realm="airplay", nonce="QUJDREVGR0hJSktMTU5PUFFSU1RVVldYWVo=""#;

/// A request on the control connection after pair-verify.
#[derive(Clone, PartialEq, Eq, Debug)]
struct Request {
    method: String,
    uri: String,
    cseq: Option<u32>,
    authorization: Option<String>,
    body: bytes::Bytes,
    /// The device answered with status 401 or 453.
    refused: bool,
}

/// The `Authorization` value that answers [`CHALLENGE`] with `password`, for
/// a request with `method` and `uri`.
fn authorization(password: &str, method: &str, uri: &str) -> String {
    let user = password_hash(password);
    let request = md5_hex(&format!("{method}:{uri}"));
    let response = md5_hex(&format!("{user}:{NONCE}:{request}"));
    format!(
        r#"Digest username="AirPlay", realm="{REALM}", nonce="{NONCE}", uri="{uri}", response="{response}""#
    )
}

/// The hash of `password` that the client keeps for [`CHALLENGE`].
fn password_hash(password: &str) -> String {
    md5_hex(&format!("AirPlay:{REALM}:{password}"))
}

/// MD5 of `text` as lower-case hex text.
fn md5_hex(text: &str) -> String {
    use md5::{Digest, Md5};
    use std::fmt::Write;

    Md5::digest(text).iter().fold(String::new(), |mut hex, b| {
        write!(hex, "{b:02x}").unwrap();
        hex
    })
}

/// Logs `req` in `requests`. Returns the error status that it gets, if any.
/// 453: a request with `Authorization` while the password check is locked,
/// or the request that `fault` names. 401: a SETUP without `Authorization`
/// while the device has a challenge, an `Authorization` value that is not
/// the answer for the password of the device, or the request that `fault`
/// names.
fn refuses(req: &Message, log: &Arc<Watched<Log>>, fault: Fault) -> Option<u16> {
    let (method, uri) = (req.method().unwrap(), req.uri().unwrap());
    let value = req.header("Authorization");
    let mut l = log.lock().unwrap();
    let expected = l.password.map(|p| authorization(p, method, uri));
    let wrong = if value.is_some() {
        expected.as_deref() != value
    } else {
        method == "SETUP" && l.challenge.is_some()
    };
    // Only the events SETUP has this key.
    let data_setup = method == "SETUP"
        && bplist::decode(&req.body()).is_ok_and(|b| b.get("isRemoteControlOnly").is_none());
    let status = match fault {
        Fault::PasswordLocked if value.is_some() => Some(453),
        Fault::Record453 if method == "RECORD" => Some(453),
        _ if wrong => Some(401),
        Fault::Record401 if method == "RECORD" => Some(401),
        Fault::DataSetup401 if data_setup => Some(401),
        _ => None,
    };
    l.requests.push(Request {
        method: method.to_owned(),
        uri: uri.to_owned(),
        cseq: req.cseq(),
        authorization: value.map(str::to_owned),
        body: req.body(),
        refused: status.is_some(),
    });
    status
}

/// Reads the next request on the control connection, like [`try_read_msg`].
/// After pair-verify (`verified`), a request that [`refuses`] names is
/// answered with its error status here, and the request after it is read.
async fn next_request(
    s: &mut TcpStream,
    ch: &mut Channel,
    log: &Arc<Watched<Log>>,
    fault: Fault,
    verified: bool,
) -> std::io::Result<Option<Message>> {
    loop {
        let req = try_read_msg(s, ch).await?;
        let status = match &req {
            Some(req) if verified => refuses(req, log, fault),
            _ => None,
        };
        match (&req, status) {
            (Some(req), Some(status)) => reply_refused(s, ch, req, status, log).await,
            _ => return Ok(req),
        }
    }
}

/// Answers `req` with `status`: 401 with the challenge of the device, if it
/// has one, or 453. A write error is ignored, as in [`reply`].
async fn reply_refused(
    s: &mut TcpStream,
    ch: &mut Channel,
    req: &Message,
    status: u16,
    log: &Arc<Watched<Log>>,
) {
    let cseq = req.cseq().map_or_default(|c| c.to_string());
    let challenge = log.lock().unwrap().challenge;
    let mut headers = vec![("CSeq", &cseq[..]), ("Content-Length", "0")];
    let reason = if status == 401 {
        headers.extend(challenge.map(|c| ("WWW-Authenticate", c)));
        "Unauthorized"
    } else {
        "Not Enough Bandwidth"
    };
    ch.send_response(req.protocol(), status, reason, &headers, b"");
    let _ = s.write_all(&ch.take_transmit()).await;
}

fn credentials() -> Credentials {
    Credentials::new(
        SigningKey::from_bytes(&DEVICE_LTSK)
            .verifying_key()
            .to_bytes(),
        CLIENT_SEED.into(),
        DEVICE_ID.to_vec(),
        CLIENT_ID.to_vec(),
    )
}

async fn read_msg(s: &mut TcpStream, ch: &mut Channel) -> Option<Message> {
    try_read_msg(s, ch).await.ok().flatten()
}

/// Like [`read_msg`], but `Ok(None)` at the end of the stream and `Err` on a
/// read error.
async fn try_read_msg(s: &mut TcpStream, ch: &mut Channel) -> std::io::Result<Option<Message>> {
    loop {
        if let Some(m) = ch.poll_message().unwrap() {
            return Ok(Some(m));
        }
        if s.read_buf(ch.receive_buffer(4096)).await? == 0 {
            return Ok(None);
        }
    }
}

/// Sends a reply. A write error is ignored: the client closed, and the next
/// read sees it.
async fn reply(s: &mut TcpStream, ch: &mut Channel, req: &Message, body: &[u8]) {
    reply_status(s, ch, req, 200, body).await;
}

/// Sends a reply with `status`. A write error is ignored, as in [`reply`].
async fn reply_status(
    s: &mut TcpStream,
    ch: &mut Channel,
    req: &Message,
    status: u16,
    body: &[u8],
) {
    let cseq = req.cseq().map_or_default(|c| c.to_string());
    let reason = if status == 200 { "OK" } else { "Error" };
    ch.send_response(req.protocol(), status, reason, &[("CSeq", &cseq)], body);
    let _ = s.write_all(&ch.take_transmit()).await;
}

/// Encodes a framed `ProtocolMessage` with a payload and header fields.
fn mrp<P: Payload>(payload: &P, id: Option<&str>, error_code: i32) -> Vec<u8> {
    let mut pm = proto::ProtocolMessage {
        r#type: Some(P::TYPE),
        identifier: id.map(str::to_owned),
        error_code: (error_code != 0).then_some(error_code),
        ..Default::default()
    };
    let mut buf = BytesMut::new();
    ratv_mrp::encode(payload, ratv_mrp::Header::default(), &mut buf);
    // Adds the payload field to `pm`.
    pm.merge_length_delimited(&buf[..]).unwrap();
    pm.encode_length_delimited_to_vec()
}

/// Type and identifiers of a message that the fake device got.
#[derive(Clone, PartialEq, Eq, Debug)]
struct Sent {
    kind: i32,
    identifier: Option<String>,
    unique_identifier: Option<String>,
}

/// A `SET_CONNECTION_STATE` message that the fake device got.
#[derive(Clone, PartialEq, Eq, Debug)]
struct ConnectionState {
    identifier: Option<String>,
    unique_identifier: Option<String>,
    /// The encoded message, with all its fields.
    payload: Vec<u8>,
    /// The fake handled TEARDOWN before it read this message.
    after_teardown: bool,
}

/// How the fake device answers a set volume or mute message.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
enum VolumeAnswer {
    /// No answer.
    #[default]
    None,
    /// An answer without an error.
    Success,
    /// An answer with this error code.
    Error(i32),
}

impl VolumeAnswer {
    /// The answer to a request with the identifier `id`: an empty message
    /// of the type `P`.
    fn encode<P: Payload>(self, id: Option<&str>) -> Option<Vec<u8>> {
        let code = match self {
            Self::None => return None,
            Self::Success => 0,
            Self::Error(code) => code,
        };
        Some(mrp(&P::default(), id, code))
    }
}

/// The error in an answer of the fake device to a command.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum CommandError {
    /// The send error of the answer.
    Send(i32),
    /// The handler status of the answer.
    Handler(i32),
    /// The send error of the `commandResult` field. The send error and the
    /// handler status of the answer are 0.
    Nested(i32),
}

impl CommandError {
    /// The answer with this error.
    fn result(self) -> proto::SendCommandResultMessage {
        let mut result = proto::SendCommandResultMessage {
            send_error: Some(0),
            handler_return_status: Some(0),
            ..Default::default()
        };
        match self {
            Self::Send(error) => result.send_error = Some(error),
            Self::Handler(status) => result.handler_return_status = Some(status),
            Self::Nested(error) => {
                result.command_result = Some(proto::SendCommandResult {
                    send_error: Some(error),
                    ..Default::default()
                });
            }
        }
        result
    }
}

/// Answers of the fake device to `command` that carry `error`: the next
/// `skip` answers are left as they are, the `answers` after them carry the
/// error. The first fault of a command that has `answers` left is used.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct CommandFault {
    command: Command,
    error: CommandError,
    skip: usize,
    answers: usize,
}

impl CommandFault {
    /// The next `answers` answers to `command` carry `error`.
    const fn new(command: Command, error: CommandError, answers: usize) -> Self {
        Self {
            command,
            error,
            skip: 0,
            answers,
        }
    }
}

/// A field of a protobuf message with no `.proto` type.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Field<'a> {
    Int(u64),
    Bytes(&'a [u8]),
    Double(f64),
}

/// The fields of the encoded message `buf`, in order.
fn fields(mut buf: &[u8]) -> Vec<(u32, Field<'_>)> {
    use prost::encoding::{WireType, decode_key, decode_varint};

    let mut out = Vec::new();
    while !buf.is_empty() {
        let (field, wire) = decode_key(&mut buf).unwrap();
        let value = match wire {
            WireType::Varint => Field::Int(decode_varint(&mut buf).unwrap()),
            WireType::LengthDelimited => {
                let len = usize::try_from(decode_varint(&mut buf).unwrap()).unwrap();
                let (data, rest) = buf.split_at(len);
                buf = rest;
                Field::Bytes(data)
            }
            WireType::SixtyFourBit => {
                let (data, rest) = buf.split_at(8);
                buf = rest;
                Field::Double(f64::from_le_bytes(data.try_into().unwrap()))
            }
            other => panic!("wire type {other:?}"),
        };
        out.push((field, value));
    }
    out
}

/// The values of the queue data of a `SetPlaybackQueue` command.
#[derive(Clone, PartialEq, Eq, Debug)]
struct MusicQueue {
    /// `PQip`: the device starts playback.
    play: bool,
    album: Option<u64>,
    songs: Vec<u64>,
}

/// Decodes the queue data of `msg`. Fails unless it has the form that the
/// Music app takes: the plist keys, and a track list with the section and
/// the fixed fields, and no other field.
fn music_queue(msg: &proto::SendCommandMessage) -> MusicQueue {
    let options = msg.options.as_ref().unwrap();
    let data = options.system_app_playback_queue_data.as_ref().unwrap();
    let plist = bplist::decode(data).unwrap();
    let keys: Vec<&str> = plist.as_dict().unwrap().iter().map(|(k, _)| &**k).collect();
    assert_eq!(keys, ["PQty", "PQci", "PQcd", "PQfn", "PQri", "PQip"]);
    let text = |key| plist.get(key).unwrap().as_str().unwrap();
    assert_eq!(plist.get("PQty").unwrap().as_i64(), Some(7));
    assert_eq!(text("PQci"), "com.apple.music.playbackqueue.tracklist");
    assert_eq!(text("PQfn"), "library");
    assert_eq!(plist.get("PQri").unwrap().as_i64(), Some(0));
    let play = plist.get("PQip").unwrap().as_bool().unwrap();

    // No field 1: it would hold an account, a device id and a token.
    let list = fields(plist.get("PQcd").unwrap().as_bytes().unwrap());
    let [(2, Field::Bytes(section)), fixed @ ..] = &list[..] else {
        panic!("{list:?}");
    };
    let expected = [
        (4, Field::Int(0)),
        (5, Field::Int(1)),
        (6, Field::Int(1)),
        (7, Field::Double(4.0)),
    ];
    assert_eq!(fixed, expected);

    let section = fields(section);
    let [(1, Field::Int(1)), entries @ .., (4, Field::Bytes(b"library"))] = &section[..] else {
        panic!("{section:?}");
    };
    let (mut album, mut songs) = (None, Vec::new());
    for (index, entry) in entries.iter().enumerate() {
        match *entry {
            (2, Field::Bytes(data)) if index == 0 => {
                let [(1, Field::Int(1)), (2, Field::Int(id))] = fields(data)[..] else {
                    panic!("{section:?}");
                };
                album = Some(id);
            }
            (3, Field::Bytes(data)) => {
                let [(1, Field::Int(1)), (2, Field::Bytes(ids)), (3, Field::Int(0))] =
                    fields(data)[..]
                else {
                    panic!("{section:?}");
                };
                let ids = fields(ids);
                let [_, (3, Field::Int(song)), ..] = ids[..] else {
                    panic!("{ids:?}");
                };
                let expected = [
                    (1, Field::Int(1)),
                    (3, Field::Int(song)),
                    (4, Field::Int(song)),
                    (5, Field::Int(0)),
                    (6, Field::Int(0)),
                ];
                assert_eq!(ids, expected);
                songs.push(song);
            }
            _ => panic!("{section:?}"),
        }
    }
    MusicQueue { play, album, songs }
}

/// Where the fake device leaves out the current item.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
enum NoItem {
    #[default]
    None,
    /// The player is paused in the background: the state is sent without an item.
    State,
    /// As `State`, and queue requests without artwork get no item either.
    Reply,
}

/// Step where the fake device fails.
#[derive(Clone, Copy, PartialEq)]
enum Fault {
    None,
    /// The data stream port is closed.
    DataPort,
    /// `DEVICE_INFO` gets no answer.
    DeviceInfo,
    /// The data stream closes when `DEVICE_INFO` arrives, without an answer.
    CloseAtDeviceInfo,
    /// RECORD and the data stream SETUP get no answer.
    Record,
    /// The data stream closes after the connect handshake.
    DropData,
    /// Feedback requests get no answer.
    NoFeedback,
    /// RECORD gets status 401.
    Record401,
    /// RECORD gets status 500.
    Record500,
    /// The data stream SETUP gets status 401.
    DataSetup401,
    /// RECORD gets status 453.
    Record453,
    /// The password check is locked: each request with `Authorization` gets
    /// status 453.
    PasswordLocked,
    /// Pair-verify M1 gets status 200 and no body.
    VerifyEmpty,
    /// Pair-verify M1 gets status 200 and a body that has no state item.
    VerifyNoState,
    /// Pair-verify M1 gets status 403 and no body.
    Verify403,
}

struct Device {
    port: u16,
    log: Fake,
}

async fn start_device() -> Device {
    start_faulty_device(Fault::None).await
}

async fn start_faulty_device(fault: Fault) -> Device {
    let control = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = control.local_addr().unwrap().port();
    let log = Fake::default();
    spawn_fake(&log, serve(control, vec![(log.clone(), fault)]));
    Device { port, log }
}

/// A loopback port that refuses each connect. It is the local port of an
/// open connection: nothing listens on it, and no listener can get it while
/// this value lives. Keep the value until the end of the test.
struct RefusedPort {
    addr: std::net::SocketAddr,
    _connection: (TcpStream, TcpStream),
}

impl RefusedPort {
    async fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let connect = TcpStream::connect(listener.local_addr().unwrap());
        let client = tokio::time::timeout(WAIT_LIMIT, connect)
            .await
            .unwrap()
            .unwrap();
        let (device, _) = tokio::time::timeout(WAIT_LIMIT, listener.accept())
            .await
            .unwrap()
            .unwrap();
        Self {
            addr: client.local_addr().unwrap(),
            _connection: (client, device),
        }
    }
}

/// Accepts a control connection on `listener` for each entry of `devices`,
/// and runs the fake device with that log and fault on it in its own task.
/// So a new connection is served while an earlier session still runs.
async fn serve(listener: TcpListener, devices: Vec<(Arc<Watched<Log>>, Fault)>) {
    for (log, fault) in devices {
        let (s, _) = listener.accept().await.unwrap();
        spawn_fake(&log, run_device(s, log.clone(), fault));
    }
}

/// The controller that the fake devices know.
fn controller() -> PairedController {
    PairedController {
        id: CLIENT_ID.to_vec(),
        ltpk: SigningKey::from_bytes(&CLIENT_SEED)
            .verifying_key()
            .to_bytes(),
        metadata: None,
    }
}

/// A socket for the events or the data stream, bound to a free loopback
/// port.
fn bound_socket() -> tokio::net::TcpSocket {
    // A small receive buffer, so writes wait soon when the device does not read.
    let socket = tokio::net::TcpSocket::new_v4().unwrap();
    socket.set_recv_buffer_size(16 * 1024).unwrap();
    socket.bind("127.0.0.1:0".parse().unwrap()).unwrap();
    socket
}

/// Answers a SETUP request: of the event channel when the body has
/// `isRemoteControlOnly`, else of the data stream. Starts the task of that
/// connection as `fault` says, or gives no answer. Sets `refused_data` to
/// the data port of `Fault::DataPort`.
async fn setup(
    s: &mut TcpStream,
    ch: &mut Channel,
    req: &Message,
    log: &Arc<Watched<Log>>,
    fault: Fault,
    sec: SharedSecret,
    refused_data: &mut Option<RefusedPort>,
) {
    let body = bplist::decode(&req.body()).unwrap().into_owned();
    let socket = bound_socket();
    let port = i64::from(socket.local_addr().unwrap().port());
    if body.get("isRemoteControlOnly").is_some() {
        let text = |k: &str| body.get(k).and_then(Value::as_str).unwrap().to_owned();
        log.lock()
            .unwrap()
            .device_ids
            .push((text("deviceID"), text("macAddress")));
        let resp = Value::Dict(vec![("eventPort".into(), Value::Int(port))]).encode();
        let listener = socket.listen(8).unwrap();
        spawn_fake(log, event_channel(listener, sec, log.clone()));
        reply(s, ch, req, &resp).await;
        return;
    }
    let stream = &body.get("streams").and_then(Value::as_array).unwrap()[0];
    let seed = stream
        .get("seed")
        .and_then(Value::as_i64)
        .unwrap()
        .cast_unsigned();
    if matches!(fault, Fault::DataPort) {
        *refused_data = Some(RefusedPort::new().await);
    }
    let port = refused_data.as_ref().map_or(port, |r| i64::from(r.addr.port()));
    let resp = Value::Dict(vec![(
        "streams".into(),
        Value::Array(vec![Value::Dict(vec![
            ("dataPort".into(), Value::Int(port)),
            ("streamID".into(), Value::Int(1)),
        ])]),
    )])
    .encode();
    match fault {
        // The client does not connect to the data port.
        Fault::DataPort
        | Fault::Record401
        | Fault::Record453
        | Fault::Record500
        | Fault::PasswordLocked => {}
        // No answer. With `DataSetup401`, this SETUP was refused before
        // and does not come here.
        Fault::Record | Fault::DataSetup401 => return,
        Fault::VerifyEmpty | Fault::VerifyNoState | Fault::Verify403 => {
            panic!("SETUP after a failed pair-verify")
        }
        Fault::DeviceInfo => {
            let listener = socket.listen(8).unwrap();
            spawn_fake(log, silent_data_stream(listener, log.clone()));
        }
        Fault::None | Fault::DropData | Fault::NoFeedback | Fault::CloseAtDeviceInfo => {
            let listener = socket.listen(8).unwrap();
            spawn_fake(log, data_stream(listener, sec, seed, log.clone(), fault));
        }
    }
    reply(s, ch, req, &resp).await;
}

/// Runs the fake device on the control connection `s`.
async fn run_device(mut s: TcpStream, log: Arc<Watched<Log>>, fault: Fault) {
    let mut ch = Channel::new();
    let mut verify = PairVerifyServer::new(
        DEVICE_ID,
        &DEVICE_LTSK,
        CLIENT_ID,
        controller().ltpk,
        [0x55; 32],
    );
    let mut secret: Option<SharedSecret> = None;
    // The data port of `Fault::DataPort`: refused while the task runs.
    let mut refused_data = None;

    let eof = loop {
        let req = match next_request(&mut s, &mut ch, &log, fault, secret.is_some()).await {
            Ok(Some(req)) => req,
            end => break end.is_ok(),
        };
        match (req.method().unwrap(), req.uri().unwrap()) {
            ("POST", "/pair-verify") => {
                log.lock().unwrap().verify_requests += 1;
                // TLV8 with one public key item of one byte.
                let no_state: &[u8] = &[0x03, 0x01, 0x00];
                let answer = match fault {
                    Fault::VerifyEmpty => Some((200, &[][..])),
                    Fault::VerifyNoState => Some((200, no_state)),
                    Fault::Verify403 => Some((403, &[][..])),
                    _ => None,
                };
                if let Some((status, body)) = answer {
                    reply_status(&mut s, &mut ch, &req, status, body).await;
                    continue;
                }
                let out = verify.handle(&req.body()).unwrap();
                reply(&mut s, &mut ch, &req, &out).await;
                if let Some(sec) = verify.shared_secret() {
                    secret = Some(sec.clone());
                    ch.enable_encryption(keys::control(sec, Side::Device));
                    log.lock().unwrap().closes.started = true;
                }
            }
            ("SETUP", _) => {
                let sec = secret.clone().unwrap();
                setup(&mut s, &mut ch, &req, &log, fault, sec, &mut refused_data).await;
            }
            ("RECORD", _) => match fault {
                Fault::Record => {}
                Fault::Record500 => reply_status(&mut s, &mut ch, &req, 500, b"").await,
                _ => reply(&mut s, &mut ch, &req, b"").await,
            },
            ("POST", "/feedback") => {
                log.lock().unwrap().feedback += 1;
                if !matches!(fault, Fault::NoFeedback) {
                    reply(&mut s, &mut ch, &req, b"").await;
                }
            }
            ("TEARDOWN", _) => {
                // The client writes its last data stream messages before
                // TEARDOWN. This lets the data stream task log them first.
                // A message written right after TEARDOWN is not told apart.
                tokio::task::yield_now().await;
                log.lock().unwrap().teardown = true;
                reply(&mut s, &mut ch, &req, b"").await;
            }
            other => panic!("unexpected {other:?}"),
        }
    };
    // Set before the drop of `s`, so the client sees it once it reads the end.
    log.lock().unwrap().control_eof = eof;
    count_close(&mut s, eof, &log).await;
}

/// A data stream that reads and drops all, and sends nothing.
async fn silent_data_stream(listener: TcpListener, log: Arc<Watched<Log>>) {
    let (mut s, _) = listener.accept().await.unwrap();
    let eof = loop {
        match s.read(&mut [0; 256]).await {
            Ok(0) => break true,
            Ok(_) => {}
            Err(_) => break false,
        }
    };
    count_close(&mut s, eof, &log).await;
}

/// Sends one request right after it connects, before RECORD is answered.
async fn event_channel(listener: TcpListener, secret: SharedSecret, log: Arc<Watched<Log>>) {
    let (mut s, _) = listener.accept().await.unwrap();
    let mut ch = Channel::new();
    ch.enable_encryption(keys::events(&secret, Side::Device));
    ch.send_request("POST", "/command", "RTSP/1.0", &[("CSeq", "7")], b"x");
    // A write error is ignored: the client closed, and the read below sees it.
    let _ = s.write_all(&ch.take_transmit()).await;
    let eof = loop {
        let m = match try_read_msg(&mut s, &mut ch).await {
            Ok(Some(m)) => m,
            end => break end.is_ok(),
        };
        assert_eq!(m.status(), Some(200));
        assert_eq!(m.cseq(), Some(7));
        log.lock().unwrap().event_acks += 1;
    };
    count_close(&mut s, eof, &log).await;
}

/// With `Fault::DropData`, closes after the answer to `CLIENT_UPDATES_CONFIG`.
/// With `Fault::CloseAtDeviceInfo`, closes when `DEVICE_INFO` arrives.
async fn data_stream(
    listener: TcpListener,
    secret: SharedSecret,
    seed: u64,
    log: Arc<Watched<Log>>,
    fault: Fault,
) {
    let (mut s, _) = listener.accept().await.unwrap();
    let mut ds = DataStream::new(keys::data_stream(&secret, seed, Side::Device), 500);
    loop {
        let read = tokio::select! {
            biased;
            () = log.until(|l| l.push_now.is_some()) => None,
            read = s.read_buf(ds.receive_buffer(4096)) => Some(read),
        };
        let Some(read) = read else {
            let out = log.lock().unwrap().push_now.take();
            if let Some(out) = out {
                ds.send(&out);
                // A write error is ignored: the client closed, and the next
                // read sees it.
                let _ = s.write_all(&ds.take_transmit()).await;
            }
            continue;
        };
        // A reset: the client closed without a graceful close.
        let Ok(n) = read else {
            count_close(&mut s, false, &log).await;
            return;
        };
        if n == 0 {
            count_close(&mut s, true, &log).await;
            return;
        }
        let (close, command) = handle_frames(&mut ds, &log, fault);
        let pushed = log.lock().unwrap().push.take();
        if let Some(out) = pushed {
            ds.send(&out);
        }
        if ds.has_transmit() {
            // A write error is ignored: the client closed, and the next read
            // sees it.
            let _ = s.write_all(&ds.take_transmit()).await;
        }
        if close {
            close_gracefully(s).await;
            return;
        }
        if command {
            // No limit: the fake waits until the test lets it read or hang up.
            log.until(|l| !l.stop_reading || l.hang_up).await;
            let hang_up = {
                let l = log.lock().unwrap();
                l.stop_reading && l.hang_up
            };
            if hang_up {
                // A reset on purpose: it ends the client's waiting write at
                // once. A drain would let that write go on.
                s.set_zero_linger().unwrap();
                return;
            }
        }
    }
}

/// Answers each received frame. Returns `(close, command)`: `close` is set
/// when `fault` asks to close, `command` when a `SEND_COMMAND` arrived.
fn handle_frames(ds: &mut DataStream, log: &Arc<Watched<Log>>, fault: Fault) -> (bool, bool) {
    let (mut close, mut command) = (false, false);
    while let Some(data) = ds.poll().unwrap() {
        for env in frames(data) {
            let env = env.unwrap();
            if fault == Fault::CloseAtDeviceInfo && env.is::<proto::DeviceInfoMessage>() {
                close = true;
                continue;
            }
            close |= fault == Fault::DropData && env.is::<proto::ClientUpdatesConfigMessage>();
            command |= env.is::<proto::SendCommandMessage>();
            if let Some(out) = handle(&env, log) {
                ds.send(&out);
            }
        }
    }
    (close, command)
}

fn handle(env: &Envelope, log: &Arc<Watched<Log>>) -> Option<Vec<u8>> {
    let lower = {
        let mut l = log.lock().unwrap();
        l.headers.push(Sent {
            kind: env.kind(),
            identifier: env.identifier().map(str::to_owned),
            unique_identifier: env.unique_identifier().map(str::to_owned),
        });
        l.lower_case_ids
    };
    // An answer carries the identifier of its request.
    let lower = if lower {
        env.identifier().map(str::to_lowercase)
    } else {
        None
    };
    let id = lower.as_deref().or_else(|| env.identifier());
    if env.is::<proto::DeviceInfoMessage>() {
        let name = {
            let mut l = log.lock().unwrap();
            l.device_info = Some(env.payload().unwrap());
            l.name.clone().unwrap_or_else(|| "Fake TV".into())
        };
        let info = proto::DeviceInfoMessage {
            name,
            device_uid: Some("UID-1".into()),
            ..Default::default()
        };
        // An output device update in the same frame, like a real device sends.
        let devices = proto::UpdateOutputDeviceMessage {
            output_devices: vec![proto::AvOutputDeviceDescriptor {
                unique_identifier: Some("UID-1".into()),
                is_volume_control_available: Some(!log.lock().unwrap().no_volume_control),
                volume_capabilities: Some(3),
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut out = mrp(&info, id, 0);
        out.extend(mrp(&devices, None, 0));
        return Some(out);
    }
    if env.is::<proto::SetConnectionStateMessage>() {
        let mut l = log.lock().unwrap();
        let after_teardown = l.teardown;
        l.connection_states.push(ConnectionState {
            identifier: env.identifier().map(str::to_owned),
            unique_identifier: env.unique_identifier().map(str::to_owned),
            payload: env.payload_bytes().map_or_default(|b| b.to_vec()),
            after_teardown,
        });
        return None;
    }
    if env.is::<proto::ClientUpdatesConfigMessage>() {
        let mut l = log.lock().unwrap();
        l.updates = Some(env.payload().unwrap());
        let (no_item, late_commands) = (l.no_item != NoItem::None, l.late_commands);
        let (idle, paused, reply) = (l.idle, l.paused, !l.no_updates_reply);
        let no_player = l.no_player;
        drop(l);
        let mut path = music_path();
        if no_player {
            path.player = None;
        }
        let mut out = if idle {
            Vec::new()
        } else {
            initial_state(path, no_item, late_commands, paused)
        };
        // The reply comes after the state, like on a real device.
        if reply {
            out.extend(mrp(&proto::ClientUpdatesConfigMessage::default(), id, 0));
        }
        return (!out.is_empty()).then_some(out);
    }
    if env.is::<proto::SendButtonEventMessage>() {
        let b: proto::SendButtonEventMessage = env.payload().unwrap();
        let (page, usage, down) = (b.usage_page?, b.usage?, b.button_down?);
        let mut log = log.lock().unwrap();
        log.buttons.push((page, usage, down));
        // Siri: the device starts and stops recording.
        return ((page, usage) == (0x0c, 0x04) && !log.no_recording).then(|| recording(down));
    }
    if env.is::<proto::SendCommandMessage>() {
        return command_reply(env, id, log);
    }
    if env.is::<proto::PlaybackQueueRequestMessage>() {
        return queue_reply(env, id, log);
    }
    handle_voice(env, id, log).or_else(|| handle_volume(env, id, log))
}

/// Answer to a `PlaybackQueueRequestMessage`.
fn queue_reply(env: &Envelope, id: Option<&str>, log: &Arc<Watched<Log>>) -> Option<Vec<u8>> {
    let r: proto::PlaybackQueueRequestMessage = env.payload().unwrap();
    let mut l = log.lock().unwrap();
    l.queue_requests
        .push((env.identifier().map(str::to_owned), r.clone()));
    if r.length == Some(1) && r.artwork_width.is_none() {
        l.item_requests += 1;
    }
    if l.no_queue_answer {
        return None;
    }
    if l.fail_queue {
        return Some(mrp(&proto::SetStateMessage::default(), id, 1));
    }
    // Every queue request asks for the assets, so the image size tells
    // an image request.
    let artwork = r.artwork_width.is_some();
    if l.no_item == NoItem::Reply && !artwork {
        let state = proto::SetStateMessage {
            playback_queue: Some(proto::PlaybackQueue::default()),
            ..Default::default()
        };
        return Some(mrp(&state, id, 0));
    }
    drop(l);
    // Only artwork requests get an image, like on a real device.
    #[allow(clippy::cast_possible_truncation, reason = "the tests ask for small widths")]
    let item = if artwork {
        proto::ContentItem {
            identifier: Some("video-1".into()),
            artwork_data: Some(bytes::Bytes::from_static(b"\x89PNG")),
            artwork_data_width: r.artwork_width.map(|w| w as i32),
            metadata: Some(proto::ContentItemMetadata {
                artwork_mime_type: Some("image/png".into()),
                ..Default::default()
            }),
            ..Default::default()
        }
    } else {
        video_item()
    };
    let state = proto::SetStateMessage {
        playback_queue: Some(proto::PlaybackQueue {
            location: Some(0),
            content_items: vec![item],
            ..Default::default()
        }),
        ..Default::default()
    };
    Some(mrp(&state, id, 0))
}

/// Answer to a `SendCommandMessage`.
fn command_reply(env: &Envelope, id: Option<&str>, log: &Arc<Watched<Log>>) -> Option<Vec<u8>> {
    let c: proto::SendCommandMessage = env.payload().unwrap();
    let cmd = c.command?;
    let mut l = log.lock().unwrap();
    l.commands.push(cmd);
    l.command_times.push(Instant::now());
    l.command_messages.push(c.clone());
    let mut faults = l.command_faults.iter_mut();
    let fault = faults.find(|f| f.command as i32 == cmd && f.answers > 0);
    let fault = fault.and_then(|f| {
        if f.skip > 0 {
            f.skip -= 1;
            return None;
        }
        f.answers -= 1;
        Some(f.error)
    });
    if let Some(o) = c.options {
        l.seeks.extend(o.playback_position);
        l.language_options.extend(o.language_option);
    }
    let (late_commands, fail_skip) = (l.late_commands, l.fail_skip);
    let not_supported = l.not_supported.contains(&cmd);
    let odd = l.odd_command_reply;
    drop(l);
    if let Some(error) = fault {
        return Some(mrp(&error.result(), id, 0));
    }
    if odd {
        return Some(mrp(&proto::GetVolumeResultMessage::default(), id, 0));
    }
    if not_supported {
        let result = proto::SendCommandResultMessage {
            handler_return_status: Some(404),
            ..Default::default()
        };
        return Some(mrp(&result, id, 0));
    }
    let late = [Command::SkipForward, Command::Stop, Command::BeginRewind];
    if late_commands && late.iter().any(|&c| c as i32 == cmd) {
        let result = proto::SendCommandResultMessage {
            handler_return_status: Some(404),
            ..Default::default()
        };
        let mut out = commands_state();
        out.extend(mrp(&result, id, 0));
        return Some(out);
    }
    if cmd == Command::NextTrack as i32 {
        // Device-level error code on the envelope.
        return Some(mrp(&proto::SendCommandResultMessage::default(), id, 6));
    }
    let fail = cmd == Command::Stop as i32 || (cmd == Command::SkipBackward as i32 && fail_skip);
    let send_error = i32::from(fail);
    let result = proto::SendCommandResultMessage {
        send_error: Some(send_error),
        ..Default::default()
    };
    Some(mrp(&result, id, 0))
}

/// State message with only the command list of the app. It names the
/// player of [`music_path`], which is the active player unless `no_player`
/// is set.
fn commands_state() -> Vec<u8> {
    let state = proto::SetStateMessage {
        player_path: Some(music_path()),
        supported_commands: Some(supported_commands()),
        ..Default::default()
    };
    mrp(&state, None, 0)
}

/// Now playing client, now playing player and state of `path`, sent after
/// `CLIENT_UPDATES_CONFIG`.
/// With `no_item`, a paused state without an item. With `late_commands`,
/// without the command list. With `paused`, the item is paused at 100 s.
/// When `path` has no player, no now playing player message is sent.
fn initial_state(
    path: proto::PlayerPath,
    no_item: bool,
    late_commands: bool,
    paused: bool,
) -> Vec<u8> {
    let mut out = mrp(
        &proto::SetNowPlayingClientMessage {
            client: path.client.clone(),
        },
        None,
        0,
    );
    if path.player.is_some() {
        let player = proto::SetNowPlayingPlayerMessage {
            player_path: Some(path.clone()),
        };
        out.extend(mrp(&player, None, 0));
    }
    let state = proto::SetStateMessage {
        player_path: Some(path),
        playback_state: Some(if paused {
            PlaybackState::Paused
        } else {
            PlaybackState::Playing
        } as i32),
        now_playing_info: Some(proto::NowPlayingInfo {
            title: Some("Song".into()),
            playback_rate: Some(if paused { 0.0 } else { 1.0 }),
            elapsed_time: Some(100.0),
            timestamp: Some(mrp::cocoa_time(std::time::SystemTime::now())),
            ..Default::default()
        }),
        playback_queue: Some(proto::PlaybackQueue {
            location: Some(0),
            content_items: vec![video_item()],
            ..Default::default()
        }),
        supported_commands: (!late_commands).then(supported_commands),
        ..Default::default()
    };
    if no_item {
        let paused = proto::SetStateMessage {
            playback_state: Some(PlaybackState::Paused as i32),
            playback_queue: None,
            now_playing_info: None,
            ..state
        };
        out.extend(mrp(&paused, None, 0));
        return out;
    }
    out.extend(mrp(&state, None, 0));
    out
}

/// Client message of the app at connect. `now_playing_visibility` is a
/// field that a player path from the client must not carry.
fn music_client() -> proto::NowPlayingClient {
    proto::NowPlayingClient {
        process_identifier: Some(42),
        bundle_identifier: Some("com.apple.TVMusic".into()),
        process_user_identifier: Some(501),
        now_playing_visibility: Some(1),
        display_name: Some("Music".into()),
        ..Default::default()
    }
}

/// Player message of the named player of the app at connect.
fn music_player() -> proto::NowPlayingPlayer {
    proto::NowPlayingPlayer {
        identifier: Some("player-1".into()),
        display_name: Some("Player".into()),
        ..Default::default()
    }
}

/// Path of the app at connect and its named player.
fn music_path() -> proto::PlayerPath {
    proto::PlayerPath {
        client: Some(music_client()),
        player: Some(music_player()),
        ..Default::default()
    }
}

/// Client message of the app of [`second_app`].
fn video_client() -> proto::NowPlayingClient {
    proto::NowPlayingClient {
        process_identifier: Some(77),
        bundle_identifier: Some("com.example.Video".into()),
        display_name: Some("Video".into()),
        ..Default::default()
    }
}

/// Messages that name a second app as the active app: its client message,
/// and its state with a playing item and no named player. Send them after
/// the connect, with `push` or `push_now`.
fn second_app() -> Vec<u8> {
    let client = video_client();
    let mut out = mrp(
        &proto::SetNowPlayingClientMessage {
            client: Some(client.clone()),
        },
        None,
        0,
    );
    let state = proto::SetStateMessage {
        player_path: Some(proto::PlayerPath {
            client: Some(client),
            ..Default::default()
        }),
        playback_state: Some(PlaybackState::Playing as i32),
        playback_queue: Some(proto::PlaybackQueue {
            location: Some(0),
            content_items: vec![video_item()],
            ..Default::default()
        }),
        ..Default::default()
    };
    out.extend(mrp(&state, None, 0));
    out
}

/// Commands of the app. These are not listed, so `AppleTv` uses another way:
/// `PreviousChapter`, `Play`, `TogglePlayPause`, `Stop`, `SkipForward`,
/// `BeginFastForward`.
fn supported_commands() -> proto::SupportedCommands {
    proto::SupportedCommands {
        supported_commands: [
            Command::ChangeRepeatMode,
            Command::NextChapter,
            Command::Pause,
            Command::SeekToPlaybackPosition,
            Command::SkipBackward,
        ]
        .into_iter()
        .map(|c| proto::CommandInfo {
            command: Some(c as i32),
            enabled: Some(true),
            ..Default::default()
        })
        // Fast forward and rewind rates only, as in the Apple TV app.
        .chain([proto::CommandInfo {
            command: Some(Command::ChangePlaybackRate as i32),
            enabled: Some(true),
            supported_rates: vec![-8.0, 8.0],
            ..Default::default()
        }])
        .collect(),
    }
}

/// Item with chapters at 0, 60, 120 and 180 s, and Swedish subtitles on.
fn video_item() -> proto::ContentItem {
    let chapter = |start: f64| proto::ContentItem {
        metadata: Some(proto::ContentItemMetadata {
            start_time: Some(start),
            ..Default::default()
        }),
        ..Default::default()
    };
    let subtitles = proto::LanguageOption {
        r#type: Some(mrp::LanguageType::Legible as i32),
        language_tag: Some("sv".into()),
        identifier: Some("sub-sv".into()),
        ..Default::default()
    };
    proto::ContentItem {
        identifier: Some("video-1".into()),
        metadata: Some(proto::ContentItemMetadata {
            duration: Some(240.0),
            ..Default::default()
        }),
        sections: [0.0, 60.0, 120.0, 180.0].map(chapter).into(),
        available_language_options: vec![proto::LanguageOptionGroup {
            language_options: vec![subtitles.clone()],
            ..Default::default()
        }],
        current_language_options: vec![subtitles],
        ..Default::default()
    }
}

fn recording(down: bool) -> Vec<u8> {
    use proto::set_recording_state_message::RecordingState;

    let state = if down {
        RecordingState::Recording
    } else {
        RecordingState::NotRecording
    };
    let msg = proto::SetRecordingStateMessage {
        state: Some(state as i32),
    };
    mrp(&msg, None, 0)
}

/// Voice device registration and voice input.
fn handle_voice(env: &Envelope, id: Option<&str>, log: &Arc<Watched<Log>>) -> Option<Vec<u8>> {
    if env.is::<proto::RegisterVoiceInputDeviceMessage>() {
        log.lock().unwrap().voice_devices += 1;
        let reply = proto::RegisterVoiceInputDeviceResponseMessage {
            device_id: Some(7),
            error_code: Some(0),
        };
        return Some(mrp(&reply, id, 0));
    }
    if env.is::<proto::SendVoiceInputMessage>() {
        let m: proto::SendVoiceInputMessage = env.payload().unwrap();
        let block = m.data_block?;
        let time = block.time?.timestamp?;
        let size = block.buffer?.contents?.len();
        log.lock().unwrap().voice.push((time, size));
    }
    None
}

/// Volume messages: set, get and mute.
fn handle_volume(env: &Envelope, id: Option<&str>, log: &Arc<Watched<Log>>) -> Option<Vec<u8>> {
    if env.is::<proto::SetVolumeMessage>() {
        let v: proto::SetVolumeMessage = env.payload().unwrap();
        let mut l = log.lock().unwrap();
        l.volume_uids.extend(v.output_device_uid.clone());
        l.volume_messages.push(v.clone());
        let answer = l.volume_answer.encode::<proto::SetVolumeMessage>(id);
        if v.output_device_uid.as_deref() == Some("UID-1") {
            l.volume = v.volume;
            return answer;
        }
        drop(l);
        // Another output device: report its new volume.
        let changed = proto::VolumeDidChangeMessage {
            volume: v.volume,
            output_device_uid: v.output_device_uid,
            ..Default::default()
        };
        let mut out = mrp(&changed, None, 0);
        out.extend(answer.unwrap_or_default());
        return Some(out);
    }
    if env.is::<proto::ModifyOutputContextRequestMessage>() {
        // The device reports the new group in a device info update.
        let r: proto::ModifyOutputContextRequestMessage = env.payload().unwrap();
        let grouped = r
            .adding_devices
            .iter()
            .map(|uid| proto::DeviceInfoMessage {
                device_uid: Some(uid.clone()),
                name: format!("Speaker {uid}"),
                ..Default::default()
            })
            .collect();
        let info = proto::DeviceInfoMessage {
            name: "Fake TV".into(),
            device_uid: Some("UID-1".into()),
            grouped_devices: grouped,
            ..Default::default()
        };
        return Some(mrp(&info, None, 0));
    }
    if env.is::<proto::GetVolumeMessage>() {
        let r: proto::GetVolumeMessage = env.payload().unwrap();
        // Another output device has another level.
        let volume = if r.output_device_uid.as_deref() == Some("UID-1") {
            0.3
        } else {
            0.45
        };
        let result = proto::GetVolumeResultMessage {
            volume: Some(volume),
        };
        let answer = mrp(&result, id, 0);
        let mut l = log.lock().unwrap();
        l.volume_queries
            .push(("level", r.output_device_uid.unwrap_or_default()));
        if !l.swap_answers {
            return Some(answer);
        }
        // The first answer waits for the second request and is sent after
        // the answer to it.
        let Some(first) = l.held_answer.take() else {
            l.held_answer = Some(answer);
            return None;
        };
        l.swap_answers = false;
        let mut out = answer;
        out.extend(first);
        return Some(out);
    }
    if env.is::<proto::GetVolumeMutedMessage>() {
        let r: proto::GetVolumeMutedMessage = env.payload().unwrap();
        log.lock()
            .unwrap()
            .volume_queries
            .push(("muted", r.output_device_uid.unwrap_or_default()));
        let result = proto::GetVolumeMutedResultMessage {
            is_muted: Some(false),
        };
        return Some(mrp(&result, id, 0));
    }
    if env.is::<proto::GetVolumeControlCapabilitiesMessage>() {
        // Not answered.
        let r: proto::GetVolumeControlCapabilitiesMessage = env.payload().unwrap();
        log.lock()
            .unwrap()
            .volume_queries
            .push(("capabilities", r.output_device_uid.unwrap_or_default()));
        return None;
    }
    if env.is::<proto::SetVolumeMutedMessage>() {
        let m: proto::SetVolumeMutedMessage = env.payload().unwrap();
        let mut l = log.lock().unwrap();
        l.volume_uids.extend(m.output_device_uid.clone());
        l.mute_messages.push(m.clone());
        let answer = l.volume_answer.encode::<proto::SetVolumeMutedMessage>(id);
        drop(l);
        let changed = proto::VolumeMutedDidChangeMessage {
            is_muted: m.is_muted,
            output_device_uid: m.output_device_uid,
        };
        let mut out = mrp(&changed, None, 0);
        out.extend(answer.unwrap_or_default());
        return Some(out);
    }
    None
}

fn options() -> ClientOptions {
    let mut options = ClientOptions::default();
    // Not reached when the fake answers.
    options.timeout = WAIT_LIMIT;
    options
}

/// Fake AirPlay pair-setup. Returns the paired controller and the client names it saw.
async fn pair_device(listener: TcpListener) -> (Option<PairedController>, Vec<String>) {
    pair_device_with(listener, PIN).await
}

/// Like [`pair_device`], with `secret` in place of the PIN: the password of
/// a device that shows no PIN.
async fn pair_device_with(
    listener: TcpListener,
    secret: &str,
) -> (Option<PairedController>, Vec<String>) {
    let (controller, names, _) = pair_device_inner(listener, secret, None).await;
    (controller, names)
}

/// Like [`pair_device`], but the request with the index `at` gets `status`
/// and no body. The requests of a pairing are `/pair-pin-start` (index 0)
/// and pair-setup M1, M3 and M5. Returns the URI of each request it read.
async fn pair_device_refusing(listener: TcpListener, at: usize, status: u16) -> Vec<String> {
    pair_device_inner(listener, PIN, Some((at, status))).await.2
}

/// Fake AirPlay pair-setup with `secret`. With `refused`, the request with
/// that index gets that status and no body. Returns the paired controller,
/// the client names it saw and the URI of each request it read.
async fn pair_device_inner(
    listener: TcpListener,
    secret: &str,
    refused: Option<(usize, u16)>,
) -> (Option<PairedController>, Vec<String>, Vec<String>) {
    let (mut s, _) = listener.accept().await.unwrap();
    let mut ch = Channel::new();
    let mut server = PairSetupServer::new(DEVICE_ID, &DEVICE_LTSK, secret, [9; 16], &[0x77; 32]);
    let mut names = Vec::new();
    let mut uris = Vec::new();
    while server.controller().is_none() {
        let Some(req) = read_msg(&mut s, &mut ch).await else {
            break;
        };
        names.extend(req.header("X-Apple-Client-Name").map(str::to_owned));
        let (method, uri) = (req.method().unwrap(), req.uri().unwrap());
        uris.push(uri.to_owned());
        if let Some((_, status)) = refused.filter(|r| r.0 == uris.len() - 1) {
            reply_status(&mut s, &mut ch, &req, status, b"").await;
            continue;
        }
        match (method, uri) {
            ("POST", "/pair-pin-start") => reply(&mut s, &mut ch, &req, b"").await,
            ("POST", "/pair-setup") => {
                let out = server.handle(&req.body()).unwrap();
                reply(&mut s, &mut ch, &req, &out).await;
            }
            other => panic!("unexpected {other:?}"),
        }
    }
    close_gracefully(s).await;
    (server.controller().cloned(), names, uris)
}
