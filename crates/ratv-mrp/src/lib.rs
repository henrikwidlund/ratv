//! Apple Media Remote Protocol (MRP), sans-IO.
//!
//! Every MRP message is a `ProtocolMessage` protobuf with one payload field.
//! Over AirPlay 2 the messages are sent in the data stream, each prefixed
//! with its length as a varint.
//!
//! - [`Envelope`] reads the header fields and keeps the payload encoded.
//! - [`encode`] writes a length-prefixed message; [`try_encode`] does the same with a size limit.
//!   [`Header`] gives the request identifier and the unique identifier; [`UuidText`] formats them
//!   as iOS does.
//! - [`messages`] builds the messages a remote control sends.
//! - [`NowPlayingState`] tracks now playing data and the active player.
//! - [`PlayerPathBytes`] is the encoded path of the active player; [`try_encode_with_path`] appends
//!   it to a command or a queue request.
//! - [`artwork`] reads the image of the current item.
//! - `VoiceEncoder` (feature `opus`) encodes PCM for voice input.
//! - [`Fields`] shows encoded fields as text, for logs.

#![cfg_attr(docsrs, feature(doc_cfg))]

mod artwork;
mod dump;
mod envelope;
mod error;
pub mod hid;
pub mod messages;
mod music_queue;
mod player;
#[cfg(feature = "opus")]
mod voice;
mod volume;

/// Protobuf types generated from the MRP `.proto` files.
#[allow(
    missing_docs,
    unreachable_pub,
    rust_2018_idioms,
    clippy::all,
    clippy::pedantic,
    clippy::nursery,
    rustdoc::all,
    reason = "generated code"
)]
pub mod proto {
    include!("generated.rs");
}

pub use artwork::{Artwork, artwork};
pub use dump::Fields;
pub use envelope::{
    Envelope, Frames, Header, MAX_PLAYER_PATH_LEN, PathPayload, PlayerPathBytes, UuidText, encode,
    encode_type, frames, try_encode, try_encode_with_path,
};
pub use error::Error;
pub use player::{
    ActivePlayer, Chapter, ChapterJump, DEFAULT_PLAYER, LanguageType, MediaSubType, MediaType,
    NowPlaying, NowPlayingState, PlaybackState, PlayerRef, QueueItem, SubtitleState, chapter_index,
    four_cc, language_index, listed, next_chapter_jump, next_chapter_start, position,
    previous_chapter_jump, previous_chapter_start, same_rate, skip_interval, subtitle_state,
};
pub use ratv_codec::time::{cocoa_time, system_time};
#[cfg(feature = "opus")]
pub use voice::VoiceEncoder;
pub use volume::{
    OutputDevice, Volume, VolumeCapabilities, VolumeState, output_device_uid, own_output_uid,
};

/// A message that is sent as a payload field of `ProtocolMessage`.
pub trait Payload: prost::Message + Default {
    /// Field number in `ProtocolMessage`.
    const FIELD: u32;
    /// Value of `ProtocolMessage.type`.
    const TYPE: i32;
}

macro_rules! payload {
    ($ty:ident, $field:literal, $kind:literal) => {
        impl Payload for proto::$ty {
            const FIELD: u32 = $field;
            const TYPE: i32 = $kind;
        }
    };
}

include!("payloads.rs");
