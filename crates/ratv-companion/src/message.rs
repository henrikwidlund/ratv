//! Companion messages.
//!
//! Every message is an OPACK dictionary:
//! `_i` identifier, `_x` transaction id, `_t` [`MessageType`], `_c` content.
//! Requests also have `_btHP`. Responses use the `_x` of their request and have no `_i`.
//! Errors use `_ec`, `_ed` and, in some answers, `_em`.

use std::cmp::Ordering;

use bytes::Bytes;
use ratv_codec::bplist;
use ratv_codec::opack::{self, Encoder, Value};

use crate::Error;

/// Service type used for remote control sessions.
pub const SERVICE_TV_REMOTE: &str = "com.apple.tvremoteservices";

/// Value of the `_t` field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum MessageType {
    /// Event; no response expected.
    Event = 1,
    /// Request; device sends a [`MessageType::Response`].
    Request = 2,
    /// Response to a request.
    Response = 3,
}

/// A message that can be sent to the device.
pub trait Outgoing {
    /// Message identifier (`_i`). Not written for a [`MessageType::Response`].
    const ID: &str;
    /// Message type.
    const TYPE: MessageType = MessageType::Request;
    /// Writes the `_c` value. Must write exactly one value.
    ///
    /// # Panics
    /// [`encode`] panics in debug builds if this and [`header`](Self::header)
    /// do not write `1 + 2 * header_len()` values in total.
    fn content(&self, e: &mut Encoder<'_>);

    /// Number of fields that [`header`](Self::header) writes.
    fn header_len(&self) -> usize {
        0
    }

    /// Writes more fields next to `_x`, `_t`, `_c` and, if written, `_i` and
    /// `_btHP`. They come after `_c`, and after `_btHP` when it is
    /// written.
    /// Must write [`header_len`](Self::header_len) key/value pairs.
    ///
    /// # Panics
    /// See [`content`](Self::content).
    fn header(&self, _e: &mut Encoder<'_>) {}
}

/// Encodes `msg` with transaction id `xid` and appends it to `out`.
///
/// A response gets no `_i`, as the responses of the device have none.
/// A request gets `_btHP` false after `_c`, as the iPhone remote of iOS 27.3.1
/// sends it on a network link. Events and responses get none.
pub fn encode<M: Outgoing>(msg: &M, xid: u32, out: &mut Vec<u8>) {
    let id = !matches!(M::TYPE, MessageType::Response);
    let request = matches!(M::TYPE, MessageType::Request);
    let len = 3 + usize::from(id) + usize::from(request) + msg.header_len();
    Encoder::new(out).dict(len, |e| {
        if id {
            e.str("_i").str(M::ID);
        }
        e.str("_x").int(xid.into());
        e.str("_t").int(M::TYPE as i64);
        e.str("_c");
        msg.content(e);
        if request {
            e.str("_btHP").bool(false);
        }
        msg.header(e);
    });
}

fn empty(e: &mut Encoder<'_>) {
    e.dict(0, |_| {});
}

/// A received message.
#[derive(Debug, Clone, PartialEq)]
pub struct Message<'a>(Value<'a>);

impl<'a> Message<'a> {
    /// Decodes a frame payload.
    pub fn decode(payload: &'a [u8]) -> Result<Self, Error> {
        let value = opack::decode(payload)?;
        if value.as_dict().is_none() {
            return Err(Error::InvalidField("_i"));
        }
        Ok(Self(value))
    }

    /// Message identifier (`_i`).
    #[must_use]
    pub fn id(&self) -> Option<&str> {
        self.0.get("_i").and_then(Value::as_str)
    }

    /// Message type (`_t`).
    #[must_use]
    pub fn kind(&self) -> Option<MessageType> {
        match self.0.get("_t").and_then(Value::as_i64)? {
            1 => Some(MessageType::Event),
            2 => Some(MessageType::Request),
            3 => Some(MessageType::Response),
            _ => None,
        }
    }

    /// Transaction id (`_x`).
    #[must_use]
    pub fn xid(&self) -> Option<u32> {
        self.0
            .get("_x")
            .and_then(Value::as_i64)
            .and_then(|x| u32::try_from(x).ok())
    }

    /// Content (`_c`).
    #[must_use]
    pub fn content(&self) -> Option<&Value<'a>> {
        self.0.get("_c")
    }

    /// Field of the content dictionary.
    #[must_use]
    pub fn field(&self, key: &str) -> Option<&Value<'a>> {
        self.content()?.get(key)
    }

    /// Whole message value.
    #[must_use]
    pub const fn value(&self) -> &Value<'a> {
        &self.0
    }

    /// Returns the device error carried by this message, if any.
    #[must_use]
    pub fn error(&self) -> Option<Error> {
        device_error(&self.0)
    }

    /// Returns `Err` if the message carries a device error.
    pub fn into_result(self) -> Result<Self, Error> {
        self.error().map_or(Ok(self), Err)
    }

    /// Copies borrowed data so the message outlives the payload.
    #[must_use]
    pub fn into_owned(self) -> Message<'static> {
        Message(self.0.into_owned())
    }
}

/// Returns the device error of a dictionary with an integer `_ec` or a
/// string `_em`. The code is 0 without such an `_ec`. The domain (`_ed`) and
/// the message are empty when they are missing or not strings.
pub(crate) fn device_error(value: &Value<'_>) -> Option<Error> {
    let code = value.get("_ec").and_then(Value::as_i64);
    let message = value.get("_em").and_then(Value::as_str);
    if code.is_none() && message.is_none() {
        return None;
    }
    Some(Error::Device {
        code: code.unwrap_or(0),
        domain: value
            .get("_ed")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        message: message.unwrap_or_default().to_owned(),
    })
}

/// Requests device information. Must be sent before [`SessionStart`].
///
/// `_sv` is "715.2" and `_clSrv` is [`SERVICE_TV_REMOTE`], the values of the
/// iPhone remote of iOS 27.3.1.
#[derive(Debug, Clone, Copy)]
pub struct SystemInfo<'a> {
    /// Our display name.
    pub name: &'a str,
    /// Our model, for example `iPhone10,6`.
    pub model: &'a str,
    /// Our pairing identifier. Sent in `_idsID` as text when it is valid
    /// UTF-8, else as data.
    pub client_id: &'a [u8],
    /// Our Bluetooth-style address, `AA:BB:CC:DD:EE:FF`.
    pub rp_id: &'a str,
    /// Our public id, same format as `rp_id`.
    pub pub_id: &'a str,
}

impl Outgoing for SystemInfo<'_> {
    const ID: &str = "_systemInfo";

    fn content(&self, e: &mut Encoder<'_>) {
        e.dict(11, |e| {
            e.str("_bf").int(0);
            e.str("_cf").int(512);
            e.str("_clFl").int(128);
            e.str("_clSrv").str(SERVICE_TV_REMOTE);
            e.str("_i").str(self.rp_id);
            e.str("_idsID");
            match std::str::from_utf8(self.client_id) {
                Ok(text) => e.str(text),
                Err(_) => e.data(self.client_id),
            };
            e.str("_pubID").str(self.pub_id);
            e.str("_sf").int(256);
            e.str("_sv").str("715.2");
            e.str("model").str(self.model);
            e.str("name").str(self.name);
        });
    }
}

/// Starts a remote control session. The response has the device session id in `_sid`.
///
/// The content has `_srvT`, `_sid` and `_btHP` false as a boolean, as
/// rapportd of tvOS 27.3.1 sends it as a client.
#[derive(Debug, Clone, Copy)]
pub struct SessionStart {
    /// Our session id. rapportd takes it from a counter that starts at 1 and
    /// skips 0.
    pub session_id: u32,
}

impl Outgoing for SessionStart {
    const ID: &str = "_sessionStart";

    fn content(&self, e: &mut Encoder<'_>) {
        e.dict(3, |e| {
            e.str("_srvT").str(SERVICE_TV_REMOTE);
            e.str("_sid").int(self.session_id.into());
            e.str("_btHP").bool(false);
        });
    }
}

/// Reads the device session id from a [`SessionStart`] response.
pub fn session_start_response(msg: &Message<'_>) -> Result<u32, Error> {
    msg.field("_sid")
        .and_then(Value::as_i64)
        .and_then(|v| u32::try_from(v).ok())
        .ok_or(Error::InvalidField("_sid"))
}

/// Combined session id: `device << 32 | ours`.
#[must_use]
pub fn combined_session_id(device: u32, ours: u32) -> u64 {
    (u64::from(device) << 32) | u64::from(ours)
}

/// Stops a session.
///
/// The content has `_sid` and `_btHP` as an integer, not as a boolean, and no
/// `_srvT`, as rapportd of tvOS 27.3.1 sends it as a client. The value 0 of
/// `_btHP` is assumed.
#[derive(Debug, Clone, Copy)]
pub struct SessionStop {
    /// Combined session id, see [`combined_session_id`].
    pub session_id: u64,
}

impl Outgoing for SessionStop {
    const ID: &str = "_sessionStop";

    fn content(&self, e: &mut Encoder<'_>) {
        e.dict(2, |e| {
            e.str("_sid").int(self.session_id.cast_signed());
            e.str("_btHP").int(0);
        });
    }
}

/// Registers a TV Remote session. tvOS 26 answers `Fetch*` requests only after it.
#[derive(Debug, Clone, Copy)]
pub struct TvRemoteSessionStart;

impl Outgoing for TvRemoteSessionStart {
    const ID: &str = "TVRCSessionStart";

    fn content(&self, e: &mut Encoder<'_>) {
        e.dict(1, |e| {
            e.str("ProtocolVersionKey").str("1.2");
        });
    }
}

/// Ends the TV Remote session of [`TvRemoteSessionStart`]. The iPhone remote
/// of iOS 27.3.1 sends it first at close. tvOS 27.3 answers it with an empty
/// content.
#[derive(Debug, Clone, Copy)]
pub struct TvRemoteSessionStop;

impl Outgoing for TvRemoteSessionStop {
    const ID: &str = "TVRCSessionStop";

    fn content(&self, e: &mut Encoder<'_>) {
        empty(e);
    }
}

/// HID button.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
#[allow(missing_docs, reason = "each name says what the item is")]
pub enum HidCommand {
    Up = 1,
    Down = 2,
    Left = 3,
    Right = 4,
    Menu = 5,
    Select = 6,
    Home = 7,
    VolumeUp = 8,
    VolumeDown = 9,
    Siri = 10,
    Screensaver = 11,
    Sleep = 12,
    Wake = 13,
    PlayPause = 14,
    /// Apple names this code `PageUp`.
    PageUp = 15,
    /// Apple names this code `PageDown`.
    PageDown = 16,
    Guide = 17,
    /// Apple names this code `Mute`.
    Mute = 18,
    /// Apple names this code `Power`.
    Power = 19,
}

/// Button state for [`Hid`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ButtonState {
    /// Pressed.
    Down = 1,
    /// Released.
    Up = 2,
}

/// Presses or releases a button. A press is `Down` followed by `Up`.
#[derive(Debug, Clone, Copy)]
pub struct Hid {
    /// Button.
    pub command: HidCommand,
    /// New state.
    pub state: ButtonState,
}

impl Outgoing for Hid {
    const ID: &str = "_hidC";

    fn content(&self, e: &mut Encoder<'_>) {
        e.dict(2, |e| {
            e.str("_hBtS").int(self.state as i64);
            e.str("_hidC").int(self.command as i64);
        });
    }
}

/// Clicks a button with one message: `_hidC` with `_hBtS` 0.
///
/// A [`Hid`] press is two messages, `Down` and `Up`, and the sender chooses
/// the time between them. Here the device makes the key down and the key up
/// itself, so no release is sent after it. The iPhone remote sends it for
/// [`HidCommand::Siri`] before it holds that key, and for Mute, Home, the
/// left arrow and `PlayPause` from its player command handler.
#[derive(Debug, Clone, Copy)]
pub struct HidClick {
    /// Button.
    pub command: HidCommand,
}

impl Outgoing for HidClick {
    const ID: &str = "_hidC";

    fn content(&self, e: &mut Encoder<'_>) {
        e.dict(2, |e| {
            e.str("_hBtS").int(0);
            e.str("_hidC").int(self.command as i64);
        });
    }
}

/// Media control command. Sent as is, it is the legacy form (`_mcc`);
/// [`MediaControlCommand`] sends it in the status form.
#[derive(Debug, Clone, Copy, PartialEq)]
#[allow(missing_docs, reason = "each name says what the item is")]
pub enum MediaControl {
    Play,
    Pause,
    NextTrack,
    PreviousTrack,
    /// Response has the volume in `MessageKeyVolume` or `_vol`, see
    /// [`volume_response`].
    GetVolume,
    /// Volume from 0.0 to 1.0. Sent as is: not limited, and NaN and -0.0 are
    /// not changed.
    SetVolume(f64),
    /// Skip by seconds; negative skips backwards.
    SkipBy(f64),
    FastForwardBegin,
    FastForwardEnd,
    RewindBegin,
    RewindEnd,
    GetCaptionSettings,
    /// Sets the caption setting.
    ///
    /// The setting goes in `MediaCaptionSetting` or `_mcs`, as an integer.
    /// The iPhone remote and the library send only
    /// [`CaptionSetting::Toggle`], to a device without the request
    /// [`ToggleCaptions`]. No value was shown to work on a device: tvOS 27.3
    /// answers `Toggle` and does nothing, and the other values were not
    /// sent.
    SetCaptionSettings(CaptionSetting),
}

/// Caption setting of [`MediaControl::SetCaptionSettings`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(missing_docs, reason = "each name says what the item is")]
pub enum CaptionSetting {
    Unknown = 0,
    Auto = 1,
    AlwaysOn = 2,
    ForcedOnly = 3,
    /// Turns captions on when they are off, and off when they are on.
    Toggle = 4,
}

impl MediaControl {
    const fn code(self) -> i64 {
        match self {
            Self::Play => 1,
            Self::Pause => 2,
            Self::NextTrack => 3,
            Self::PreviousTrack => 4,
            Self::GetVolume => 5,
            Self::SetVolume(_) => 6,
            Self::SkipBy(_) => 7,
            Self::FastForwardBegin => 8,
            Self::FastForwardEnd => 9,
            Self::RewindBegin => 10,
            Self::RewindEnd => 11,
            Self::GetCaptionSettings => 12,
            Self::SetCaptionSettings(_) => 13,
        }
    }

    /// The caption setting of command 13.
    const fn caption_setting(self) -> Option<i64> {
        match self {
            Self::SetCaptionSettings(setting) => Some(setting as i64),
            _ => None,
        }
    }
}

impl Outgoing for MediaControl {
    const ID: &str = "_mcc";

    fn content(&self, e: &mut Encoder<'_>) {
        let arg = match *self {
            Self::SetVolume(v) => Some(("_vol", v)),
            Self::SkipBy(s) => Some(("_skpS", s)),
            _ => None,
        };
        let setting = self.caption_setting();
        e.dict(
            1 + usize::from(arg.is_some()) + usize::from(setting.is_some()),
            |e| {
                e.str("_mcc").int(self.code());
                if let Some((k, v)) = arg {
                    e.str(k).float(v);
                }
                if let Some(setting) = setting {
                    e.str("_mcs").int(setting);
                }
            },
        );
    }
}

/// Media control command in the status form (`MediaControlCommand`).
///
/// It has the codes of [`MediaControl`]. The volume goes in
/// `MessageKeyVolume` and the seconds in `MessageKeySkipSeconds`, as 64-bit
/// floats, sent as is. The caption setting goes in `MediaCaptionSetting`, as
/// an integer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MediaControlCommand(pub MediaControl);

impl Outgoing for MediaControlCommand {
    const ID: &str = "MediaControlCommand";

    fn content(&self, e: &mut Encoder<'_>) {
        let arg = match self.0 {
            MediaControl::SetVolume(v) => Some(("MessageKeyVolume", v)),
            MediaControl::SkipBy(s) => Some(("MessageKeySkipSeconds", s)),
            _ => None,
        };
        let setting = self.0.caption_setting();
        e.dict(
            1 + usize::from(arg.is_some()) + usize::from(setting.is_some()),
            |e| {
                e.str(Self::ID).int(self.0.code());
                if let Some((k, v)) = arg {
                    e.str(k).float(v);
                }
                if let Some(setting) = setting {
                    e.str("MediaCaptionSetting").int(setting);
                }
            },
        );
    }
}

/// Request `ToggleCaptions` of the captions button of the iPhone remote.
///
/// `enabled` is the wanted state: it is sent in `CaptionsEnabled` as the
/// string "YES" or "NO". tvOS 27.3 follows the string: a state that is equal
/// to the present one changes nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToggleCaptions {
    /// True turns captions on, false turns them off.
    pub enabled: bool,
}

impl Outgoing for ToggleCaptions {
    const ID: &str = "ToggleCaptions";

    fn content(&self, e: &mut Encoder<'_>) {
        e.dict(1, |e| {
            e.str("CaptionsEnabled")
                .str(if self.enabled { "YES" } else { "NO" });
        });
    }
}

/// Asks for the media control flags (`FetchMediaControlStatus`). See
/// [`media_control_status`].
#[derive(Debug, Clone, Copy)]
pub struct FetchMediaControlStatus;

impl Outgoing for FetchMediaControlStatus {
    const ID: &str = "FetchMediaControlStatus";

    fn content(&self, e: &mut Encoder<'_>) {
        empty(e);
    }
}

/// Reads the media control flags (`MediaControlFlags`), cut to 32 bits.
///
/// They are in the content of an [`event::MEDIA_CONTROL_STATUS`] event and
/// of a [`FetchMediaControlStatus`] response. `None` if the key is missing
/// or is not an integer.
#[must_use]
pub fn media_control_status(msg: &Message<'_>) -> Option<MediaControlFlags> {
    let flags = msg.field("MediaControlFlags").and_then(Value::as_u64)?;
    Some(MediaControlFlags(flags as u32))
}

/// Reads the volume from a [`MediaControl::GetVolume`] response.
///
/// Reads `MessageKeyVolume` if the response has that key, else `_vol`. The
/// device sends 0.0 to 1.0; the value is not limited here. A value that is
/// missing or not finite is an error.
pub fn volume_response(msg: &Message<'_>) -> Result<f64, Error> {
    let (key, value) = msg.field("MessageKeyVolume").map_or_else(
        || ("_vol", msg.field("_vol")),
        |value| ("MessageKeyVolume", Some(value)),
    );
    value
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite())
        .ok_or(Error::InvalidField(key))
}

/// Supported media controls: `_mcF` of the `_iMC` event, or
/// `MediaControlFlags` of the `MediaControlStatus` event and of the
/// [`FetchMediaControlStatus`] response.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MediaControlFlags(pub u32);

#[allow(missing_docs, reason = "each name says what the item is")]
impl MediaControlFlags {
    pub const PLAY: Self = Self(0x0001);
    pub const PAUSE: Self = Self(0x0002);
    pub const NEXT_TRACK: Self = Self(0x0004);
    pub const PREVIOUS_TRACK: Self = Self(0x0008);
    pub const FAST_FORWARD: Self = Self(0x0010);
    pub const REWIND: Self = Self(0x0020);
    pub const VOLUME: Self = Self(0x0100);
    pub const SKIP_FORWARD: Self = Self(0x0200);
    pub const SKIP_BACKWARD: Self = Self(0x0400);

    /// Returns true if all bits in `flags` are set.
    #[must_use]
    pub const fn contains(self, flags: Self) -> bool {
        self.0 & flags.0 == flags.0
    }

    /// Returns true if no flag is set.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }
}

/// All bits of both.
impl std::ops::BitOr for MediaControlFlags {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

/// Launches an app by bundle id or opens a URL, with the legacy request
/// `_launchApp`. [`LaunchAppById`] sends the request `LaunchApp`.
///
/// tvOS 27.3 answers `_launchApp` for a bundle id of no installed app with
/// the error code 4 of `FBSOpenApplicationServiceErrorDomain`.
#[derive(Debug, Clone, Copy)]
pub enum LaunchApp<'a> {
    /// Bundle id, for example `com.netflix.Netflix`.
    BundleId(&'a str),
    /// URL handled by an installed app.
    Url(&'a str),
}

impl Outgoing for LaunchApp<'_> {
    const ID: &str = "_launchApp";

    fn content(&self, e: &mut Encoder<'_>) {
        let (k, v) = match *self {
            Self::BundleId(id) => ("_bundleID", id),
            Self::Url(url) => ("_urlS", url),
        };
        e.dict(1, |e| {
            e.str(k).str(v);
        });
    }
}

/// Launches an app by bundle id with the request `LaunchApp` and the key
/// `BundleIDKey`, as the iPhone remote of iOS 27.3.1 sends it. The enum
/// [`LaunchApp`] sends the legacy request `_launchApp`.
///
/// tvOS 27.3 answers with an empty dictionary, also for a bundle id of no
/// installed app.
#[derive(Debug, Clone, Copy)]
pub struct LaunchAppById<'a>(pub &'a str);

impl Outgoing for LaunchAppById<'_> {
    const ID: &str = "LaunchApp";

    fn content(&self, e: &mut Encoder<'_>) {
        e.dict(1, |e| {
            e.str("BundleIDKey").str(self.0);
        });
    }
}

/// Requests the list of launchable apps. See [`apps_response`].
#[derive(Debug, Clone, Copy)]
pub struct FetchApps;

impl Outgoing for FetchApps {
    const ID: &str = "FetchLaunchableApplicationsEvent";

    fn content(&self, e: &mut Encoder<'_>) {
        empty(e);
    }
}

/// Requests the one app at `index` with its image, type and genre, and the
/// number of apps. See [`app_details_response`].
///
/// It is `FetchLaunchableApplicationsEvent` with the four keys that the
/// iPhone remote of iOS 27.3.1 sends: `IncludeAppMetadataKey` true,
/// `AppRangeStartingIndexKey` (the index as decimal text), `AppRangeCountKey`
/// (here "1") and `UsePNG` true. The count is 1 so that the answer holds one
/// image: tvOS 27.3 answered a count of 16 with a frame of 1.39 MB.
#[derive(Debug, Clone, Copy)]
pub struct FetchAppDetails {
    /// Start index of the range.
    pub index: u32,
}

impl Outgoing for FetchAppDetails {
    const ID: &str = "FetchLaunchableApplicationsEvent";

    fn content(&self, e: &mut Encoder<'_>) {
        let mut digits = [0; 10];
        e.dict(4, |e| {
            e.str("IncludeAppMetadataKey").bool(true);
            e.str("AppRangeStartingIndexKey")
                .str(decimal(self.index, &mut digits));
            e.str("AppRangeCountKey").str("1");
            e.str("UsePNG").bool(true);
        });
    }
}

/// `v` as decimal text, written to the end of `buf`.
fn decimal(mut v: u32, buf: &mut [u8; 10]) -> &str {
    let mut start = buf.len();
    loop {
        start -= 1;
        buf[start] = b"0123456789"[(v % 10) as usize];
        v /= 10;
        if v == 0 {
            break;
        }
    }
    core::str::from_utf8(&buf[start..]).expect("ASCII digits")
}

/// An installed app.
///
/// [`apps_response`] sets only `bundle_id` and `name`.
/// [`app_details_response`] also sets the other fields, as far as the device
/// sent them.
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct App {
    /// Bundle id.
    pub bundle_id: String,
    /// Display name.
    pub name: String,
    /// Image of the app, as the device sent it. tvOS 27.3 sends a PNG app
    /// icon. The format is not checked. `None` when the answer has no image,
    /// an image with no bytes or an image of another type.
    pub image: Option<Bytes>,
    /// Type of the app: a raw number of the device. tvOS 27.3 sent 1 and 2;
    /// their meaning is not known.
    pub app_type: Option<i64>,
    /// Genre of the app: a raw number of the device. tvOS 27.3 sent 0, 3, 9,
    /// 10 and 17; their meaning is not known.
    pub genre: Option<i64>,
}

/// Shows the length of the image, not its bytes.
impl core::fmt::Debug for App {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("App")
            .field("bundle_id", &self.bundle_id)
            .field("name", &self.name)
            .field("image_len", &self.image.as_ref().map(Bytes::len))
            .field("app_type", &self.app_type)
            .field("genre", &self.genre)
            .finish()
    }
}

/// Reads the app list from a [`FetchApps`] response. Each app has `None` in
/// `image`, `app_type` and `genre`: this answer does not hold them.
pub fn apps_response(msg: &Message<'_>) -> Result<Vec<App>, Error> {
    Ok(string_pairs(msg)?
        .map(|(id, name)| App {
            bundle_id: id.to_owned(),
            name: name.to_owned(),
            image: None,
            app_type: None,
            genre: None,
        })
        .collect())
}

/// Answer to [`FetchAppDetails`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct AppDetails {
    /// The app at the index. `None`: the device has no app at this index.
    pub app: Option<App>,
    /// Number of apps of the device.
    pub total: u32,
}

/// Reads a [`FetchAppDetails`] response.
///
/// The layout is the one that tvOS 27.3 sends: `AppInfos`, a dictionary of
/// bundle id to the fields of the app, and `AppCountKey`, the number of apps.
/// An empty `AppInfos` gives `app` `None`. The image is copied and is not
/// checked.
///
/// # Errors
/// The first check that fails gives the error:
/// - [`Error::InvalidField`] with `_c` when the content is not a dictionary.
/// - [`Error::InvalidField`] with `AppInfos` when `AppInfos` is missing or is not a dictionary,
///   when it has more than one entry, when the key of the entry is not text, or when the entry is
///   not a dictionary. A [`FetchApps`] answer fails in this way.
/// - [`Error::InvalidField`] with `LocalizedAppName` when the entry has no text in
///   `LocalizedAppName`.
/// - [`Error::InvalidField`] with `AppCountKey` when `AppCountKey` is missing or is not an integer
///   from 0 to `u32::MAX`.
pub fn app_details_response(msg: &Message<'_>) -> Result<AppDetails, Error> {
    const INFOS: Error = Error::InvalidField("AppInfos");
    let content = msg
        .content()
        .filter(|c| c.as_dict().is_some())
        .ok_or(Error::InvalidField("_c"))?;
    let app = match content
        .get("AppInfos")
        .and_then(Value::as_dict)
        .ok_or(INFOS)?
    {
        [] => None,
        [(id, fields)] => {
            let bundle_id = id.as_str().ok_or(INFOS)?;
            if fields.as_dict().is_none() {
                return Err(INFOS);
            }
            let name = fields
                .get("LocalizedAppName")
                .and_then(Value::as_str)
                .ok_or(Error::InvalidField("LocalizedAppName"))?;
            Some((bundle_id, name, fields))
        }
        _ => return Err(INFOS),
    };
    let total = content
        .get("AppCountKey")
        .and_then(Value::as_i64)
        .and_then(|n| u32::try_from(n).ok())
        .ok_or(Error::InvalidField("AppCountKey"))?;
    let app = app.map(|(bundle_id, name, fields)| App {
        bundle_id: bundle_id.to_owned(),
        name: name.to_owned(),
        image: fields
            .get("ImageKey")
            .and_then(Value::as_bytes)
            .filter(|image| !image.is_empty())
            .map(Bytes::copy_from_slice),
        app_type: fields.get("ApplicationTypeKey").and_then(Value::as_i64),
        genre: fields.get("ApplicationGenreKey").and_then(Value::as_i64),
    });
    Ok(AppDetails { app, total })
}

/// Requests the user accounts. See [`accounts_response`].
#[derive(Debug, Clone, Copy)]
pub struct FetchAccounts;

impl Outgoing for FetchAccounts {
    const ID: &str = "FetchUserAccountsEvent";

    fn content(&self, e: &mut Encoder<'_>) {
        empty(e);
    }
}

/// Switches to the user account with this id.
#[derive(Debug, Clone, Copy)]
pub struct SwitchAccount<'a>(pub &'a str);

impl Outgoing for SwitchAccount<'_> {
    const ID: &str = "SwitchUserAccountEvent";

    fn content(&self, e: &mut Encoder<'_>) {
        e.dict(1, |e| {
            e.str("SwitchAccountID").str(self.0);
        });
    }
}

/// A user account on the device.
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Account {
    /// Id for [`SwitchAccount`].
    pub id: String,
    /// Display name.
    pub name: String,
}

/// Shows lengths only: the fields are personal data.
impl core::fmt::Debug for Account {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Account")
            .field("id_len", &self.id.len())
            .field("name_len", &self.name.len())
            .finish()
    }
}

/// Reads the account list from a [`FetchAccounts`] response.
pub fn accounts_response(msg: &Message<'_>) -> Result<Vec<Account>, Error> {
    Ok(string_pairs(msg)?
        .map(|(id, name)| Account {
            id: id.to_owned(),
            name: name.to_owned(),
        })
        .collect())
}

/// String keys and values of the response content. Other entries are skipped.
fn string_pairs<'m>(
    msg: &'m Message<'_>,
) -> Result<impl Iterator<Item = (&'m str, &'m str)>, Error> {
    let entries = msg
        .content()
        .and_then(Value::as_dict)
        .ok_or(Error::InvalidField("_c"))?;
    Ok(entries
        .iter()
        .filter_map(|(k, v)| Some((k.as_str()?, v.as_str()?))))
}

/// Requests the power state. See [`attention_response`].
#[derive(Debug, Clone, Copy)]
pub struct FetchAttentionState;

impl Outgoing for FetchAttentionState {
    const ID: &str = "FetchAttentionState";

    fn content(&self, e: &mut Encoder<'_>) {
        empty(e);
    }
}

/// Device power/attention state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(missing_docs, reason = "each name says what the item is")]
#[non_exhaustive]
pub enum AttentionState {
    Unknown,
    Asleep,
    Screensaver,
    Awake,
    Idle,
}

impl AttentionState {
    const fn from_code(code: i64) -> Self {
        match code {
            1 => Self::Asleep,
            2 => Self::Screensaver,
            3 => Self::Awake,
            4 => Self::Idle,
            _ => Self::Unknown,
        }
    }

    /// Returns true unless the device is asleep or the state is unknown.
    #[must_use]
    pub const fn is_on(self) -> bool {
        matches!(self, Self::Screensaver | Self::Awake | Self::Idle)
    }
}

/// Reads the state from a [`FetchAttentionState`] response.
pub fn attention_response(msg: &Message<'_>) -> Result<AttentionState, Error> {
    msg.field("state")
        .and_then(Value::as_i64)
        .map(AttentionState::from_code)
        .ok_or(Error::InvalidField("state"))
}

/// Reads from a [`SystemInfo`] response if Siri is on in the device settings.
/// `None` if the response does not say.
#[must_use]
pub fn siri_enabled(msg: &Message<'_>) -> Option<bool> {
    siri_info_enabled(msg.field("_siriInfo")?)
}

/// Reads from a [`SystemInfo`] response if the device has the request
/// [`ToggleCaptions`].
///
/// True if its source version (`_sv`) is "600.20" or later, is missing, or
/// cannot be read.
///
/// The version is split at each `.` and the parts are compared from the left
/// as numbers; a missing part counts as 0. It cannot be read if it is not a
/// string, or if a part is not made of the digits 0 to 9 only or does not fit
/// in 32 bits.
#[must_use]
pub fn has_toggle_captions(msg: &Message<'_>) -> bool {
    /// The first source version with the request: "600.20".
    const FIRST: [u32; 2] = [600, 20];
    let Some(version) = msg.field("_sv").and_then(Value::as_str) else {
        return true;
    };
    let mut order = Ordering::Equal;
    let mut count = 0;
    for part in version.split('.') {
        // `parse` alone would take a `+` sign.
        if !part.bytes().all(|b| b.is_ascii_digit()) {
            return true;
        }
        let Ok(number) = part.parse::<u32>() else {
            return true;
        };
        if order == Ordering::Equal {
            order = number.cmp(FIRST.get(count).unwrap_or(&0));
        }
        count += 1;
    }
    if order == Ordering::Equal && FIRST.iter().skip(count).any(|&part| part > 0) {
        order = Ordering::Less;
    }
    order != Ordering::Less
}

/// Requests the Siri setting. See [`siri_status_enabled`].
#[derive(Debug, Clone, Copy)]
pub struct FetchSiriStatus;

impl Outgoing for FetchSiriStatus {
    const ID: &str = "FetchSiriStatus";

    fn content(&self, e: &mut Encoder<'_>) {
        empty(e);
    }
}

/// Reads from a [`FetchSiriStatus`] response if Siri is on in the device
/// settings.
///
/// Takes the Siri info from the content itself, as in
/// [`event::SIRI_STATUS`], or else from its `_siriInfo` field, as in a
/// [`SystemInfo`] response. `None` if the response does not say.
#[must_use]
pub fn siri_status_enabled(msg: &Message<'_>) -> Option<bool> {
    let content = msg.content()?;
    siri_info_enabled(content).or_else(|| siri_info_enabled(content.get("_siriInfo")?))
}

/// Reads if Siri is on from Siri info, as in `_siriInfo` or [`event::SIRI_STATUS`].
fn siri_info_enabled(info: &Value<'_>) -> Option<bool> {
    info.get("deviceCapabilitiesV2")?
        .as_array()?
        .iter()
        .filter_map(Value::as_bytes)
        .find_map(assistant_enabled)
}

/// Reads `AssistantEnabledCapability` from one archived Siri capability.
fn assistant_enabled(data: &[u8]) -> Option<bool> {
    let archive = bplist::decode(data).ok()?;
    let objects = archive.get("$objects")?.as_array()?;
    let resolve = |v| bplist::resolve(objects, v);
    let root = resolve(archive.get("$top")?.get("root")?)?;
    let backing = resolve(root.get("SVDAssistantEnabledCapabilityBacking")?)?;
    let status = resolve(backing.get("primitivesMap_AssistantEnabledCapability::supportStatus")?)?;
    match status.get("supportStatus")?.as_i64()? {
        1 => Some(true),
        2 => Some(false),
        _ => None,
    }
}

/// Makes the device send [`event::SUPPORTED_ACTIONS`] now. The response is empty.
#[derive(Debug, Clone, Copy)]
pub struct FetchSupportedActions;

impl Outgoing for FetchSupportedActions {
    const ID: &str = "FetchSupportedActionsEvent";

    fn content(&self, e: &mut Encoder<'_>) {
        empty(e);
    }
}

/// Event names for [`Interest`].
#[allow(missing_docs, reason = "each name says what the item is")]
pub mod event {
    pub const MEDIA_CONTROL: &str = "_iMC";
    /// Flags event of the status form, with the flags in the
    /// `MediaControlFlags` key. tvOS 27 sends it after each `_iMC` that
    /// reports a change, with the same flags.
    pub const MEDIA_CONTROL_STATUS: &str = "MediaControlStatus";
    pub const SYSTEM_STATUS: &str = "SystemStatus";
    pub const TV_SYSTEM_STATUS: &str = "TVSystemStatus";
    pub const TEXT_INPUT_STARTED: &str = "_tiStarted";
    pub const TEXT_INPUT_STOPPED: &str = "_tiStopped";
    /// The focused text field changed. Sent with the field in `_tiD`, as
    /// rapportd of tvOS 27.3.1 sends it, see
    /// [`text_input::payload`](crate::text_input::payload).
    pub const TEXT_INPUT_CHANGED: &str = "_tiC";
    /// Sent after `TVRCSessionStart` without registering interest.
    pub const SUPPORTED_ACTIONS: &str = "SupportedActions";
    /// What the device plays, see [`now_playing`](crate::now_playing).
    pub const NOW_PLAYING_INFO: &str = "NowPlayingInfo";
    /// Siri info, as in the `_systemInfo` response. Sent without registering interest.
    pub const SIRI_STATUS: &str = "SiriStatus";
    /// Siri stopped listening. Sent as a request; answer with
    /// [`NoHandlerReply`](super::NoHandlerReply). The iPhone remote does not
    /// register it with [`Interest`](super::Interest).
    pub const SIRI_ENDPOINT: &str = "_siriEndpoint";
}

/// Registers or removes interest in events. This is an event, not a request.
#[derive(Debug, Clone, Copy, Default)]
pub struct Interest<'a> {
    /// Events to receive.
    pub register: &'a [&'a str],
    /// Events to stop receiving.
    pub deregister: &'a [&'a str],
}

impl Outgoing for Interest<'_> {
    const ID: &str = "_interest";
    const TYPE: MessageType = MessageType::Event;

    fn content(&self, e: &mut Encoder<'_>) {
        let lists = [
            ("_regEvents", self.register),
            ("_deregEvents", self.deregister),
        ];
        let count = lists.iter().filter(|(_, l)| !l.is_empty()).count();
        e.dict(count, |e| {
            for (k, list) in lists.into_iter().filter(|(_, l)| !l.is_empty()) {
                e.str(k).array(list.len(), |e| {
                    for name in list {
                        e.str(name);
                    }
                });
            }
        });
    }
}

/// Starts a touch session. Coordinates for [`Touch`] range from 0 to `width`/`height`.
#[derive(Debug, Clone, Copy)]
pub struct TouchStart {
    /// Virtual touch area width.
    pub width: f64,
    /// Virtual touch area height.
    pub height: f64,
}

impl Default for TouchStart {
    fn default() -> Self {
        Self {
            width: 1000.0,
            height: 1000.0,
        }
    }
}

impl Outgoing for TouchStart {
    const ID: &str = "_touchStart";

    fn content(&self, e: &mut Encoder<'_>) {
        e.dict(3, |e| {
            e.str("_height").float(self.height);
            e.str("_tFl").int(0);
            e.str("_width").float(self.width);
        });
    }
}

/// Reads the touch id from a [`TouchStart`] response: `_i` in the content.
/// `None` without a number. tvOS 27.3 sends this `_i`.
#[must_use]
pub fn touch_start_response(msg: &Message<'_>) -> Option<i64> {
    msg.field("_i").and_then(Value::as_i64)
}

/// Ends a touch session.
#[derive(Debug, Clone, Copy)]
pub struct TouchStop {
    /// Touch id from the [`TouchStart`] response, see
    /// [`touch_start_response`]. Sent in `_i` of the content, as the iPhone
    /// remote of iOS 27.3.1 sends it.
    pub id: i64,
}

impl Outgoing for TouchStop {
    const ID: &str = "_touchStop";

    fn content(&self, e: &mut Encoder<'_>) {
        e.dict(1, |e| {
            e.str("_i").int(self.id);
        });
    }
}

/// Phase of a touch event (`_tPh`), with the names and values of Apple.
/// A stroke is `Began`, then `Moved` for each move, then `Ended`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum TouchPhase {
    /// The finger touches the touch area.
    Began = 1,
    /// The finger moved.
    Moved = 2,
    /// The finger is down and did not move. The iPhone remote never sends it.
    Stationary = 3,
    /// The finger is lifted.
    Ended = 4,
    /// The touch is canceled. Apple writes `Cancelled`.
    Canceled = 5,
}

/// A touch event. This is an event, not a request.
#[derive(Debug, Clone, Copy)]
pub struct Touch {
    /// The `_ns` value: a time in nanoseconds. The caller chooses the clock.
    pub timestamp_ns: u64,
    /// Finger index.
    pub finger: u8,
    /// X coordinate. Sent as an integer, like pyatv.
    pub x: u16,
    /// Y coordinate.
    pub y: u16,
    /// Phase.
    pub phase: TouchPhase,
}

impl Outgoing for Touch {
    const ID: &str = "_hidT";
    const TYPE: MessageType = MessageType::Event;

    fn content(&self, e: &mut Encoder<'_>) {
        e.dict(5, |e| {
            e.str("_ns").int(self.timestamp_ns.cast_signed());
            e.str("_tFg").int(self.finger.into());
            e.str("_cx").int(self.x.into());
            e.str("_tPh").int(self.phase as i64);
            e.str("_cy").int(self.y.into());
        });
    }
}

/// Starts the text session. The response has the focused text field, if there is one.
#[derive(Debug, Clone, Copy)]
pub struct TextInputStart;

impl Outgoing for TextInputStart {
    const ID: &str = "_tiStart";

    fn content(&self, e: &mut Encoder<'_>) {
        empty(e);
    }
}

/// Ends the keyboard subscription.
#[derive(Debug, Clone, Copy)]
pub struct TextInputStop;

impl Outgoing for TextInputStop {
    const ID: &str = "_tiStop";

    fn content(&self, e: &mut Encoder<'_>) {
        empty(e);
    }
}

/// Starts Siri, like holding the Siri button. Then send [`SiriAudio`]
/// events and [`SiriStop`]. The response is empty.
#[derive(Debug, Clone, Copy, Default)]
pub struct SiriStart {
    /// Also send `_pttEligible` as boolean true, as tvOS does when it is
    /// the sender. The iPhone does not send it.
    pub ptt_flags: bool,
}

impl Outgoing for SiriStart {
    const ID: &str = "_siriStart";

    fn content(&self, e: &mut Encoder<'_>) {
        siri_content(e);
    }

    fn header_len(&self) -> usize {
        siri_header_len(self.ptt_flags)
    }

    fn header(&self, e: &mut Encoder<'_>) {
        siri_header(self.ptt_flags, e);
    }
}

/// Ends Siri, like releasing the Siri button. Siri then answers.
/// The response is empty.
#[derive(Debug, Clone, Copy, Default)]
pub struct SiriStop {
    /// See [`SiriStart::ptt_flags`].
    pub ptt_flags: bool,
}

impl Outgoing for SiriStop {
    const ID: &str = "_siriStop";

    fn content(&self, e: &mut Encoder<'_>) {
        siri_content(e);
    }

    fn header_len(&self) -> usize {
        siri_header_len(self.ptt_flags)
    }

    fn header(&self, e: &mut Encoder<'_>) {
        siri_header(self.ptt_flags, e);
    }
}

/// Content of [`SiriStart`] and [`SiriStop`]: no voice trigger ("Hey Siri").
fn siri_content(e: &mut Encoder<'_>) {
    e.dict(2, |e| {
        e.str("_vtDurMs").float(0.0);
        e.str("_vtTwoShotSec").float(0.0);
    });
}

const fn siri_header_len(ptt_flags: bool) -> usize {
    if ptt_flags { 1 } else { 0 }
}

/// Push to talk.
fn siri_header(ptt_flags: bool, e: &mut Encoder<'_>) {
    if ptt_flags {
        e.str("_pttEligible").bool(true);
    }
}

/// Opus packets for Siri: 16 kHz, mono, 20 ms each. This is an event.
///
/// The iPhone sends 5 packets (100 ms) in each event, with the level of its
/// microphone for that time.
#[derive(Debug, Clone, Copy)]
pub struct SiriAudio<'a> {
    /// The packets, one after the other.
    pub data: &'a [u8],
    /// Size of each packet in `data`, in order. The sizes add up to `data.len()`.
    pub sizes: &'a [u16],
    /// Level of the audio in the event: linear, 0.0 is silence and 1.0 is
    /// full scale. Sent as a 32-bit float, as is: not limited.
    pub gain: f32,
}

impl Outgoing for SiriAudio<'_> {
    const ID: &str = "_siA";
    const TYPE: MessageType = MessageType::Event;

    fn content(&self, e: &mut Encoder<'_>) {
        debug_assert_eq!(
            self.sizes.iter().map(|&s| usize::from(s)).sum::<usize>(),
            self.data.len()
        );
        e.dict(3, |e| {
            e.int(3).data(self.data);
            // Linear gain.
            e.int(4).float32(self.gain);
            e.int(5).array(self.sizes.len(), |e| {
                let mut offset = 0;
                for &size in self.sizes {
                    e.dict(2, |e| {
                        e.int(1).int(size.into());
                        e.int(2).int(offset);
                    });
                    offset += i64::from(size);
                }
            });
        });
    }
}

/// The error answer to a request that has no handler, for example
/// [`Event::SiriEndpoint`]. Answers every request of the device that has no
/// handler. Use the xid of the request.
///
/// The answer has `_ec` 58822 (-6714 as an unsigned 16-bit value), `_ed`
/// `RPErrorDomain`, `_rT` 0 and an empty content, and no `_em`, as tvOS 27.3
/// answers an unknown request. rapportd of tvOS 27.3.1 sends this answer as a
/// client, with the time in ms in `_rT`.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoHandlerReply;

impl Outgoing for NoHandlerReply {
    /// Not written: a response has no `_i`.
    const ID: &str = "";
    const TYPE: MessageType = MessageType::Response;

    fn content(&self, e: &mut Encoder<'_>) {
        empty(e);
    }

    fn header_len(&self) -> usize {
        3
    }

    fn header(&self, e: &mut Encoder<'_>) {
        e.str("_rT").int(0);
        e.str("_ec").int(58_822);
        e.str("_ed").str("RPErrorDomain");
    }
}

/// Known events from the device.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum Event {
    /// Media controls that the now playing app supports. Read from `_mcF`
    /// of an `_iMC` event or from `MediaControlFlags` of a
    /// `MediaControlStatus` event. `_iMC` is sent on a change,
    /// and also after each interest registration that includes it, even
    /// without a change.
    MediaControl(MediaControlFlags),
    /// Power state changed.
    SystemStatus(AttentionState),
    /// A text field got focus.
    TextInputStarted,
    /// Text field lost focus.
    TextInputStopped,
    /// The focused text field changed (`_tiC` event of tvOS 27.3.1 with a
    /// `_tiD`). The event carries no text.
    TextInputChanged,
    /// The screen in front changed, for example to the Home Screen or to a video player.
    /// Not sent for pause or for moving in menus. Does not tell which app is in front.
    ScreenChanged {
        /// True if the Guide button does something on the new screen.
        guide_supported: bool,
    },
    /// Siri was turned on or off, or the user account changed.
    SiriStatus {
        /// True if Siri is on in the device settings.
        enabled: bool,
    },
    /// Siri stopped listening. Sent as a request; answer with
    /// [`NoHandlerReply`]. The iPhone remote has no handler for it and
    /// keeps sending audio until the release.
    SiriEndpoint,
}

impl Event {
    /// Parses a known event. Returns `None` for other messages.
    ///
    /// Both `_iMC` and `MediaControlStatus` give [`Event::MediaControl`],
    /// with flags 0 when the flags key is missing. A device that sends both
    /// for one change gives two values; the caller picks the form to read.
    #[must_use]
    pub fn parse(msg: &Message<'_>) -> Option<Self> {
        if msg.kind() == Some(MessageType::Request) && msg.id() == Some(event::SIRI_ENDPOINT) {
            return Some(Self::SiriEndpoint);
        }
        if msg.kind() != Some(MessageType::Event) {
            return None;
        }
        match msg.id()? {
            event::MEDIA_CONTROL => {
                let flags = msg.field("_mcF").and_then(Value::as_u64).unwrap_or(0);
                Some(Self::MediaControl(MediaControlFlags(flags as u32)))
            }
            event::MEDIA_CONTROL_STATUS => Some(Self::MediaControl(
                media_control_status(msg).unwrap_or_default(),
            )),
            event::SYSTEM_STATUS | event::TV_SYSTEM_STATUS => Some(Self::SystemStatus(
                AttentionState::from_code(msg.field("state").and_then(Value::as_i64).unwrap_or(0)),
            )),
            event::SIRI_STATUS => Some(Self::SiriStatus {
                enabled: siri_info_enabled(msg.content()?)?,
            }),
            event::TEXT_INPUT_STARTED => Some(Self::TextInputStarted),
            event::TEXT_INPUT_STOPPED => Some(Self::TextInputStopped),
            event::TEXT_INPUT_CHANGED => msg
                .field("_tiD")
                .and_then(Value::as_bytes)
                .map(|_| Self::TextInputChanged),
            event::SUPPORTED_ACTIONS => Some(Self::ScreenChanged {
                guide_supported: msg
                    .field("GuideSupportedKey")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            }),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roundtrip<M: Outgoing>(msg: &M) -> Message<'static> {
        let mut out = Vec::new();
        encode(msg, 7, &mut out);
        let m = Message::decode(&out).unwrap().into_owned();
        assert_eq!(m.id(), Some(M::ID));
        assert_eq!(m.xid(), Some(7));
        assert_eq!(m.kind(), Some(M::TYPE));
        m
    }

    fn int(m: &Message<'_>, k: &str) -> Option<i64> {
        m.field(k).and_then(Value::as_i64)
    }

    fn float(m: &Message<'_>, k: &str) -> Option<f64> {
        m.field(k).and_then(Value::as_f64)
    }

    fn string<'m>(m: &'m Message<'_>, k: &str) -> Option<&'m str> {
        m.field(k).and_then(Value::as_str)
    }

    /// Place of the first `part` in `raw`.
    fn find(raw: &[u8], part: &[u8]) -> Option<usize> {
        raw.windows(part.len()).position(|w| w == part)
    }

    /// Number of bytes `byte` in `raw`.
    fn count(raw: &[u8], byte: u8) -> usize {
        raw.iter().map(|&b| usize::from(b == byte)).sum()
    }

    /// Keys of the message, in order.
    fn keys(m: &Message<'_>) -> Vec<String> {
        m.value()
            .as_dict()
            .unwrap()
            .iter()
            .map(|(k, _)| k.as_str().unwrap().to_owned())
            .collect()
    }

    #[test]
    fn system_info() {
        let info = |client_id| SystemInfo {
            name: "BunATV Remote",
            model: "iPhone10,6",
            client_id,
            rp_id: "E1:48:1F:71:F7:8E",
            pub_id: "02:E3:A0:D9:D3:40",
        };
        let m = roundtrip(&info(b"4874b16b-4b77-4998-b9d5-091ef8cf486a"));
        assert_eq!(int(&m, "_cf"), Some(512));
        assert_eq!(string(&m, "_i"), Some("E1:48:1F:71:F7:8E"));
        assert_eq!(
            m.field("_idsID"),
            Some(&Value::Str("4874b16b-4b77-4998-b9d5-091ef8cf486a".into()))
        );
        assert_eq!(string(&m, "_sv"), Some("715.2"));
        assert_eq!(string(&m, "_clSrv"), Some("com.apple.tvremoteservices"));
        assert_eq!(string(&m, "name"), Some("BunATV Remote"));
        assert_eq!(
            m.content().and_then(Value::as_dict).map(<[_]>::len),
            Some(11)
        );
        // Not valid UTF-8: sent as data.
        let m = roundtrip(&info(&[0x34, 0xFF, 0xFE]));
        assert_eq!(
            m.field("_idsID"),
            Some(&Value::Data((&[0x34, 0xFF, 0xFE][..]).into()))
        );
        assert_eq!(string(&m, "_sv"), Some("715.2"));
    }

    #[test]
    fn bthp_on_requests_only() {
        // A request: `_btHP` false after `_c`.
        let mut raw = Vec::new();
        encode(&TvRemoteSessionStop, 7, &mut raw);
        let mut expected = vec![0xE5, 0x42, b'_', b'i', 0x4F];
        expected.extend_from_slice(b"TVRCSessionStop");
        expected.extend_from_slice(&[0x42, b'_', b'x', 0x0F]);
        expected.extend_from_slice(&[0x42, b'_', b't', 0x0A]);
        expected.extend_from_slice(&[0x42, b'_', b'c', 0xE0]);
        expected.extend_from_slice(&[0x45, b'_', b'b', b't', b'H', b'P', 0x02]);
        assert_eq!(raw, expected);
        // A request with header fields: they come after `_btHP`.
        let m = roundtrip(&SiriStart { ptt_flags: true });
        assert_eq!(keys(&m), ["_i", "_x", "_t", "_c", "_btHP", "_pttEligible"]);
        assert_eq!(m.value().get("_btHP"), Some(&Value::Bool(false)));
        // An event and a response: no `_btHP`.
        let m = roundtrip(&Touch {
            timestamp_ns: 5,
            finger: 1,
            x: 10,
            y: 20,
            phase: TouchPhase::Began,
        });
        assert_eq!(keys(&m), ["_i", "_x", "_t", "_c"]);
        let mut raw = Vec::new();
        encode(&NoHandlerReply, 9, &mut raw);
        let m = Message::decode(&raw).unwrap();
        assert_eq!(keys(&m), ["_x", "_t", "_c", "_rT", "_ec", "_ed"]);
    }

    #[test]
    fn siri_messages() {
        for m in [
            roundtrip(&SiriStart::default()),
            roundtrip(&SiriStop::default()),
        ] {
            assert_eq!(m.field("_vtDurMs"), Some(&Value::Float(0.0)));
            assert_eq!(m.field("_vtTwoShotSec"), Some(&Value::Float(0.0)));
            assert_eq!(m.value().get("_isVT"), None);
            assert_eq!(m.value().get("_pttEligible"), None);
        }
        // The decoder gives one float type for both sizes, so the size is
        // checked in the bytes: one 64-bit float 0.0 for `_vtDurMs`, and a
        // reference to it for `_vtTwoShotSec`.
        let mut raw = Vec::new();
        encode(&SiriStart::default(), 7, &mut raw);
        let zero = [0x36, 0, 0, 0, 0, 0, 0, 0, 0];
        let at = find(&raw, b"_vtDurMs").unwrap() + "_vtDurMs".len();
        assert_eq!(raw[at..at + 9], zero);
        assert_eq!(raw.windows(9).filter(|w| *w == zero).count(), 1);
        assert_eq!(count(&raw, 0x36), 1);
        let at = find(&raw, b"_vtTwoShotSec").unwrap() + "_vtTwoShotSec".len();
        // `_i`, `_siriStart`, `_x`, `_t`, `_c` and `_vtDurMs` are the objects
        // 0 to 5, so the float is object 6.
        assert_eq!(raw[at], 0xA6);
        let flags = |m: Message<'static>| {
            let v = m.value();
            (v.get("_isVT").cloned(), v.get("_pttEligible").cloned())
        };
        assert_eq!(
            flags(roundtrip(&SiriStart { ptt_flags: true })),
            (None, Some(Value::Bool(true)))
        );
        assert_eq!(
            flags(roundtrip(&SiriStop { ptt_flags: true })),
            (None, Some(Value::Bool(true)))
        );
        let audio = SiriAudio {
            data: &[1, 2, 3, 4, 5],
            sizes: &[3, 2],
            gain: 0.25,
        };
        // The level is a 32-bit float, and the only float in the message.
        let mut raw = Vec::new();
        encode(&audio, 7, &mut raw);
        assert!(find(&raw, &[0x0C, 0x35, 0x00, 0x00, 0x80, 0x3E]).is_some());
        assert_eq!(count(&raw, 0x36), 0);
        let m = roundtrip(&audio);
        // Integer keys, as the iPhone sends them.
        let field = |v: &Value<'static>, k: i64| {
            v.as_dict()
                .and_then(|d| d.iter().find(|(key, _)| key.as_i64() == Some(k)))
                .map(|(_, v)| v.clone())
        };
        let c = m.content().unwrap();
        assert_eq!(
            field(c, 3).and_then(|v| v.as_bytes().map(<[u8]>::to_vec)),
            Some(vec![1, 2, 3, 4, 5])
        );
        assert_eq!(field(c, 4), Some(Value::Float(0.25)));
        let packets = field(c, 5).unwrap();
        let packets: Vec<(i64, i64)> = packets
            .as_array()
            .unwrap()
            .iter()
            .map(|p| {
                let get = |k| field(p, k).and_then(|v| v.as_i64()).unwrap();
                (get(1), get(2))
            })
            .collect();
        assert_eq!(packets, [(3, 0), (2, 3)]);
    }

    #[test]
    fn tv_remote_session_start() {
        let m = roundtrip(&TvRemoteSessionStart);
        assert_eq!(string(&m, "ProtocolVersionKey"), Some("1.2"));
        let m = roundtrip(&TvRemoteSessionStop);
        assert_eq!(m.content().and_then(Value::as_dict), Some(&[][..]));
    }

    #[test]
    fn session_messages() {
        let m = roundtrip(&SessionStart {
            session_id: 0xDEAD_BEEF,
        });
        assert_eq!(int(&m, "_sid"), Some(0xDEAD_BEEF));
        assert_eq!(string(&m, "_srvT"), Some(SERVICE_TV_REMOTE));
        // A boolean in the content of the start.
        assert_eq!(m.field("_btHP"), Some(&Value::Bool(false)));
        assert_eq!(
            m.content().and_then(Value::as_dict).map(<[_]>::len),
            Some(3)
        );
        assert_eq!(session_start_response(&m).unwrap(), 0xDEAD_BEEF);
        let sid = combined_session_id(1, 2);
        assert_eq!(sid, 0x1_0000_0002);
        let m = roundtrip(&SessionStop {
            session_id: u64::MAX,
        });
        assert_eq!(m.field("_sid").and_then(Value::as_u64), Some(u64::MAX));
        // An integer in the content of the stop, and no service type.
        assert_eq!(m.field("_btHP"), Some(&Value::Int(0)));
        assert_eq!(m.field("_srvT"), None);
        assert_eq!(
            m.content().and_then(Value::as_dict).map(<[_]>::len),
            Some(2)
        );
        assert!(session_start_response(&m).is_err());
    }

    #[test]
    fn hid_command_codes() {
        let codes = [
            (HidCommand::Up, 1),
            (HidCommand::Down, 2),
            (HidCommand::Left, 3),
            (HidCommand::Right, 4),
            (HidCommand::Menu, 5),
            (HidCommand::Select, 6),
            (HidCommand::Home, 7),
            (HidCommand::VolumeUp, 8),
            (HidCommand::VolumeDown, 9),
            (HidCommand::Siri, 10),
            (HidCommand::Screensaver, 11),
            (HidCommand::Sleep, 12),
            (HidCommand::Wake, 13),
            (HidCommand::PlayPause, 14),
            (HidCommand::PageUp, 15),
            (HidCommand::PageDown, 16),
            (HidCommand::Guide, 17),
            (HidCommand::Mute, 18),
            (HidCommand::Power, 19),
        ];
        for (command, code) in codes {
            assert_eq!(command as u8, code, "{command:?}");
        }
    }

    #[test]
    fn hid() {
        let m = roundtrip(&Hid {
            command: HidCommand::Select,
            state: ButtonState::Down,
        });
        assert_eq!(int(&m, "_hidC"), Some(6));
        assert_eq!(int(&m, "_hBtS"), Some(1));
        let m = roundtrip(&HidClick {
            command: HidCommand::Siri,
        });
        assert_eq!(int(&m, "_hidC"), Some(10));
        assert_eq!(int(&m, "_hBtS"), Some(0));
        assert_eq!(
            m.content().and_then(Value::as_dict).map(<[_]>::len),
            Some(2)
        );
    }

    #[test]
    fn media_control() {
        let all = [
            MediaControl::Play,
            MediaControl::Pause,
            MediaControl::NextTrack,
            MediaControl::PreviousTrack,
            MediaControl::GetVolume,
            MediaControl::SetVolume(0.5),
            MediaControl::SkipBy(-10.0),
            MediaControl::FastForwardBegin,
            MediaControl::FastForwardEnd,
            MediaControl::RewindBegin,
            MediaControl::RewindEnd,
            MediaControl::GetCaptionSettings,
        ];
        for (code, cmd) in (1..).zip(all.iter()) {
            let m = roundtrip(cmd);
            assert_eq!(m.id(), Some("_mcc"));
            assert_eq!(int(&m, "_mcc"), Some(code));
            assert_eq!(int(&m, "MediaControlCommand"), None);

            let m = roundtrip(&MediaControlCommand(*cmd));
            assert_eq!(m.id(), Some("MediaControlCommand"));
            assert_eq!(int(&m, "MediaControlCommand"), Some(code));
            assert_eq!(int(&m, "_mcc"), None);
            // Only the commands 6 and 7 have a value key.
            let keys = 1 + usize::from(matches!(code, 6 | 7));
            assert_eq!(
                m.content().and_then(Value::as_dict).map(<[_]>::len),
                Some(keys)
            );
        }
        let m = roundtrip(&MediaControl::SetVolume(0.5));
        assert!((volume_response(&m).unwrap() - 0.5).abs() < f64::EPSILON);
        assert_eq!(
            float(&roundtrip(&MediaControl::SkipBy(-10.0)), "_skpS"),
            Some(-10.0)
        );
        assert!(volume_response(&roundtrip(&MediaControl::Play)).is_err());
    }

    #[test]
    fn caption_setting_command() {
        let all = [
            CaptionSetting::Unknown,
            CaptionSetting::Auto,
            CaptionSetting::AlwaysOn,
            CaptionSetting::ForcedOnly,
            CaptionSetting::Toggle,
        ];
        let keys = |m: &Message<'_>| m.content().and_then(Value::as_dict).map(<[_]>::len);
        for (number, setting) in (0..).zip(all) {
            let command = MediaControl::SetCaptionSettings(setting);
            let m = roundtrip(&command);
            assert_eq!(int(&m, "_mcc"), Some(13));
            assert_eq!(m.field("_mcs"), Some(&Value::Int(number)));
            assert_eq!(m.field("MediaCaptionSetting"), None);
            assert_eq!(keys(&m), Some(2));

            let m = roundtrip(&MediaControlCommand(command));
            assert_eq!(int(&m, "MediaControlCommand"), Some(13));
            assert_eq!(m.field("MediaCaptionSetting"), Some(&Value::Int(number)));
            assert_eq!(m.field("_mcs"), None);
            assert_eq!(keys(&m), Some(2));
        }
        // A command without a setting has no setting key.
        let m = roundtrip(&MediaControl::GetCaptionSettings);
        assert_eq!((m.field("_mcs"), keys(&m)), (None, Some(1)));
        let m = roundtrip(&MediaControlCommand(MediaControl::GetCaptionSettings));
        assert_eq!((m.field("MediaCaptionSetting"), keys(&m)), (None, Some(1)));
    }

    #[test]
    fn toggle_captions() {
        for (enabled, text) in [(true, "YES"), (false, "NO")] {
            let m = roundtrip(&ToggleCaptions { enabled });
            assert_eq!(
                m.content().and_then(Value::as_dict).map(<[_]>::len),
                Some(1)
            );
            assert_eq!(m.field("CaptionsEnabled"), Some(&Value::Str(text.into())));
        }
    }

    /// A `_systemInfo` answer with the one field `_sv`.
    fn source_version_response(version: &Value<'_>) -> Message<'static> {
        let mut out = Vec::new();
        Encoder::new(&mut out).dict(2, |e| {
            e.str("_t").int(3);
            e.str("_c").dict(1, |e| {
                e.str("_sv").value(version);
            });
        });
        Message::decode(&out).unwrap().into_owned()
    }

    #[test]
    fn has_toggle_captions_by_source_version() {
        let cases = [
            ("715.2", true),
            ("600.20", true),
            ("600.20.1", true),
            ("600.20.0", true),
            ("601", true),
            ("600.3", false),
            ("600", false),
            ("600.19.9", false),
            ("550.1", false),
            ("599.99", false),
            ("0600.020", true),
            // Values that cannot be read.
            ("", true),
            (".", true),
            ("600.", true),
            ("abc", true),
            ("600.x", true),
            // A bad part after a part that would decide.
            ("550.x", true),
            ("+600.20", true),
            ("550.+1", true),
            ("-1.0", true),
            ("550. 1", true),
            // Does not fit in 32 bits.
            ("550.4294967296", true),
            ("4294967296.0", true),
            ("550.4294967295", false),
        ];
        for (version, has) in cases {
            let m = source_version_response(&Value::Str(version.into()));
            assert_eq!(has_toggle_captions(&m), has, "{version:?}");
        }
        // Not a string.
        assert!(has_toggle_captions(&source_version_response(&Value::Int(
            550
        ))));
        // No `_sv`, and no content.
        assert!(has_toggle_captions(&system_info_response(&[])));
        let mut out = Vec::new();
        Encoder::new(&mut out).dict(1, |e| {
            e.str("_t").int(3);
        });
        assert!(has_toggle_captions(&Message::decode(&out).unwrap()));
    }

    #[test]
    fn media_control_command_values() {
        /// The encoded command, and where the 64-bit float `v` starts in it.
        fn encoded(cmd: MediaControl, v: f64) -> (Message<'static>, Option<usize>) {
            let mut out = Vec::new();
            encode(&MediaControlCommand(cmd), 7, &mut out);
            let mut float = vec![0x36];
            float.extend_from_slice(&v.to_le_bytes());
            let at = find(&out, &float);
            (Message::decode(&out).unwrap().into_owned(), at)
        }

        let (m, at) = encoded(MediaControl::SkipBy(-10.0), -10.0);
        assert_eq!(float(&m, "MessageKeySkipSeconds"), Some(-10.0));
        assert!(at.is_some());
        assert_eq!(float(&m, "_skpS"), None);
        assert_eq!(float(&m, "MessageKeyVolume"), None);

        let (m, at) = encoded(MediaControl::SetVolume(0.5), 0.5);
        assert_eq!(float(&m, "MessageKeyVolume"), Some(0.5));
        assert!(at.is_some());
        assert_eq!(float(&m, "_vol"), None);
        assert_eq!(float(&m, "MessageKeySkipSeconds"), None);

        // Sent as is.
        let (m, at) = encoded(MediaControl::SetVolume(2.0), 2.0);
        assert_eq!(float(&m, "MessageKeyVolume"), Some(2.0));
        assert!(at.is_some());
    }

    /// Message of type `ty` with `content` as its `_c`, or without `_c`.
    fn with_content(ty: i64, content: Option<&dyn Fn(&mut Encoder<'_>)>) -> Message<'static> {
        let mut out = Vec::new();
        Encoder::new(&mut out).dict(2 + usize::from(content.is_some()), |e| {
            e.str("_i").str(event::MEDIA_CONTROL_STATUS);
            e.str("_t").int(ty);
            if let Some(content) = content {
                e.str("_c");
                content(e);
            }
        });
        Message::decode(&out).unwrap().into_owned()
    }

    #[test]
    fn media_control_status_flags() {
        let flags = |ty, v: i64| {
            with_content(
                ty,
                Some(&|e| {
                    e.dict(1, |e| {
                        e.str("MediaControlFlags").int(v);
                    });
                }),
            )
        };
        // An event and an answer.
        for ty in [1, 3] {
            assert_eq!(
                media_control_status(&flags(ty, 0x103)),
                Some(MediaControlFlags(0x103))
            );
        }
        // Cut to 32 bits.
        assert_eq!(
            media_control_status(&flags(3, 0x1_0000_0003)),
            Some(MediaControlFlags(3))
        );
        let no_flags = with_content(3, Some(&|e| empty(e)));
        assert_eq!(media_control_status(&no_flags), None);
        assert_eq!(media_control_status(&with_content(3, None)), None);
        let text = with_content(
            3,
            Some(&|e| {
                e.dict(1, |e| {
                    e.str("MediaControlFlags").str("259");
                });
            }),
        );
        assert_eq!(media_control_status(&text), None);
        // Flags under the key of the legacy event are not read.
        let legacy = with_content(
            1,
            Some(&|e| {
                e.dict(1, |e| {
                    e.str("_mcF").int(0x103);
                });
            }),
        );
        assert_eq!(media_control_status(&legacy), None);
        assert_eq!(
            roundtrip(&FetchMediaControlStatus)
                .content()
                .and_then(Value::as_dict)
                .map(<[_]>::len),
            Some(0)
        );
    }

    /// A `MediaControlStatus` event is parsed as the flags of the status
    /// form, with flags 0 when the key is missing or is not an integer.
    #[test]
    fn media_control_status_event_is_parsed() {
        let event = with_content(
            1,
            Some(&|e| {
                e.dict(1, |e| {
                    e.str("MediaControlFlags").int(0x103);
                });
            }),
        );
        assert_eq!(event.kind(), Some(MessageType::Event));
        assert_eq!(
            Event::parse(&event),
            Some(Event::MediaControl(MediaControlFlags(0x103)))
        );
        let no_flags = Some(Event::MediaControl(MediaControlFlags(0)));
        assert_eq!(
            Event::parse(&with_content(1, Some(&|e| empty(e)))),
            no_flags
        );
        assert_eq!(Event::parse(&with_content(1, None)), no_flags);
        let text = with_content(
            1,
            Some(&|e| {
                e.dict(1, |e| {
                    e.str("MediaControlFlags").str("259");
                });
            }),
        );
        assert_eq!(Event::parse(&text), no_flags);
        // The flags of the legacy key are not read from this event.
        let legacy = with_content(
            1,
            Some(&|e| {
                e.dict(1, |e| {
                    e.str("_mcF").int(0x103);
                });
            }),
        );
        assert_eq!(Event::parse(&legacy), no_flags);
        // A response with the same name is no event.
        let response = with_content(
            3,
            Some(&|e| {
                e.dict(1, |e| {
                    e.str("MediaControlFlags").int(0x103);
                });
            }),
        );
        assert_eq!(Event::parse(&response), None);
    }

    #[test]
    fn volume_keys() {
        /// Answer with the given volume keys.
        fn reply(keys: &[(&str, f64)], first_as_f32: bool) -> Message<'static> {
            with_content(
                3,
                Some(&|e| {
                    e.dict(keys.len(), |e| {
                        for (i, (k, v)) in keys.iter().enumerate() {
                            if first_as_f32 && i == 0 {
                                #[allow(
                                    clippy::cast_possible_truncation,
                                    reason = "the test sends this value as `f32`"
                                )]
                                e.str(k).float32(*v as f32);
                            } else {
                                e.str(k).float(*v);
                            }
                        }
                    });
                }),
            )
        }
        let read = |keys: &[(&str, f64)]| volume_response(&reply(keys, false));

        assert_eq!(read(&[("MessageKeyVolume", 0.5)]).unwrap(), 0.5);
        assert_eq!(read(&[("_vol", 0.25)]).unwrap(), 0.25);
        // The form that the device sends.
        let short = reply(&[("MessageKeyVolume", 0.5)], true);
        assert_eq!(volume_response(&short).unwrap(), 0.5);
        // `MessageKeyVolume` wins, in both orders.
        let both = [("MessageKeyVolume", 0.5), ("_vol", 0.25)];
        assert_eq!(read(&both).unwrap(), 0.5);
        let both = [("_vol", 0.25), ("MessageKeyVolume", 0.5)];
        assert_eq!(read(&both).unwrap(), 0.5);
        // `_vol` is not tried when `MessageKeyVolume` is there.
        let bad = read(&[("MessageKeyVolume", f64::NAN), ("_vol", 0.25)]);
        assert_eq!(bad, Err(Error::InvalidField("MessageKeyVolume")));
        // Not limited.
        assert_eq!(read(&[("MessageKeyVolume", 1.5)]).unwrap(), 1.5);
        assert_eq!(read(&[]), Err(Error::InvalidField("_vol")));
        let bad = read(&[("_vol", f64::NAN)]);
        assert_eq!(bad, Err(Error::InvalidField("_vol")));
    }

    #[test]
    fn launch_and_apps() {
        let m = roundtrip(&LaunchApp::BundleId("com.netflix.Netflix"));
        assert_eq!(string(&m, "_bundleID"), Some("com.netflix.Netflix"));
        let m = roundtrip(&LaunchApp::Url("https://example.com"));
        assert_eq!(string(&m, "_urlS"), Some("https://example.com"));
        roundtrip(&FetchApps);

        let mut out = Vec::new();
        Encoder::new(&mut out).dict(3, |e| {
            e.str("_i").str(FetchApps::ID);
            e.str("_t").int(3);
            e.str("_c").dict(2, |e| {
                e.str("com.apple.TVMusic").str("Music");
                e.str("com.netflix.Netflix").str("Netflix");
            });
        });
        let apps = apps_response(&Message::decode(&out).unwrap()).unwrap();
        assert_eq!(apps.len(), 2);
        assert_eq!(
            apps[1],
            App {
                bundle_id: "com.netflix.Netflix".into(),
                name: "Netflix".into(),
                image: None,
                app_type: None,
                genre: None,
            }
        );
        assert!(format!("{:?}", apps[1]).contains("image_len: None"));
        assert_eq!(apps_response(&roundtrip(&TouchStop { id: 3 })).unwrap(), []);
    }

    #[test]
    fn launch_app_by_id() {
        let m = roundtrip(&LaunchAppById("com.netflix.Netflix"));
        assert_eq!(m.id(), Some("LaunchApp"));
        assert_eq!(string(&m, "BundleIDKey"), Some("com.netflix.Netflix"));
        assert_eq!(m.content().unwrap().as_dict().unwrap().len(), 1);
        // An empty bundle id is written as given.
        let m = roundtrip(&LaunchAppById(""));
        assert_eq!(string(&m, "BundleIDKey"), Some(""));
    }

    #[test]
    fn fetch_app_details() {
        for (index, text) in [(0, "0"), (27, "27"), (u32::MAX, "4294967295")] {
            let m = roundtrip(&FetchAppDetails { index });
            assert_eq!(m.id(), Some("FetchLaunchableApplicationsEvent"));
            assert_eq!(m.content().unwrap().as_dict().unwrap().len(), 4);
            assert_eq!(m.field("IncludeAppMetadataKey"), Some(&Value::Bool(true)));
            assert_eq!(string(&m, "AppRangeStartingIndexKey"), Some(text));
            assert_eq!(string(&m, "AppRangeCountKey"), Some("1"));
            assert_eq!(m.field("UsePNG"), Some(&Value::Bool(true)));
        }
    }

    #[test]
    fn app_debug_shows_the_image_length() {
        let app = App {
            bundle_id: "com.example.app".into(),
            name: "Example".into(),
            image: Some(Bytes::from(vec![7; 5000])),
            app_type: Some(2),
            genre: Some(17),
        };
        assert_eq!(
            format!("{app:?}"),
            "App { bundle_id: \"com.example.app\", name: \"Example\", image_len: Some(5000), \
             app_type: Some(2), genre: Some(17) }"
        );
    }

    /// Reads a response whose `_c` is what `content` writes.
    fn details(content: impl FnOnce(&mut Encoder<'_>)) -> Result<AppDetails, Error> {
        let mut out = Vec::new();
        Encoder::new(&mut out).dict(2, |e| {
            e.str("_t").int(3);
            content(e.str("_c"));
        });
        app_details_response(&Message::decode(&out).unwrap())
    }

    /// Reads an answer with `AppCountKey` 27 and the one app
    /// `com.example.app`, whose `len` fields `fields` writes.
    fn one_app(len: usize, fields: impl FnOnce(&mut Encoder<'_>)) -> Result<AppDetails, Error> {
        details(|e| {
            e.dict(2, |e| {
                e.str("AppInfos").dict(1, |e| {
                    e.str("com.example.app").dict(len, fields);
                });
                e.str("AppCountKey").int(27);
            });
        })
    }

    /// The app of an answer that has one.
    fn app(details: Result<AppDetails, Error>) -> App {
        let details = details.unwrap();
        assert_eq!(details.total, 27);
        details.app.unwrap()
    }

    #[test]
    fn app_details_full_entry() {
        // Not a PNG image: the bytes come back as they are.
        let image: Vec<u8> = (0..5000).map(|i| u8::try_from(i % 251).unwrap()).collect();
        let app = app(one_app(4, |e| {
            e.str("LocalizedAppName").str("Example");
            e.str("ApplicationGenreKey").int(17);
            e.str("ApplicationTypeKey").int(2);
            e.str("ImageKey").data(&image);
        }));
        assert_eq!(
            app,
            App {
                bundle_id: "com.example.app".into(),
                name: "Example".into(),
                image: Some(Bytes::from(image)),
                app_type: Some(2),
                genre: Some(17),
            }
        );
    }

    #[test]
    fn app_details_past_the_end() {
        let details = details(|e| {
            e.dict(2, |e| {
                e.str("AppInfos").dict(0, |_| {});
                e.str("AppCountKey").int(27);
            });
        })
        .unwrap();
        assert_eq!(details.app, None);
        assert_eq!(details.total, 27);
    }

    #[test]
    fn app_details_optional_fields() {
        let name_only = App {
            bundle_id: "com.example.app".into(),
            name: "Example".into(),
            image: None,
            app_type: None,
            genre: None,
        };
        let read = app(one_app(1, |e| {
            e.str("LocalizedAppName").str("Example");
        }));
        assert_eq!(read, name_only);
        // An image with no bytes.
        let read = app(one_app(2, |e| {
            e.str("LocalizedAppName").str("Example");
            e.str("ImageKey").data(&[]);
        }));
        assert_eq!(read, name_only);
        // An image, a type and a genre that are text.
        for key in ["ImageKey", "ApplicationTypeKey", "ApplicationGenreKey"] {
            let read = app(one_app(2, |e| {
                e.str("LocalizedAppName").str("Example");
                e.str(key).str("2");
            }));
            assert_eq!(read, name_only, "{key}");
        }
    }

    #[test]
    fn app_details_keeps_empty_texts_and_skips_other_keys() {
        let details = details(|e| {
            e.dict(3, |e| {
                e.str("Other").int(1);
                e.str("AppInfos").dict(1, |e| {
                    e.str("").dict(3, |e| {
                        e.str("Other").str("x");
                        e.str("LocalizedAppName").str("");
                        e.str("ApplicationTypeKey").int(1);
                    });
                });
                e.str("AppCountKey").int(1);
            });
        })
        .unwrap();
        assert_eq!(details.total, 1);
        let app = details.app.unwrap();
        assert_eq!((app.bundle_id.as_str(), app.name.as_str()), ("", ""));
        assert_eq!((app.image, app.app_type, app.genre), (None, Some(1), None));
    }

    #[test]
    fn app_details_without_content() {
        let no_content = Error::InvalidField("_c");
        let read = details(|e| {
            e.str("text");
        });
        assert_eq!(read, Err(no_content.clone()));
        let mut out = Vec::new();
        Encoder::new(&mut out).dict(1, |e| {
            e.str("_t").int(3);
        });
        let msg = Message::decode(&out).unwrap();
        assert_eq!(app_details_response(&msg), Err(no_content));
    }

    #[test]
    fn app_details_bad_app_infos() {
        let infos = Err(Error::InvalidField("AppInfos"));
        // No `AppInfos`.
        let read = details(|e| {
            e.dict(1, |e| {
                e.str("AppCountKey").int(27);
            });
        });
        assert_eq!(read, infos);
        // The answer to `FetchApps`. It has neither key, and `AppInfos` is
        // checked first.
        let read = details(|e| {
            e.dict(1, |e| {
                e.str("com.example.app").str("Example");
            });
        });
        assert_eq!(read, infos);
        // `AppInfos` as text, with and without `AppCountKey`.
        let read = details(|e| {
            e.dict(2, |e| {
                e.str("AppInfos").str("x");
                e.str("AppCountKey").int(27);
            });
        });
        assert_eq!(read, infos);
        let read = details(|e| {
            e.dict(1, |e| {
                e.str("AppInfos").str("x");
            });
        });
        assert_eq!(read, infos);
        // Two entries.
        let read = details(|e| {
            e.dict(2, |e| {
                e.str("AppInfos").dict(2, |e| {
                    for id in ["com.example.a", "com.example.b"] {
                        e.str(id).dict(1, |e| {
                            e.str("LocalizedAppName").str("Example");
                        });
                    }
                });
                e.str("AppCountKey").int(27);
            });
        });
        assert_eq!(read, infos);
        // A key that is a number.
        let read = details(|e| {
            e.dict(2, |e| {
                e.str("AppInfos").dict(1, |e| {
                    e.int(5).dict(1, |e| {
                        e.str("LocalizedAppName").str("Example");
                    });
                });
                e.str("AppCountKey").int(27);
            });
        });
        assert_eq!(read, infos);
        // An entry that is text.
        let read = details(|e| {
            e.dict(2, |e| {
                e.str("AppInfos").dict(1, |e| {
                    e.str("com.example.app").str("Example");
                });
                e.str("AppCountKey").int(27);
            });
        });
        assert_eq!(read, infos);
    }

    #[test]
    fn app_details_bad_name() {
        let name = Err(Error::InvalidField("LocalizedAppName"));
        let read = one_app(1, |e| {
            e.str("ApplicationTypeKey").int(2);
        });
        assert_eq!(read, name);
        let read = one_app(1, |e| {
            e.str("LocalizedAppName").int(5);
        });
        assert_eq!(read, name);
        // The name is checked before `AppCountKey`.
        let read = details(|e| {
            e.dict(1, |e| {
                e.str("AppInfos").dict(1, |e| {
                    e.str("com.example.app").dict(0, |_| {});
                });
            });
        });
        assert_eq!(read, name);
    }

    #[test]
    fn app_details_count() {
        /// Reads an answer with one app and what `count` writes after `AppInfos`.
        fn read(len: usize, count: impl FnOnce(&mut Encoder<'_>)) -> Result<AppDetails, Error> {
            details(|e| {
                e.dict(len, |e| {
                    e.str("AppInfos").dict(1, |e| {
                        e.str("com.example.app").dict(1, |e| {
                            e.str("LocalizedAppName").str("Example");
                        });
                    });
                    count(e);
                });
            })
        }
        let bad = Err(Error::InvalidField("AppCountKey"));
        assert_eq!(read(1, |_| {}), bad);
        let text = read(2, |e| {
            e.str("AppCountKey").str("27");
        });
        assert_eq!(text, bad);
        for count in [-1, 4_294_967_296] {
            let read = read(2, |e| {
                e.str("AppCountKey").int(count);
            });
            assert_eq!(read, bad);
        }
        for (count, total) in [(0, 0), (4_294_967_295, u32::MAX)] {
            let details = read(2, |e| {
                e.str("AppCountKey").int(count);
            })
            .unwrap();
            assert_eq!(details.total, total);
            assert_eq!(details.app.unwrap().name, "Example");
        }
    }

    #[test]
    fn volume_must_be_finite() {
        let reply = |v: f64| {
            let mut out = Vec::new();
            Encoder::new(&mut out).dict(3, |e| {
                e.str("_i").str("_mcc");
                e.str("_t").int(3);
                e.str("_c").dict(1, |e| {
                    e.str("_vol").float(v);
                });
            });
            out
        };
        let ok = reply(0.5);
        assert_eq!(
            volume_response(&Message::decode(&ok).unwrap()).unwrap(),
            0.5
        );
        for v in [f64::NAN, f64::INFINITY] {
            let bad = reply(v);
            assert!(volume_response(&Message::decode(&bad).unwrap()).is_err());
        }
    }

    #[test]
    fn accounts() {
        roundtrip(&FetchAccounts);
        let m = roundtrip(&SwitchAccount("acc-2"));
        assert_eq!(string(&m, "SwitchAccountID"), Some("acc-2"));

        let mut out = Vec::new();
        Encoder::new(&mut out).dict(3, |e| {
            e.str("_i").str(FetchAccounts::ID);
            e.str("_t").int(3);
            e.str("_c").dict(2, |e| {
                e.str("acc-1").str("Anna");
                e.str("acc-2").str("Ben");
            });
        });
        let accounts = accounts_response(&Message::decode(&out).unwrap()).unwrap();
        assert_eq!(
            accounts[1],
            Account {
                id: "acc-2".into(),
                name: "Ben".into()
            }
        );
    }

    /// Siri capability archive as the device sends it.
    fn siri_capability(status: i64) -> Vec<u8> {
        use bplist::Value as P;
        let dict = |entries: Vec<(&'static str, P<'static>)>| -> P<'static> {
            P::Dict(entries.into_iter().map(|(k, v)| (k.into(), v)).collect())
        };
        dict(vec![
            ("$archiver", P::String("NSKeyedArchiver".into())),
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

    fn system_info_response(capabilities: &[&[u8]]) -> Message<'static> {
        let mut out = Vec::new();
        Encoder::new(&mut out).dict(2, |e| {
            e.str("_t").int(3);
            e.str("_c").dict(1, |e| {
                e.str("_siriInfo").dict(1, |e| {
                    e.str("deviceCapabilitiesV2")
                        .array(capabilities.len(), |e| {
                            for c in capabilities {
                                e.data(c);
                            }
                        });
                });
            });
        });
        Message::decode(&out).unwrap().into_owned()
    }

    #[test]
    fn siri_status() {
        let on = siri_capability(1);
        let off = siri_capability(2);
        assert_eq!(
            siri_enabled(&system_info_response(&[b"x", &on])),
            Some(true)
        );
        assert_eq!(siri_enabled(&system_info_response(&[&off])), Some(false));
        assert_eq!(
            siri_enabled(&system_info_response(&[&siri_capability(0)])),
            None
        );
        assert_eq!(siri_enabled(&system_info_response(&[])), None);
        assert_eq!(siri_enabled(&roundtrip(&FetchSupportedActions)), None);

        let raw = event("SiriStatus", |e| {
            e.dict(1, |e| {
                e.str("deviceCapabilitiesV2").array(1, |e| {
                    e.data(&off);
                });
            });
        });
        assert_eq!(
            Event::parse(&Message::decode(&raw).unwrap()),
            Some(Event::SiriStatus { enabled: false })
        );
        let raw = event("SiriStatus", empty);
        assert_eq!(Event::parse(&Message::decode(&raw).unwrap()), None);
    }

    #[test]
    fn fetch_siri_status() {
        let m = roundtrip(&FetchSiriStatus);
        assert_eq!(
            m.content().and_then(Value::as_dict).map(<[_]>::len),
            Some(0)
        );
        // No Siri info.
        assert_eq!(siri_status_enabled(&m), None);

        let on = siri_capability(1);
        let off = siri_capability(2);
        // The Siri info in a `_siriInfo` field.
        assert_eq!(
            siri_status_enabled(&system_info_response(&[&on])),
            Some(true)
        );
        assert_eq!(
            siri_status_enabled(&system_info_response(&[&off])),
            Some(false)
        );
        // The Siri info as the content.
        let content = |capability: &[u8]| {
            let raw = event("FetchSiriStatus", |e| {
                e.dict(1, |e| {
                    e.str("deviceCapabilitiesV2").array(1, |e| {
                        e.data(capability);
                    });
                });
            });
            Message::decode(&raw).unwrap().into_owned()
        };
        assert_eq!(siri_status_enabled(&content(&on)), Some(true));
        assert_eq!(siri_status_enabled(&content(&off)), Some(false));
        // Cannot be read: a capability that is no archive, a `_siriInfo`
        // that is no dictionary, and no content.
        assert_eq!(siri_status_enabled(&content(b"x")), None);
        let raw = event("FetchSiriStatus", |e| {
            e.dict(1, |e| {
                e.str("_siriInfo").int(1);
            });
        });
        assert_eq!(siri_status_enabled(&Message::decode(&raw).unwrap()), None);
        let mut raw = Vec::new();
        Encoder::new(&mut raw).dict(1, |e| {
            e.str("_t").int(3);
        });
        assert_eq!(siri_status_enabled(&Message::decode(&raw).unwrap()), None);
    }

    #[test]
    fn attention() {
        roundtrip(&FetchAttentionState);
        for (code, state) in [
            (0, AttentionState::Unknown),
            (1, AttentionState::Asleep),
            (2, AttentionState::Screensaver),
            (3, AttentionState::Awake),
            (4, AttentionState::Idle),
        ] {
            let mut out = Vec::new();
            Encoder::new(&mut out).dict(2, |e| {
                e.str("_t").int(3);
                e.str("_c").dict(1, |e| {
                    e.str("state").int(code);
                });
            });
            assert_eq!(
                attention_response(&Message::decode(&out).unwrap()).unwrap(),
                state
            );
            assert_eq!(state.is_on(), code >= 2);
        }
        assert!(attention_response(&roundtrip(&FetchAttentionState)).is_err());
    }

    #[test]
    fn interest() {
        let m = roundtrip(&Interest {
            register: &[event::MEDIA_CONTROL, event::SYSTEM_STATUS],
            deregister: &[],
        });
        let reg = m.field("_regEvents").and_then(Value::as_array).unwrap();
        assert_eq!(reg.len(), 2);
        assert!(m.field("_deregEvents").is_none());
        let m = roundtrip(&Interest::default());
        assert_eq!(
            m.content().and_then(Value::as_dict).map(<[_]>::len),
            Some(0)
        );
    }

    #[test]
    fn touch() {
        let m = roundtrip(&TouchStart::default());
        assert_eq!(float(&m, "_width"), Some(1000.0));
        let m = roundtrip(&Touch {
            timestamp_ns: 5,
            finger: 1,
            x: 10,
            y: 20,
            phase: TouchPhase::Ended,
        });
        assert_eq!(int(&m, "_tPh"), Some(4));
        assert_eq!(int(&m, "_cy"), Some(20));
        for (phase, value) in [
            (TouchPhase::Began, 1),
            (TouchPhase::Moved, 2),
            (TouchPhase::Stationary, 3),
            (TouchPhase::Ended, 4),
            (TouchPhase::Canceled, 5),
        ] {
            let m = roundtrip(&Touch {
                timestamp_ns: 5,
                finger: 1,
                x: 10,
                y: 20,
                phase,
            });
            assert_eq!(int(&m, "_tPh"), Some(value));
        }
        roundtrip(&TextInputStart);
        roundtrip(&TextInputStop);
    }

    #[test]
    fn touch_id() {
        let m = roundtrip(&TouchStop { id: 42 });
        assert_eq!(int(&m, "_i"), Some(42));
        assert_eq!(
            m.content().and_then(Value::as_dict).map(<[_]>::len),
            Some(1)
        );
        // The touch id is in the content, not in the message identifier.
        let answer = |content: Option<fn(&mut Encoder<'_>)>| {
            let mut raw = Vec::new();
            Encoder::new(&mut raw).dict(2 + usize::from(content.is_some()), |e| {
                e.str("_x").int(7);
                e.str("_t").int(3);
                if let Some(content) = content {
                    e.str("_c");
                    content(e);
                }
            });
            Message::decode(&raw).unwrap().into_owned()
        };
        let with_id = answer(Some(|e| {
            e.dict(1, |e| {
                e.str("_i").int(-5);
            });
        }));
        assert_eq!(touch_start_response(&with_id), Some(-5));
        assert_eq!(touch_start_response(&answer(Some(empty))), None);
        let text_id = answer(Some(|e| {
            e.dict(1, |e| {
                e.str("_i").str("5");
            });
        }));
        assert_eq!(touch_start_response(&text_id), None);
        assert_eq!(touch_start_response(&answer(None)), None);
        // A request with `_i` as its identifier has no touch id.
        assert_eq!(
            touch_start_response(&roundtrip(&TouchStart::default())),
            None
        );
    }

    fn event(id: &str, content: impl FnOnce(&mut Encoder<'_>)) -> Vec<u8> {
        let mut out = Vec::new();
        Encoder::new(&mut out).dict(3, |e| {
            e.str("_i").str(id);
            e.str("_t").int(1);
            e.str("_c");
            content(e);
        });
        out
    }

    #[test]
    fn events() {
        let raw = event("_iMC", |e| {
            e.dict(1, |e| {
                e.str("_mcF").int(0x103);
            });
        });
        let Some(Event::MediaControl(flags)) = Event::parse(&Message::decode(&raw).unwrap()) else {
            panic!("expected media control event");
        };
        assert!(flags.contains(MediaControlFlags::PLAY | MediaControlFlags::VOLUME));
        assert!(!flags.contains(MediaControlFlags::REWIND));
        assert!(!flags.contains(MediaControlFlags::PLAY | MediaControlFlags::REWIND));
        assert!(flags.contains(MediaControlFlags(0)));
        let all = [
            (MediaControlFlags::PLAY, 0x0001),
            (MediaControlFlags::PAUSE, 0x0002),
            (MediaControlFlags::NEXT_TRACK, 0x0004),
            (MediaControlFlags::PREVIOUS_TRACK, 0x0008),
            (MediaControlFlags::FAST_FORWARD, 0x0010),
            (MediaControlFlags::REWIND, 0x0020),
            (MediaControlFlags::VOLUME, 0x0100),
            (MediaControlFlags::SKIP_FORWARD, 0x0200),
            (MediaControlFlags::SKIP_BACKWARD, 0x0400),
        ];
        for (flag, bits) in all {
            assert_eq!(flag, MediaControlFlags(bits));
        }
        assert_eq!(
            MediaControlFlags::PLAY | MediaControlFlags::VOLUME,
            MediaControlFlags(0x0101)
        );
        assert!(!flags.is_empty());
        assert!(MediaControlFlags(0).is_empty());
        assert!(MediaControlFlags::default().is_empty());

        let raw = event("TVSystemStatus", |e| {
            e.dict(1, |e| {
                e.str("state").int(1);
            });
        });
        assert_eq!(
            Event::parse(&Message::decode(&raw).unwrap()),
            Some(Event::SystemStatus(AttentionState::Asleep))
        );
        let raw = event("_tiStarted", empty);
        assert_eq!(
            Event::parse(&Message::decode(&raw).unwrap()),
            Some(Event::TextInputStarted)
        );
        let raw = event("_tiStopped", empty);
        assert_eq!(
            Event::parse(&Message::decode(&raw).unwrap()),
            Some(Event::TextInputStopped)
        );
        // A text change of the device is an event only with a `_tiD` of the
        // data type, whatever the data and the version are.
        for version in [1, 2] {
            let raw = event(event::TEXT_INPUT_CHANGED, |e| {
                e.dict(2, |e| {
                    e.str("_tiV").int(version);
                    e.str("_tiD").data(b"x");
                });
            });
            let parsed = Event::parse(&Message::decode(&raw).unwrap());
            assert_eq!(parsed, Some(Event::TextInputChanged));
            assert_eq!(format!("{:?}", parsed.unwrap()), "TextInputChanged");
        }
        let raw = event(event::TEXT_INPUT_CHANGED, empty);
        assert_eq!(Event::parse(&Message::decode(&raw).unwrap()), None);
        let raw = event(event::TEXT_INPUT_CHANGED, |e| {
            e.dict(2, |e| {
                e.str("_tiV").int(1);
                e.str("_tiD").str("x");
            });
        });
        assert_eq!(Event::parse(&Message::decode(&raw).unwrap()), None);
        let raw = event("_siriEndpoint", empty);
        assert_eq!(Event::parse(&Message::decode(&raw).unwrap()), None);
        let mut raw = Vec::new();
        Encoder::new(&mut raw).dict(4, |e| {
            e.str("_i").str("_siriEndpoint");
            e.str("_x").int(5);
            e.str("_t").int(MessageType::Request as i64);
            e.str("_c").dict(0, |_| {});
        });
        assert_eq!(
            Event::parse(&Message::decode(&raw).unwrap()),
            Some(Event::SiriEndpoint)
        );
        let raw = event("SupportedActions", |e| {
            e.dict(1, |e| {
                e.str("GuideSupportedKey").bool(false);
            });
        });
        assert_eq!(
            Event::parse(&Message::decode(&raw).unwrap()),
            Some(Event::ScreenChanged {
                guide_supported: false
            })
        );
        let raw = event("other", empty);
        assert_eq!(Event::parse(&Message::decode(&raw).unwrap()), None);
        // Requests are not events.
        assert_eq!(Event::parse(&roundtrip(&TouchStop { id: 3 })), None);
    }

    #[test]
    fn no_handler_reply() {
        let mut raw = Vec::new();
        encode(&NoHandlerReply, 9, &mut raw);
        let reply = Message::decode(&raw).unwrap();
        assert_eq!(reply.kind(), Some(MessageType::Response));
        assert_eq!((reply.xid(), reply.id()), (Some(9), None));
        // The error of a request without a handler.
        assert_eq!(reply.value().get("_rT"), Some(&Value::Int(0)));
        assert_eq!(reply.value().get("_ec"), Some(&Value::Int(58_822)));
        assert_eq!(
            reply.value().get("_ed"),
            Some(&Value::Str("RPErrorDomain".into()))
        );
        assert_eq!(reply.value().get("_em"), None);
        assert_eq!(reply.value().get("_i"), None);
        assert_eq!(reply.value().get("_btHP"), None);
        assert_eq!(reply.content().and_then(Value::as_dict), Some(&[][..]));
        assert_eq!(
            reply.error(),
            Some(Error::Device {
                code: 58_822,
                domain: "RPErrorDomain".into(),
                message: String::new(),
            })
        );
    }

    #[test]
    fn errors() {
        let mut out = Vec::new();
        Encoder::new(&mut out).dict(4, |e| {
            e.str("_x").int(1);
            e.str("_ec").int(-6714);
            e.str("_ed").str("RPErrorDomain");
            e.str("_em").str("Not supported");
        });
        let m = Message::decode(&out).unwrap();
        assert_eq!(m.kind(), None);
        assert_eq!(
            m.clone().into_result().unwrap_err(),
            Error::Device {
                code: -6714,
                domain: "RPErrorDomain".into(),
                message: "Not supported".into()
            }
        );
        assert!(m.value().get("_ec").is_some());
        assert!(roundtrip(&TouchStop { id: 3 }).into_result().is_ok());
        assert!(matches!(
            Message::decode(&[0x09]),
            Err(Error::InvalidField("_i"))
        ));
    }

    #[test]
    fn account_debug_shows_lengths_only() {
        let account = Account {
            id: "id-123".into(),
            name: "Jane Doe".into(),
        };
        let text = format!("{account:?}");
        assert_eq!(text, "Account { id_len: 6, name_len: 8 }");
    }
}
