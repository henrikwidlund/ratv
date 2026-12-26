//! Companion protocol client: remote buttons, media control, volume, apps, power, text input and
//! Siri.
//!
//! Connect to the port of the `_companion-link._tcp` service.

mod client;
mod io;
mod pairing;
mod siri;

pub use crate::touch::SwipeDirection;
pub use crate::{ClientOptions, MacAddress, PairOptions};
pub use client::{ButtonHold, Client, TextField};
pub use pairing::{PinPrompt, pair, pair_stream};
/// OPACK, for own messages: [`Outgoing::content`] writes with
/// [`opack::Encoder`], and [`Message::field`] returns an [`opack::Value`].
pub use ratv_codec::opack;
/// Apple time, for `elapsed_timestamp` and `position` of [`NowPlaying`].
pub use ratv_codec::time::{cocoa_time, system_time};
pub use ratv_companion::message::{
    Account, App, AppDetails, AttentionState, ButtonState, CaptionSetting, Event, HidCommand,
    MediaControl, MediaControlFlags, Message, MessageType, Outgoing, TouchPhase,
};
pub use ratv_companion::now_playing::{NowPlaying, PlaybackState};
pub use siri::{Siri, SiriOptions};
