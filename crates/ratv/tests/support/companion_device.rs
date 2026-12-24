// Fake Companion device. Included with `include!` by the tests that use it.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ratv::companion::{
    self, AttentionState, ButtonState, ClientOptions, Event, HidCommand, MediaControlFlags,
    PairOptions,
};
use ratv::{Credentials, Error, ExposeSecret};
use ratv_codec::opack::{Encoder, Value};
use ratv_companion::message::{Message, MessageType};
use ratv_companion::{Connection, FrameType, pairing};
use ratv_hap::accessory::{PairSetupServer, PairVerifyServer, PairedController};
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};
use tokio::net::TcpListener;

include!("close.rs");
include!("watched.rs");

/// A stream of the fake device: in memory or TCP.
trait DeviceIo: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send {}

impl<T: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send> DeviceIo for T {}

// Same as the fake MRP device, so one set of credentials works for both.
const DEVICE_ID: &[u8] = b"58:55:CA:00:00:02";
const DEVICE_LTSK: [u8; 32] = [0x42; 32];
/// Starts with 0, so a logged whole number cannot match it by chance.
const PIN: &str = "0428";

#[derive(Default, Debug)]
// Test flags and results, not a state machine.
#[allow(clippy::struct_excessive_bools)]
struct Log {
    hid: Vec<(i64, i64)>,
    /// `_mcc` codes of media commands, without volume reads and changes.
    media: Vec<i64>,
    launched: Vec<String>,
    account: Option<String>,
    volume: Option<f64>,
    /// `_vol` in the volume reply; 0.25 when `None`.
    reply_volume: Option<f64>,
    session_stopped: bool,
    /// The client closed its side of the session. Set before the device
    /// closes its side.
    client_closed: bool,
    /// `_hidT` events as (x, y, phase).
    touches: Vec<(i64, i64, i64)>,
    /// Siri messages in order: `click`, `down` and `up` for a Siri key
    /// message with `_hBtS` 0, 1 and 2, `start`, `stop`, or the packet sizes
    /// of an audio event. Also `menu` for a Menu key press, which ends a Siri
    /// session.
    siri: Vec<String>,
    /// `_pttEligible` of each Siri start and stop.
    siri_ptt: Vec<Option<bool>>,
    /// Level of each audio event.
    siri_levels: Vec<f64>,
    /// Set before connecting: Siri is off in the device settings.
    siri_off: bool,
    /// How the device answers `FetchSiriStatus`.
    siri_fetch: SiriFetch,
    /// Number of `FetchSiriStatus` requests.
    siri_fetches: usize,
    /// Sends a `SiriStatus` event that says off before it handles the next
    /// message. Taken when sent.
    siri_off_event: bool,
    /// How the device answers `_siriStart`.
    siri_start: SiriStartAnswer,
    /// Answers the Siri key message with this `_hBtS` with an error.
    siri_key_error: Option<i64>,
    /// Does not answer the click and the press of the Siri key.
    siri_key_silent: bool,
    /// Answers `_siriStop` with an error.
    siri_stop_error: bool,
    /// Does not answer `FetchCurrentNowPlayingInfoEvent`.
    no_now_playing: bool,
    /// Answers `FetchCurrentNowPlayingInfoEvent` with an error.
    fail_now_playing: bool,
    /// Answers `FetchCurrentNowPlayingInfoEvent` without a now playing event.
    silent_now_playing: bool,
    /// Number of `FetchCurrentNowPlayingInfoEvent` requests.
    now_playing_fetches: usize,
    /// Sends a now playing event that cannot be read before the answer to
    /// `FetchCurrentNowPlayingInfoEvent`, and one before the answer to
    /// `FetchUserAccountsEvent`, empty unless `late_title`.
    late_now_playing: bool,
    /// With `late_now_playing`: the event before the answer to
    /// `FetchUserAccountsEvent` has a title.
    late_title: bool,
    /// Sends the `SupportedActions` event that answers
    /// `FetchSupportedActionsEvent` only before the answer to
    /// `FetchUserAccountsEvent`, followed by a second one for a screen change.
    late_screen: bool,
    /// Does not answer `_sessionStop`.
    no_stop_reply: bool,
    /// Sends a power state event with this state (1 is asleep) before it
    /// handles the next message, as when another remote puts the device to
    /// sleep.
    status_event: Option<i64>,
    /// On a Menu press, sends a power state event with this state before the
    /// answer, as when the device changes state during the press.
    menu_event: Option<i64>,
    /// Answers a Menu press with an error.
    menu_error: bool,
    /// After the answer to the Menu release, sends an idle power state event
    /// that a test can wait for, waits until `send_paused` is set, then sends
    /// a now playing event that says paused, as when the paused item becomes
    /// known after the wake. Its title is the one of the fake MRP item, so the
    /// merge uses its state.
    menu_paused: bool,
    /// See `menu_paused`.
    send_paused: bool,
    /// Does not answer a Menu press.
    hold_menu: bool,
    /// Does not answer `FetchAttentionState`.
    no_attention: bool,
    /// Number of `FetchAttentionState` requests.
    attention_fetches: usize,
    /// Answers the next `FetchAttentionState` with an error.
    fail_attention: bool,
    /// `state` in the answer to the next `FetchAttentionState`, before
    /// `attention` is used.
    attention_once: Option<i64>,
    /// `_i` and `_pubID` of the last `_systemInfo` request.
    system_ids: Option<(String, String)>,
    /// Answers `_systemInfo` with an error.
    fail_system_info: bool,
    /// `state` in the answer to `FetchAttentionState`: 3 (awake) when `None`.
    attention: Option<i64>,
    /// The now playing event that answers `FetchCurrentNowPlayingInfoEvent`
    /// says paused.
    paused: bool,
    /// `_mcF` in the `_iMC` event that answers `_interest`: 0x103 when `None`.
    media_flags: Option<i64>,
    /// Number of `_interest` events.
    interests: usize,
    /// `_tiD` in the answer to `_tiStart`, if set. Else the archive of the
    /// focused text field.
    text_data: Option<Vec<u8>>,
    /// The answer to `_tiStart` has no `_tiD`: no text field has focus.
    no_text_field: bool,
    /// Sent before the device handles the next message, as an OPACK string
    /// that is no message. Taken when sent.
    invalid_payload: Option<String>,
    /// How the client closed its sessions.
    closes: ClientCloses,
}

/// Answer of the fake device to `FetchSiriStatus`.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum SiriFetch {
    /// The Siri info as the content, with the value of `Log::siri_off`.
    #[default]
    Same,
    /// Siri is on, with the Siri info as the content.
    On,
    /// Siri is off, with the Siri info in a `_siriInfo` field.
    Off,
    /// An empty dictionary, which has no Siri info.
    Empty,
    /// An error.
    Error,
    /// No answer.
    Silent,
}

/// Answer of the fake device to `_siriStart`.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum SiriStartAnswer {
    /// An empty response.
    #[default]
    Accept,
    /// An error.
    Refuse,
    /// No answer.
    Silent,
    /// An error, sent when the Siri key up arrives, before the answer to
    /// the key up.
    RefuseAtKeyUp,
}

/// Value of an integer key in an OPACK dictionary.
fn int_key<'v>(v: &'v Value<'_>, key: i64) -> Option<&'v Value<'v>> {
    v.as_dict()?
        .iter()
        .find(|(k, _)| k.as_i64() == Some(key))
        .map(|(_, v)| v)
}

/// The `_siriEndpoint` request that the device sends when it stops listening.
fn siri_endpoint_request() -> Vec<u8> {
    let mut ev = Vec::new();
    Encoder::new(&mut ev).dict(4, |e| {
        e.str("_i").str("_siriEndpoint");
        e.str("_x").int(2);
        e.str("_t").int(MessageType::Request as i64);
        e.str("_c").dict(0, |_| {});
    });
    ev
}

/// Checks a `_siA` event and returns its packet sizes, like `3+2`, and its
/// level.
fn siri_audio(msg: &Message<'_>) -> (String, f64) {
    let c = msg.content().unwrap();
    let data = int_key(c, 3).and_then(Value::as_bytes).unwrap();
    // A float, not an integer.
    let Some(&Value::Float(level)) = int_key(c, 4) else {
        panic!("no float level in {c:?}");
    };
    let mut offset = 0;
    let mut sizes = Vec::new();
    for p in int_key(c, 5).and_then(Value::as_array).unwrap() {
        let size = int_key(p, 1).and_then(Value::as_i64).unwrap();
        assert_eq!(int_key(p, 2).and_then(Value::as_i64), Some(offset));
        offset += size;
        sizes.push(size.to_string());
    }
    assert_eq!(usize::try_from(offset).unwrap(), data.len());
    (sizes.join("+"), level)
}

/// `_tiD` archive of a focused text field, shaped like the one tvOS sends.
fn text_field_archive(text: &str) -> Vec<u8> {
    use ratv_codec::bplist::Value;
    Value::Dict(vec![
        (
            "$top".into(),
            Value::Dict(vec![
                ("sessionUUID".into(), Value::Uid(1)),
                ("documentState".into(), Value::Uid(2)),
            ]),
        ),
        (
            "$objects".into(),
            Value::Array(vec![
                Value::from("$null"),
                Value::from(&[7u8; 16][..]),
                Value::Dict(vec![("docSt".into(), Value::Uid(3))]),
                Value::Dict(vec![("contextBeforeInput".into(), Value::Uid(4))]),
                Value::from(text),
            ]),
        ),
    ])
    .encode()
}

/// Applies an archived `RTITextOperations` from `_tiC` to `text`.
fn apply_text_operation(data: &[u8], text: &mut String) {
    use ratv_codec::bplist::{self, Value};
    let v = bplist::decode(data).unwrap();
    let objects = v.get("$objects").and_then(Value::as_array).unwrap();
    let object = |v: &Value<'_>| -> Value<'static> {
        match v {
            Value::Uid(i) => objects[usize::try_from(*i).unwrap()].clone().into_owned(),
            other => other.clone().into_owned(),
        }
    };
    let ops = object(v.get("$top").unwrap().get("textOperations").unwrap());
    let target = object(ops.get("targetSessionUUID").unwrap());
    assert_eq!(
        target.get("NS.uuidbytes").and_then(Value::as_bytes),
        Some(&[7u8; 16][..])
    );
    if ops.get("textToAssert").is_some() {
        text.clear();
    }
    let output = object(ops.get("keyboardOutput").unwrap());
    if let Some(insert) = output.get("insertionText") {
        text.push_str(object(insert).as_str().unwrap());
    }
}

/// The next frame. `None` at the end of the stream, or after a read error
/// such as a reset.
async fn read_frame(s: &mut impl DeviceIo, conn: &mut Connection) -> Option<ratv_companion::Frame> {
    loop {
        if let Some(f) = conn.poll_frame().unwrap() {
            return Some(f);
        }
        if s.read_buf(conn.receive_buffer(4096)).await.unwrap_or(0) == 0 {
            return None;
        }
    }
}

/// Sends a frame. A write error is ignored: the client closed, and the next
/// read sees it.
async fn send(s: &mut impl DeviceIo, conn: &mut Connection, ty: FrameType, payload: &[u8]) {
    conn.send(ty, payload);
    let _ = s.write_all(&conn.take_transmit()).await;
}

fn pair_reply(tlv: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    Encoder::new(&mut out).dict(1, |e| {
        e.str("_pd").data(tlv);
    });
    out
}

/// Fake device side of pair-setup. Returns the paired controller.
async fn device_pair_setup(s: DuplexStream) -> PairedController {
    device_pair_setup_with_noise(s, false).await
}

/// Like [`device_pair_setup`]. With `noise`, sends other frames before each reply.
async fn device_pair_setup_with_noise(s: DuplexStream, noise: bool) -> PairedController {
    pair_setup_steps(s, noise).await.0.expect("paired")
}

/// Fake device side of pair-setup that ends when the controller is paired
/// or the stream ends. Returns the paired controller, if any, and the number
/// of pair-setup frames read.
async fn device_pair_setup_count(s: DuplexStream) -> (Option<PairedController>, usize) {
    pair_setup_steps(s, false).await
}

/// Pair-setup until the controller is paired or the stream ends. With
/// `noise`, sends other frames before each reply.
async fn pair_setup_steps(
    mut s: DuplexStream,
    noise: bool,
) -> (Option<PairedController>, usize) {
    let mut conn = Connection::new();
    let mut server = PairSetupServer::new(DEVICE_ID, &DEVICE_LTSK, PIN, [9; 16], &[0x77; 32]);
    let mut frames = 0;
    while server.controller().is_none() {
        let Some(frame) = read_frame(&mut s, &mut conn).await else {
            break;
        };
        frames += 1;
        let tlv = pairing::decode(&frame.payload).unwrap();
        let reply = server.handle(&tlv).unwrap();
        if noise {
            send(&mut s, &mut conn, FrameType::NO_OP, &[]).await;
            send(&mut s, &mut conn, FrameType::U_OPACK, &[0xE0]).await;
        }
        send(
            &mut s,
            &mut conn,
            FrameType::PAIR_SETUP_NEXT,
            &pair_reply(&reply),
        )
        .await;
    }
    (server.controller().cloned(), frames)
}

fn response(xid: u32, id: &str, content: impl FnOnce(&mut Encoder<'_>)) -> Vec<u8> {
    let mut out = Vec::new();
    Encoder::new(&mut out).dict(4, |e| {
        e.str("_i").str(id);
        e.str("_x").int(xid.into());
        e.str("_t").int(MessageType::Response as i64);
        e.str("_c");
        content(e);
    });
    out
}

fn error_response(xid: u32, code: i64, message: &str) -> Vec<u8> {
    let mut out = Vec::new();
    Encoder::new(&mut out).dict(4, |e| {
        e.str("_x").int(xid.into());
        e.str("_t").int(3);
        e.str("_ec").int(code);
        e.str("_em").str(message);
    });
    out
}

/// Archived Siri capability as in `_siriInfo`: status 1 is on, 2 is off.
fn siri_capability(status: i64) -> Vec<u8> {
    use ratv_codec::bplist::Value as P;
    let dict = |entries: Vec<(&'static str, P<'static>)>| -> P<'static> {
        P::Dict(entries.into_iter().map(|(k, v)| (k.into(), v)).collect())
    };
    dict(vec![
        ("$top", dict(vec![("root", P::Uid(1))])),
        (
            "$objects",
            P::Array(vec![
                P::String("$null".into()),
                dict(vec![("SVDAssistantEnabledCapabilityBacking", P::Uid(2))]),
                dict(vec![(
                    "primitivesMap_AssistantEnabledCapability::supportStatus",
                    P::Uid(3),
                )]),
                dict(vec![("supportStatus", P::Int(status))]),
            ]),
        ),
    ])
    .encode()
}

/// `SiriStatus` event: status 1 is on, 2 is off.
fn siri_status_event(status: i64) -> Vec<u8> {
    let capability = siri_capability(status);
    let mut ev = Vec::new();
    Encoder::new(&mut ev).dict(4, |e| {
        e.str("_i").str("SiriStatus");
        e.str("_x").int(4);
        e.str("_t").int(MessageType::Event as i64);
        e.str("_c").dict(1, |e| {
            e.str("deviceCapabilitiesV2").array(1, |e| {
                e.data(&capability);
            });
        });
    });
    ev
}

/// Answer to `FetchSiriStatus`, if any.
fn siri_fetch(log: &Watched<Log>, xid: u32, id: &str) -> Option<Vec<u8>> {
    let (fetch, off) = {
        let mut log = log.lock().unwrap();
        log.siri_fetches += 1;
        (log.siri_fetch, log.siri_off)
    };
    let info = |e: &mut Encoder<'_>, status| {
        let capability = siri_capability(status);
        e.dict(1, |e| {
            e.str("deviceCapabilitiesV2").array(1, |e| {
                e.data(&capability);
            });
        });
    };
    match fetch {
        SiriFetch::Same => Some(response(xid, id, |e| info(e, if off { 2 } else { 1 }))),
        SiriFetch::On => Some(response(xid, id, |e| info(e, 1))),
        SiriFetch::Off => Some(response(xid, id, |e| {
            e.dict(1, |e| {
                e.str("_siriInfo");
                info(e, 2);
            });
        })),
        SiriFetch::Empty => Some(response(xid, id, |e| {
            e.dict(0, |_| {});
        })),
        SiriFetch::Error => Some(error_response(xid, -6714, "No request handler")),
        SiriFetch::Silent => None,
    }
}

/// `NowPlayingInfo` event with `archive` as its data.
fn now_playing_event_with(archive: &[u8]) -> Vec<u8> {
    let mut ev = Vec::new();
    Encoder::new(&mut ev).dict(4, |e| {
        e.str("_i").str("NowPlayingInfo");
        e.str("_x").int(5);
        e.str("_t").int(MessageType::Event as i64);
        e.str("_c").dict(1, |e| {
            e.str("NowPlayingInfoKey").data(archive);
        });
    });
    ev
}

/// `SupportedActions` event.
fn screen_event(guide: bool) -> Vec<u8> {
    let mut ev = Vec::new();
    Encoder::new(&mut ev).dict(4, |e| {
        e.str("_i").str("SupportedActions");
        e.str("_x").int(3);
        e.str("_t").int(MessageType::Event as i64);
        e.str("_c").dict(1, |e| {
            e.str("GuideSupportedKey").bool(guide);
        });
    });
    ev
}

/// `NowPlayingInfo` event whose archive root has no fields.
fn empty_now_playing_event() -> Vec<u8> {
    use ratv_codec::bplist::Value as P;
    let archive = P::Dict(
        [
            ("$top".into(), P::Dict([("root".into(), P::Uid(1))].into())),
            (
                "$objects".into(),
                P::Array(vec![P::String("$null".into()), P::Dict(Vec::new())]),
            ),
        ]
        .into(),
    )
    .encode();
    now_playing_event_with(&archive)
}

/// `NowPlayingInfo` event with a keyed archive, as the device sends it.
fn now_playing_event(title: &str, state: i64) -> Vec<u8> {
    use ratv_codec::bplist::Value as P;
    let dict = |entries: Vec<(&'static str, P<'static>)>| -> P<'static> {
        P::Dict(entries.into_iter().map(|(k, v)| (k.into(), v)).collect())
    };
    let archive = dict(vec![
        ("$top", dict(vec![("root", P::Uid(1))])),
        (
            "$objects",
            P::Array(vec![
                P::String("$null".into()),
                dict(vec![
                    ("playbackState", P::Uid(2)),
                    ("playbackRate", P::Uid(3)),
                    ("metadata", P::Uid(4)),
                    ("imageData", P::Uid(5)),
                ]),
                P::Int(state),
                P::Real(if state == 1 { 1.0 } else { 0.0 }),
                dict(vec![
                    ("title", P::Uid(6)),
                    ("timeOffset", P::Real(12.0)),
                    ("timestamp", P::Real(100.0)),
                ]),
                P::Data(b"jpeg".to_vec().into()),
                P::String(title.to_owned().into()),
            ]),
        ),
    ])
    .encode();
    let mut ev = Vec::new();
    Encoder::new(&mut ev).dict(4, |e| {
        e.str("_i").str("NowPlayingInfo");
        e.str("_x").int(5);
        e.str("_t").int(MessageType::Event as i64);
        e.str("_c").dict(1, |e| {
            e.str("NowPlayingInfoKey").data(&archive);
        });
    });
    ev
}

/// `SystemStatus` event with a power state, for example 1 for asleep.
fn system_status_event(state: i64) -> Vec<u8> {
    let mut ev = Vec::new();
    Encoder::new(&mut ev).dict(4, |e| {
        e.str("_i").str("SystemStatus");
        e.str("_x").int(6);
        e.str("_t").int(MessageType::Event as i64);
        e.str("_c").dict(1, |e| {
            e.str("state").int(state);
        });
    });
    ev
}

/// Test only request: the fake device sends a `SystemStatus` event with
/// this power state, then answers.
struct SendSystemStatus(i64);

impl ratv_companion::message::Outgoing for SendSystemStatus {
    const ID: &str = "sendSystemStatus";
    fn content(&self, e: &mut Encoder<'_>) {
        e.dict(1, |e| {
            e.str("state").int(self.0);
        });
    }
}

/// Fails unless the fake recorded exactly these key events and media
/// commands. Used by the `AppleTv` tests, which need MRP.
#[cfg(feature = "mrp")]
fn assert_sent(log: &Watched<Log>, hid: &[(i64, i64)], media: &[i64]) {
    let log = log.lock().unwrap();
    assert_eq!((log.hid.as_slice(), log.media.as_slice()), (hid, media));
}

fn empty(e: &mut Encoder<'_>) {
    e.dict(0, |_| {});
}

/// Fake device side of a session: pair-verify, then answers requests. Counts
/// the close of the client in [`Log::closes`].
#[allow(clippy::too_many_lines)]
async fn device_session(mut s: impl DeviceIo, controller: PairedController, log: Arc<Watched<Log>>) {
    let mut conn = Connection::new();
    if !device_pair_verify(&mut s, &mut conn, controller).await {
        close_gracefully(s).await;
        return;
    }
    log.lock().unwrap().closes.started = true;

    // A real device ends the session when another app is launched.
    let mut session_gone = false;
    // Focused text field on the device.
    let mut text = String::from("hel");
    // tvOS 26 ignores `Fetch*` requests until a TV Remote session is started.
    let mut tv_remote = false;
    let mut interest_seen = false;
    // `_x` of a `_siriStart` that is answered when the Siri key up arrives.
    let mut held_start = None;
    while let Some(frame) = read_frame(&mut s, &mut conn).await {
        assert_eq!(frame.ty, FrameType::E_OPACK);
        let msg = Message::decode(&frame.payload).unwrap();
        let xid = msg.xid().unwrap();
        // A response has no `_i`. The only response of the client is the answer to
        // `_siriEndpoint`.
        let id = msg.id().unwrap_or("").to_owned();
        let int = |k: &str| msg.field(k).and_then(Value::as_i64);
        let status = log.lock().unwrap().status_event.take();
        if let Some(state) = status {
            let ev = system_status_event(state);
            send(&mut s, &mut conn, FrameType::E_OPACK, &ev).await;
        }
        if std::mem::take(&mut log.lock().unwrap().siri_off_event) {
            let ev = siri_status_event(2);
            send(&mut s, &mut conn, FrameType::E_OPACK, &ev).await;
        }
        let invalid = log.lock().unwrap().invalid_payload.take();
        if let Some(text) = invalid {
            let mut payload = Vec::new();
            Encoder::new(&mut payload).str(&text);
            send(&mut s, &mut conn, FrameType::E_OPACK, &payload).await;
        }
        // Sent after the reply.
        let mut after_reply = None;
        if id == "FetchCurrentNowPlayingInfoEvent" {
            log.lock().unwrap().now_playing_fetches += 1;
        }
        if id == "FetchAttentionState" {
            log.lock().unwrap().attention_fetches += 1;
        }
        let reply = match id.as_str() {
            "_interest" => Some(interest(&log, &msg, &mut interest_seen)),
            "_systemInfo" if log.lock().unwrap().fail_system_info => {
                Some(error_response(xid, -6714, "Not ready"))
            }
            "_systemInfo" => Some(system_info(&log, &msg, xid, &id)),
            "_tiStop" | "_touchStart" => Some(response(xid, &id, empty)),
            "_hidT" => {
                let touch = (
                    int("_cx").unwrap(),
                    int("_cy").unwrap(),
                    int("_tPh").unwrap(),
                );
                log.lock().unwrap().touches.push(touch);
                None
            }
            "_sessionStart" => Some(response(xid, &id, |e| {
                e.dict(1, |e| {
                    e.str("_sid").int(77);
                });
            })),
            "TVRCSessionStart" => {
                assert_eq!(
                    msg.field("ProtocolVersionKey").and_then(Value::as_str),
                    Some("1.2")
                );
                tv_remote = true;
                Some(response(xid, &id, empty))
            }
            "FetchAttentionState" | "FetchLaunchableApplicationsEvent" | "FetchSiriStatus"
                if !tv_remote =>
            {
                None
            }
            "FetchSiriStatus" => siri_fetch(&log, xid, &id),
            "_sessionStop" if session_gone => Some(error_response(xid, 58809, "Session not found")),
            "_sessionStop" => {
                let mut log = log.lock().unwrap();
                log.session_stopped = true;
                (!log.no_stop_reply).then(|| response(xid, &id, empty))
            }
            "_hidC" => {
                // The Siri key up.
                if (int("_hidC"), int("_hBtS")) == (Some(10), Some(2))
                    && let Some(start) = held_start.take()
                {
                    let refused = error_response(start, -6705, "Siri failed");
                    send(&mut s, &mut conn, FrameType::E_OPACK, &refused).await;
                }
                hid_command(&mut s, &mut conn, &log, &msg, xid, &id, &mut after_reply).await
            }
            "_mcc" => Some(media_control(&log, &msg, xid, &id)),
            "FetchAttentionState" if log.lock().unwrap().no_attention => None,
            "FetchAttentionState" if std::mem::take(&mut log.lock().unwrap().fail_attention) => {
                Some(error_response(xid, -6714, "Not ready"))
            }
            "FetchAttentionState" => {
                let state = {
                    let mut log = log.lock().unwrap();
                    log.attention_once.take().or(log.attention).unwrap_or(3)
                };
                Some(response(xid, &id, |e| {
                    e.dict(1, |e| {
                        e.str("state").int(state);
                    });
                }))
            }
            "FetchSupportedActionsEvent" => {
                // The event comes before the response; `late_screen` tests the other order.
                if !log.lock().unwrap().late_screen {
                    send(&mut s, &mut conn, FrameType::E_OPACK, &screen_event(true)).await;
                }
                Some(response(xid, &id, empty))
            }
            "FetchCurrentNowPlayingInfoEvent" if log.lock().unwrap().no_now_playing => None,
            "FetchCurrentNowPlayingInfoEvent" if log.lock().unwrap().fail_now_playing => {
                Some(error_response(xid, -6714, "Not ready"))
            }
            "FetchCurrentNowPlayingInfoEvent" if log.lock().unwrap().silent_now_playing => {
                Some(response(xid, &id, empty))
            }
            "FetchCurrentNowPlayingInfoEvent" if log.lock().unwrap().late_now_playing => {
                let ev = now_playing_event_with(b"not a plist");
                send(&mut s, &mut conn, FrameType::E_OPACK, &ev).await;
                Some(response(xid, &id, empty))
            }
            "FetchCurrentNowPlayingInfoEvent" => {
                let state = if log.lock().unwrap().paused { 2 } else { 1 };
                let ev = now_playing_event("Nocturne", state);
                send(&mut s, &mut conn, FrameType::E_OPACK, &ev).await;
                Some(response(xid, &id, empty))
            }
            "FetchUserAccountsEvent" => Some(user_accounts(&mut s, &mut conn, &log, xid, &id).await),
            "SwitchUserAccountEvent" => {
                let account = msg.field("SwitchAccountID").and_then(Value::as_str);
                log.lock().unwrap().account = account.map(str::to_owned);
                Some(response(xid, &id, empty))
            }
            "FetchLaunchableApplicationsEvent" => Some(response(xid, &id, |e| {
                e.dict(1, |e| {
                    e.str("com.netflix.Netflix").str("Netflix");
                });
            })),
            "_launchApp" => {
                let bundle = msg
                    .field("_bundleID")
                    .or_else(|| msg.field("_urlS"))
                    .and_then(Value::as_str)
                    .unwrap()
                    .to_owned();
                if bundle == "missing" {
                    Some(error_response(xid, -6727, "App not found"))
                } else {
                    session_gone = true;
                    log.lock().unwrap().launched.push(bundle);
                    Some(response(xid, &id, empty))
                }
            }
            "_tiStart" if log.lock().unwrap().no_text_field => Some(response(xid, &id, empty)),
            "_tiStart" => {
                let data = log.lock().unwrap().text_data.clone();
                let archive = data.unwrap_or_else(|| text_field_archive(&text));
                Some(response(xid, &id, |e| {
                    e.dict(1, |e| {
                        e.str("_tiD").data(&archive);
                    });
                }))
            }
            "_tiC" => {
                assert_eq!(int("_tiV"), Some(1));
                let data = msg.field("_tiD").and_then(Value::as_bytes).unwrap();
                apply_text_operation(data, &mut text);
                None
            }
            "_siriStart" | "_siriStop" => {
                // Floats, not integers.
                for key in ["_vtDurMs", "_vtTwoShotSec"] {
                    assert_eq!(msg.field(key), Some(&Value::Float(0.0)), "{key}");
                }
                assert_eq!(msg.value().get("_isVT"), None);
                // A boolean, not an integer.
                let ptt = msg.value().get("_pttEligible").map(|v| {
                    v.as_bool()
                        .unwrap_or_else(|| panic!("_pttEligible is {v:?}"))
                });
                let mut log = log.lock().unwrap();
                log.siri.push(id.trim_start_matches("_siri").to_lowercase());
                log.siri_ptt.push(ptt);
                let answer = if id == "_siriStart" {
                    log.siri_start
                } else if log.siri_stop_error {
                    SiriStartAnswer::Refuse
                } else {
                    SiriStartAnswer::Accept
                };
                match answer {
                    SiriStartAnswer::Accept => Some(response(xid, &id, empty)),
                    SiriStartAnswer::Refuse => Some(error_response(xid, -6705, "Siri failed")),
                    SiriStartAnswer::Silent => None,
                    SiriStartAnswer::RefuseAtKeyUp => {
                        held_start = Some(xid);
                        None
                    }
                }
            }
            "_siA" => {
                let (audio, level) = siri_audio(&msg);
                // A packet of 99 bytes stands for the end of speech.
                let end = audio.starts_with("99");
                let mut log = log.lock().unwrap();
                log.siri.push(audio);
                log.siri_levels.push(level);
                end.then(siri_endpoint_request)
            }
            "" => {
                // The answer to `_siriEndpoint`: the error answer of a request that has no
                // handler.
                assert_eq!(msg.kind(), Some(MessageType::Response));
                assert_eq!(msg.value().get("_i"), None);
                assert_eq!(xid, 2);
                let header = |key: &str| msg.value().get(key);
                assert_eq!(header("_rT"), Some(&Value::Int(0)));
                assert_eq!(header("_ec"), Some(&Value::Int(58_822)));
                assert_eq!(
                    header("_ed").and_then(Value::as_str),
                    Some("RPErrorDomain")
                );
                assert_eq!(header("_em"), None);
                let content = msg.content().and_then(Value::as_dict);
                assert_eq!(content.map(<[_]>::len), Some(0));
                log.lock().unwrap().siri.push("endpoint reply".into());
                None
            }
            // Test only: the device sends `_siriEndpoint` now, as a late one
            // from an earlier session would come.
            "sendSiriEndpoint" => {
                let ev = siri_endpoint_request();
                send(&mut s, &mut conn, FrameType::E_OPACK, &ev).await;
                Some(response(xid, &id, empty))
            }
            // Test only: the device sends `SystemStatus` with the power state
            // in `state`.
            "sendSystemStatus" => {
                let ev = system_status_event(int("state").unwrap());
                send(&mut s, &mut conn, FrameType::E_OPACK, &ev).await;
                Some(response(xid, &id, empty))
            }
            // Test only: the device sends `SiriStatus` with Siri off.
            "turnSiriOff" => {
                let ev = siri_status_event(2);
                send(&mut s, &mut conn, FrameType::E_OPACK, &ev).await;
                Some(response(xid, &id, empty))
            }
            // Test only: the device sends `MediaControlStatus` and `_iMC` with
            // flags 0, as tvOS 27 does when a player closes.
            "closePlayer" => {
                close_player(&mut s, &mut conn).await;
                Some(response(xid, &id, empty))
            }
            "silent" | "filler" => None,
            _ => panic!("unexpected request {id}"),
        };
        if let Some(reply) = reply {
            send(&mut s, &mut conn, FrameType::E_OPACK, &reply).await;
        }
        if let Some(ev) = after_reply {
            let idle = system_status_event(4);
            send(&mut s, &mut conn, FrameType::E_OPACK, &idle).await;
            // No limit: the fake waits until the test sets `send_paused`.
            log.until(|l| l.send_paused).await;
            send(&mut s, &mut conn, FrameType::E_OPACK, &ev).await;
        }
    }
    log.lock().unwrap().client_closed = true;
    // `read_frame` gives `None` also after a read error. Then the probe fails.
    count_close(&mut s, true, &log).await;
}

/// Checks an `_interest` request and returns the `_iMC` event that answers
/// it. `seen` tells whether the session already had one.
fn interest(log: &Watched<Log>, msg: &Message<'_>, seen: &mut bool) -> Vec<u8> {
    let reg = msg.field("_regEvents").and_then(Value::as_array).unwrap();
    let has = |name: &str| reg.iter().any(|v| v.as_str() == Some(name));
    // The first one of a session is from the connect. A later
    // one is from a refresh.
    if *seen {
        assert_eq!(reg.len(), 1);
    } else {
        assert!(has("_siriEndpoint"));
        *seen = true;
    }
    assert!(msg.field("_deregEvents").is_none());
    let flags = {
        let mut log = log.lock().unwrap();
        log.interests += 1;
        log.media_flags.unwrap_or(0x103)
    };
    assert!(has("_iMC"));
    let mut ev = Vec::new();
    Encoder::new(&mut ev).dict(4, |e| {
        e.str("_i").str("_iMC");
        e.str("_x").int(1);
        e.str("_t").int(MessageType::Event as i64);
        e.str("_c").dict(1, |e| {
            e.str("_mcF").int(flags);
        });
    });
    ev
}

/// Sends `MediaControlStatus` and `_iMC` with flags 0.
async fn close_player(s: &mut impl DeviceIo, conn: &mut Connection) {
    for (event, key) in [
        ("MediaControlStatus", "MediaControlFlags"),
        ("_iMC", "_mcF"),
    ] {
        let mut ev = Vec::new();
        Encoder::new(&mut ev).dict(4, |e| {
            e.str("_i").str(event);
            e.str("_x").int(5);
            e.str("_t").int(MessageType::Event as i64);
            e.str("_c").dict(1, |e| {
                e.str(key).int(0);
            });
        });
        send(s, conn, FrameType::E_OPACK, &ev).await;
    }
}

/// Fake device side of pair-verify. Enables encryption on `conn` and returns
/// true when verification succeeds.
async fn device_pair_verify(
    s: &mut impl DeviceIo,
    conn: &mut Connection,
    controller: PairedController,
) -> bool {
    let mut server = PairVerifyServer::new(
        DEVICE_ID,
        &DEVICE_LTSK,
        &controller.id,
        controller.ltpk,
        [0x55; 32],
    );
    while server.shared_secret().is_none() {
        let Some(frame) = read_frame(s, conn).await else {
            return false;
        };
        let tlv = pairing::decode(&frame.payload).unwrap();
        let reply = server.handle(&tlv).unwrap();
        send(s, conn, FrameType::PAIR_VERIFY_NEXT, &pair_reply(&reply)).await;
        // Tag 7 is the HAP error item: verification failed.
        let tlv = ratv_codec::tlv8::Tlv8::decode(&reply).unwrap();
        if tlv.get(0x07).is_some() {
            return false;
        }
    }
    conn.enable_device_encryption(server.shared_secret().unwrap());
    true
}

/// Answer to `_systemInfo`. Logs the IDs of the client.
fn system_info(log: &Watched<Log>, msg: &Message<'_>, xid: u32, id: &str) -> Vec<u8> {
    let text = |k: &str| msg.field(k).and_then(Value::as_str).unwrap().to_owned();
    log.lock().unwrap().system_ids = Some((text("_i"), text("_pubID")));
    let status = if log.lock().unwrap().siri_off { 2 } else { 1 };
    let capability = siri_capability(status);
    response(xid, id, |e| {
        e.dict(1, |e| {
            e.str("_siriInfo").dict(1, |e| {
                e.str("deviceCapabilitiesV2").array(1, |e| {
                    e.data(&capability);
                });
            });
        });
    })
}

/// Handles a `_hidC` key event and returns the answer, if any. Logs the key,
/// a Siri key and a Menu press also with the Siri messages, and can send a
/// `SystemStatus` event first. Sets `after_reply` to the event to send after the answer.
async fn hid_command(
    s: &mut impl DeviceIo,
    conn: &mut Connection,
    log: &Watched<Log>,
    msg: &Message<'_>,
    xid: u32,
    id: &str,
    after_reply: &mut Option<Vec<u8>>,
) -> Option<Vec<u8>> {
    let int = |k: &str| msg.field(k).and_then(Value::as_i64);
    let command = int("_hidC").unwrap();
    let state = int("_hBtS").unwrap();
    let (menu_event, menu_error, menu_paused, hold_menu, siri_key_error, siri_key_silent) = {
        let mut log = log.lock().unwrap();
        log.hid.push((command, state));
        if command == 10 {
            let key = match state {
                0 => "click",
                1 => "down",
                2 => "up",
                _ => panic!("Siri key with _hBtS {state}"),
            };
            log.siri.push(key.into());
        }
        if (command, state) == (5, 1) {
            log.siri.push("menu".into());
        }
        (
            log.menu_event,
            log.menu_error,
            log.menu_paused,
            log.hold_menu,
            log.siri_key_error,
            log.siri_key_silent,
        )
    };
    if command == 10 && siri_key_silent && state != 2 {
        return None;
    }
    if command == 10 && siri_key_error == Some(state) {
        return Some(error_response(xid, -6705, "Siri key failed"));
    }
    let menu_down = command == 5 && int("_hBtS") == Some(1);
    let menu_up = command == 5 && int("_hBtS") == Some(2);
    if menu_down && let Some(state) = menu_event {
        let ev = system_status_event(state);
        send(s, conn, FrameType::E_OPACK, &ev).await;
    }
    if menu_up && menu_paused {
        *after_reply = Some(now_playing_event("Song", 2));
    }
    if command == 5 && hold_menu {
        None
    } else if command == 5 && menu_error {
        Some(error_response(xid, -6705, "Menu failed"))
    } else {
        // Like a real device, no reply when the screensaver starts.
        (command != 11).then(|| response(xid, id, empty))
    }
}

/// Answer to a `_mcc` media command.
fn media_control(log: &Watched<Log>, msg: &Message<'_>, xid: u32, id: &str) -> Vec<u8> {
    match msg.field("_mcc").and_then(Value::as_i64).unwrap() {
        5 => {
            let vol = log.lock().unwrap().reply_volume.unwrap_or(0.25);
            response(xid, id, |e| {
                e.dict(1, |e| {
                    e.str("_vol").float(vol);
                });
            })
        }
        6 => {
            log.lock().unwrap().volume = msg.field("_vol").and_then(Value::as_f64);
            response(xid, id, empty)
        }
        code => {
            log.lock().unwrap().media.push(code);
            response(xid, id, empty)
        }
    }
}

/// Answer to `FetchUserAccountsEvent`. Sends the late events first.
async fn user_accounts(
    s: &mut impl DeviceIo,
    conn: &mut Connection,
    log: &Watched<Log>,
    xid: u32,
    id: &str,
) -> Vec<u8> {
    if log.lock().unwrap().late_screen {
        for guide in [true, false] {
            send(s, conn, FrameType::E_OPACK, &screen_event(guide)).await;
        }
    }
    let late = {
        let log = log.lock().unwrap();
        log.late_now_playing.then_some(log.late_title)
    };
    if let Some(titled) = late {
        let ev = if titled {
            now_playing_event("Nocturne", 1)
        } else {
            empty_now_playing_event()
        };
        send(s, conn, FrameType::E_OPACK, &ev).await;
    }
    response(xid, id, |e| {
        e.dict(2, |e| {
            e.str("acc-1").str("Anna");
            e.str("acc-2").str("Ben");
        });
    })
}

async fn pair() -> (Credentials, PairedController) {
    let (client, device) = tokio::io::duplex(8192);
    let device = tokio::spawn(device_pair_setup(device));
    let prompt = companion::pair_stream(client, &PairOptions::default())
        .await
        .unwrap();
    assert!(format!("{prompt:?}").contains("client_id"));
    let creds = prompt.finish(PIN).await.unwrap();
    let controller = tokio::time::timeout(WAIT_LIMIT, device)
        .await
        .unwrap()
        .unwrap();
    (creds, controller)
}

fn options() -> ClientOptions {
    let mut options = ClientOptions::default();
    // Not reached when the fake answers.
    options.timeout = WAIT_LIMIT;
    options
}

/// Accepts TCP connections and runs a device session on each.
async fn listen(controller: PairedController, log: Arc<Watched<Log>>) -> std::net::SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((tcp, _)) = listener.accept().await {
            tokio::spawn(device_session(tcp, controller.clone(), log.clone()));
        }
    });
    addr
}
