use std::time::SystemTime;

use prost::Message as _;
use ratv_codec::bplist;
use ratv_codec::time::cocoa_time;

use crate::proto::{
    self, Command, CommandInfo, ContentItem, ContentItemMetadata, LanguageOption, NowPlayingClient,
    NowPlayingInfo, NowPlayingPlayer, PlaybackQueue, PlayerPath, RemoveClientMessage,
    RemovePlayerMessage, SetDefaultSupportedCommandsMessage, SetNowPlayingClientMessage,
    SetNowPlayingPlayerMessage, SetStateMessage, UpdateClientMessage, UpdateContentItemMessage,
    UpdatePlayerMessage,
};
use crate::{Envelope, Error};

/// Player used when a message has no player.
pub const DEFAULT_PLAYER: &str = "MediaRemote-DefaultPlayer";

/// Largest kept client or player message, in bytes after encoding. A larger
/// one is cut, see [`NowPlayingState::active_player`].
const MAX_KEPT_LEN: usize = 4096;

/// Playback state.
pub type PlaybackState = proto::playback_state::Enum;

/// Language tag of automatic subtitles.
const AUTO_LANGUAGE: &str = "__AUTO__";
/// Seconds of [`skip_interval`] if the app gives no usable interval.
const DEFAULT_SKIP_INTERVAL: f64 = 10.0;
/// Highest rate in [`NowPlaying::playback_speeds`]. Higher rates are fast forward speeds,
/// and so is 2.0 if the app lists no normal speed other than 1.0.
const MAX_PLAYBACK_SPEED: f32 = 2.0;

impl LanguageOption {
    /// True for an automatic option (tag `__AUTO__`). The device shows
    /// automatic subtitles only when needed, for example when the audio is
    /// not in the device language. On tvOS 27.2 the Apple TV app reports it
    /// as the current subtitle option of a new item, but does not list it and
    /// refuses it in a command to turn it on.
    #[must_use]
    pub fn is_auto(&self) -> bool {
        self.language_tag() == AUTO_LANGUAGE
    }
}

/// Audio or video.
pub type MediaType = proto::content_item_metadata::MediaType;

/// Kind of audio or video, for example music or podcast.
pub type MediaSubType = proto::content_item_metadata::MediaSubType;

/// Audio (`Audible`) or subtitle (`Legible`) language.
pub type LanguageType = proto::language_option::Type;

/// How to go to another chapter, see [`NowPlaying::next_chapter_jump`] and
/// [`NowPlaying::previous_chapter_jump`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ChapterJump {
    /// Send the chapter command. The app supports it.
    Command,
    /// Seek to this position in seconds.
    Seek(f64),
}

/// A chapter of the current item.
#[derive(Debug, Clone, PartialEq, Default)]
#[non_exhaustive]
pub struct Chapter {
    /// Title.
    pub title: Option<String>,
    /// Start in seconds.
    pub start: Option<f64>,
    /// Length in seconds, never below 0. If the app does not send it, or
    /// sends a value that is not finite or below 0, computed from the next
    /// start, or for the last chapter from the item length when it is above
    /// 0. `None` if that end is earlier than the start.
    pub duration: Option<f64>,
}

/// Subtitle setting, see [`NowPlaying::subtitle_state`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SubtitleState {
    /// No subtitles.
    Off,
    /// Automatic subtitles, see [`LanguageOption::is_auto`].
    Auto,
    /// The subtitle at this index in [`NowPlaying::subtitle_languages`].
    Track(usize),
}

/// A player of an app, see
/// [`NowPlayingState::player_without_item`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct PlayerRef<'a> {
    /// Bundle id of the app.
    pub bundle_id: &'a str,
    /// Player id.
    pub player_id: &'a str,
}

/// The active player of the active app, as the device named it.
/// Only [`NowPlayingState::active_player`] makes this value.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct ActivePlayer<'a> {
    /// Client message of the app.
    pub client: &'a NowPlayingClient,
    /// Player message. `None` if the device named no player.
    pub player: Option<&'a NowPlayingPlayer>,
}

/// An item in the playback queue.
#[derive(Debug, Clone, PartialEq, Default)]
#[non_exhaustive]
pub struct QueueItem {
    /// Item id.
    pub id: Option<String>,
    /// Title.
    pub title: Option<String>,
    /// Artist.
    pub artist: Option<String>,
    /// Length in seconds. Can be below 0 if the app sends it.
    pub duration: Option<f64>,
}

/// Snapshot of what the active player is playing.
#[derive(Debug, Clone, PartialEq, Default)]
#[non_exhaustive]
pub struct NowPlaying {
    /// Bundle id of the app that plays.
    pub app: Option<String>,
    /// Display name of the app.
    pub app_name: Option<String>,
    /// Playback state. `None` when nothing is loaded, and for a paused player
    /// whose item is not known yet. `Seeking` while playing
    /// at a fast forward or rewind speed, see [`is_playback_speed`](Self::is_playback_speed).
    /// `Paused` when the app says Playing with a now playing info rate of 0.
    pub state: Option<PlaybackState>,
    /// Title.
    pub title: Option<String>,
    /// Subtitle. For an episode in the Apple TV app, the episode title.
    pub subtitle: Option<String>,
    /// Artist.
    pub artist: Option<String>,
    /// Album.
    pub album: Option<String>,
    /// Album artist.
    pub album_artist: Option<String>,
    /// Composer.
    pub composer: Option<String>,
    /// Director.
    pub director: Option<String>,
    /// Genre.
    pub genre: Option<String>,
    /// Release year of the album, as sent by the app.
    pub album_year: Option<String>,
    /// Release date, MRP time (see [`cocoa_time`]).
    /// [`system_time`](ratv_codec::time::system_time) converts it to a time.
    pub release_date: Option<f64>,
    /// Track number on the disc.
    pub track_number: Option<i32>,
    /// Number of tracks on the disc.
    pub track_count: Option<i32>,
    /// Disc number.
    pub disc_number: Option<i32>,
    /// Number of discs.
    pub disc_count: Option<i32>,
    /// Series name, for TV shows.
    pub series_name: Option<String>,
    /// Season number.
    pub season: Option<i32>,
    /// Episode number.
    pub episode: Option<i32>,
    /// Name of the radio station.
    pub radio_station: Option<String>,
    /// Audio or video.
    pub media_type: Option<MediaType>,
    /// Kind of audio or video.
    pub media_sub_type: Option<MediaSubType>,
    /// True for live streams that have no fixed length.
    pub is_live: Option<bool>,
    /// True while an advertisement plays.
    pub is_advertisement: Option<bool>,
    /// True for explicit content.
    pub is_explicit: Option<bool>,
    /// Age rating, for example `PG-13`.
    pub content_rating: Option<String>,
    /// True when the item is on the wish list.
    pub in_wish_list: Option<bool>,
    /// True when the item has lyrics.
    pub lyrics_available: Option<bool>,
    /// Number of chapters.
    pub chapter_count: Option<i32>,
    /// True when the item has audio or subtitle language options.
    pub language_options_available: Option<bool>,
    /// Format of the audio that plays, for example sample rate and spatial audio.
    pub audio_format: Option<proto::AudioFormat>,
    /// Description of the item.
    pub description: Option<String>,
    /// Audio languages of the item.
    pub audio_languages: Vec<LanguageOption>,
    /// Subtitle languages of the item, as the device lists them. Automatic
    /// subtitles can be current without an entry here, see
    /// [`subtitles_auto`](Self::subtitles_auto).
    pub subtitle_languages: Vec<LanguageOption>,
    /// Current audio language.
    pub audio_language: Option<LanguageOption>,
    /// Current subtitle language. `None` when off. See [`subtitles_auto`](Self::subtitles_auto).
    pub subtitle_language: Option<LanguageOption>,
    /// Chapters of the item.
    pub chapters: Vec<Chapter>,
    /// Items after the current one.
    pub up_next: Vec<QueueItem>,
    /// Content id of the item.
    pub content_identifier: Option<String>,
    /// Length in seconds. Can be below 0 if the app sends it.
    pub duration: Option<f64>,
    /// Position in seconds at `elapsed_timestamp`.
    pub elapsed: Option<f64>,
    /// MRP time of `elapsed`, see [`cocoa_time`].
    pub elapsed_timestamp: Option<f64>,
    /// Playback rate, 1.0 is normal speed. 0 when paused or stopped, if a
    /// rate is known. 1.0 when the state is Playing, the item rate is 0 and
    /// the now playing info has no finite rate.
    pub rate: Option<f32>,
    /// Shuffle mode.
    pub shuffle: Option<proto::shuffle_mode::Enum>,
    /// Repeat mode.
    pub repeat: Option<proto::repeat_mode::Enum>,
    /// Enabled commands. Right after the connect, the app's command list may
    /// not have arrived yet. With the `ratv` crate, call
    /// `AppleTv::wait_for_state` first. With `ratv::mrp::Client` alone, wait
    /// until this list in its `now_playing` receiver is not empty. This also
    /// holds for the other values that come with the same list, for example
    /// [`supported_rates`](Self::supported_rates) and
    /// [`skip_forward_interval`](Self::skip_forward_interval), and for the
    /// checks that use them, for example [`supports`](Self::supports),
    /// [`listed_rate`](Self::listed_rate) and
    /// [`playback_speeds`](Self::playback_speeds).
    pub commands: Vec<Command>,
    /// Playback rates the app lists for [`Command::ChangePlaybackRate`], also
    /// when the command is not enabled.
    pub supported_rates: Vec<f32>,
    /// Seconds the app prefers for [`Command::SkipForward`], if it says.
    pub skip_forward_interval: Option<f64>,
    /// Seconds the app prefers for [`Command::SkipBackward`], if it says.
    pub skip_backward_interval: Option<f64>,
    /// True when the item is liked. `None` if the app does not support likes.
    pub liked: Option<bool>,
    /// True when the item is disliked. `None` if the app does not support dislikes.
    pub disliked: Option<bool>,
    /// Lowest and highest rating for [`Command::RateTrack`].
    pub rating_range: Option<(f32, f32)>,
    /// Changes when the artwork changes. `None` if the item has no artwork.
    pub artwork_id: Option<String>,
    /// Artwork URL, if the app provides one.
    pub artwork_url: Option<String>,
    /// Image of the item, usually JPEG. Not sent over MRP; filled from Companion.
    pub artwork_data: Option<bytes::Bytes>,
    /// True if subtitles are shown. Not sent over MRP; filled from Companion.
    pub captions_enabled: Option<bool>,
}

impl NowPlaying {
    /// Position in seconds at `now` (MRP time, see [`cocoa_time`]), see
    /// [`position`].
    #[must_use]
    pub const fn position(&self, now: f64) -> Option<f64> {
        position(
            self.elapsed,
            self.elapsed_timestamp,
            self.rate,
            self.duration,
            now,
        )
    }

    /// Position in seconds at `time`, see [`position`](Self::position).
    /// For the position now, pass `SystemTime::now()`.
    #[must_use]
    pub fn position_at(&self, time: SystemTime) -> Option<f64> {
        self.position(cocoa_time(time))
    }

    /// [`duration`](Self::duration) if it is above 0. Live content can
    /// send 0.
    #[must_use]
    pub const fn known_duration(&self) -> Option<f64> {
        match self.duration {
            Some(d) if d > 0.0 => Some(d),
            _ => None,
        }
    }

    /// Artwork URL for about this size, if the app provides one.
    /// If one size is 0, the other size is used for both. If both are 0, the
    /// size is 600 x 600. Without a size template from the app, this is
    /// [`artwork_url`](Self::artwork_url) at the size the app chose, and the
    /// sizes are not used. Download it with any HTTP client.
    #[must_use]
    pub fn artwork_url_sized(&self, width: u32, height: u32) -> Option<String> {
        // Some apps send a URL template like `.../{w}x{h}bb.jpg`.
        let template = self
            .artwork_id
            .as_deref()
            .filter(|t| t.starts_with("http") && t.contains("{w}"));
        let Some(template) = template else {
            return self.artwork_url.clone();
        };
        // The image server refuses very large sizes. Most images are square.
        let (width, height) = match (width, height) {
            (0, 0) => (600, 600),
            (0, n) | (n, 0) => (n, n),
            size => size,
        };
        Some(
            template
                .replace("{w}", &width.to_string())
                .replace("{h}", &height.to_string())
                .replace("{c}", "bb")
                .replace("{f}", "jpg"),
        )
    }

    /// Start of the chapter after `position` seconds, see [`next_chapter_start`].
    #[must_use]
    pub fn next_chapter_start(&self, position: f64) -> Option<f64> {
        next_chapter_start(&self.chapters, position)
    }

    /// Start of the current or previous chapter, see [`previous_chapter_start`].
    #[must_use]
    pub fn previous_chapter_start(&self, position: f64) -> Option<f64> {
        previous_chapter_start(&self.chapters, position)
    }

    /// How to go to the next chapter at `now` (MRP time, see
    /// [`cocoa_time`]), see [`next_chapter_jump`]. `None` if `now` is not
    /// finite and the app does not support [`Command::NextChapter`].
    /// Right after the connect, see [`commands`](Self::commands).
    #[must_use]
    pub fn next_chapter_jump(&self, now: f64) -> Option<ChapterJump> {
        next_chapter_jump(&self.commands, &self.chapters, self.position(now))
    }

    /// How to go to the start of the current or previous chapter at `now`
    /// (MRP time, see [`cocoa_time`]), see [`previous_chapter_jump`]. `None`
    /// if `now` is not finite and the app does not support
    /// [`Command::PreviousChapter`].
    /// Right after the connect, see [`commands`](Self::commands).
    #[must_use]
    pub fn previous_chapter_jump(&self, now: f64) -> Option<ChapterJump> {
        previous_chapter_jump(&self.commands, &self.chapters, self.position(now))
    }

    /// True if [`next_chapter_jump`](Self::next_chapter_jump) is not `None`.
    #[must_use]
    pub fn can_next_chapter(&self, now: f64) -> bool {
        self.next_chapter_jump(now).is_some()
    }

    /// True if [`previous_chapter_jump`](Self::previous_chapter_jump) is not
    /// `None`.
    #[must_use]
    pub fn can_previous_chapter(&self, now: f64) -> bool {
        self.previous_chapter_jump(now).is_some()
    }

    /// True if subtitles are set to automatic, see [`LanguageOption::is_auto`].
    #[must_use]
    pub fn subtitles_auto(&self) -> bool {
        self.subtitle_language
            .as_ref()
            .is_some_and(LanguageOption::is_auto)
    }

    /// Index of the chapter that plays at `position` seconds, see [`chapter_index`].
    #[must_use]
    pub fn chapter_index(&self, position: f64) -> Option<usize> {
        chapter_index(&self.chapters, position)
    }

    /// Index of [`audio_language`](Self::audio_language) in
    /// [`audio_languages`](Self::audio_languages), see [`language_index`].
    #[must_use]
    pub fn audio_language_index(&self) -> Option<usize> {
        language_index(&self.audio_languages, self.audio_language.as_ref()?)
    }

    /// Index of [`subtitle_language`](Self::subtitle_language) in
    /// [`subtitle_languages`](Self::subtitle_languages), see [`language_index`].
    /// Does not use [`captions_enabled`](Self::captions_enabled), see
    /// [`subtitle_state`](Self::subtitle_state).
    #[must_use]
    pub fn subtitle_language_index(&self) -> Option<usize> {
        language_index(&self.subtitle_languages, self.subtitle_language.as_ref()?)
    }

    /// Subtitle setting from
    /// [`subtitle_languages`](Self::subtitle_languages),
    /// [`subtitle_language`](Self::subtitle_language) and
    /// [`captions_enabled`](Self::captions_enabled), see [`subtitle_state`].
    #[must_use]
    pub fn subtitle_state(&self) -> Option<SubtitleState> {
        subtitle_state(
            &self.subtitle_languages,
            self.subtitle_language.as_ref(),
            self.captions_enabled,
        )
    }

    /// MIME type of [`artwork_data`](Self::artwork_data) from its first bytes:
    /// `image/jpeg`, `image/png` or `image/webp`. `None` for other data.
    #[must_use]
    pub fn artwork_mime_type(&self) -> Option<&'static str> {
        crate::artwork::sniff(self.artwork_data.as_deref()?)
    }

    /// Rates for [`Command::ChangePlaybackRate`] that play at a normal speed:
    /// above 0 and up to 2.0, with 1.0, sorted. [`supported_rates`](Self::supported_rates)
    /// can also have fast forward and rewind speeds. Rates within 0.01 count as one rate. Empty
    /// if the app lists no normal speed other than 1.0. If empty,
    /// [`is_playback_speed`](Self::is_playback_speed) counts rates above 0 and
    /// below 2.0 as normal speeds. Show them only when
    /// [`Command::ChangePlaybackRate`] is enabled, see [`supports`](Self::supports).
    /// Right after the connect, see
    /// [`commands`](Self::commands).
    #[must_use]
    pub fn playback_speeds(&self) -> Vec<f32> {
        let mut speeds: Vec<f32> = self
            .supported_rates
            .iter()
            .copied()
            .filter(|&r| r > 0.0 && r <= MAX_PLAYBACK_SPEED && !same_rate(r, 1.0))
            .chain([1.0])
            .collect();
        speeds.sort_by(f32::total_cmp);
        speeds.dedup_by(|a, b| same_rate(*a, *b));
        if speeds.len() == 1 {
            speeds.clear();
        }
        speeds
    }

    /// True if `rate` can be sent with [`Command::ChangePlaybackRate`], see
    /// [`listed_rate`](Self::listed_rate). Right after the connect, see
    /// [`commands`](Self::commands).
    #[must_use]
    pub fn accepts_rate(&self, rate: f32) -> bool {
        self.listed_rate(rate).is_some()
    }

    /// The rate to send with [`Command::ChangePlaybackRate`] for `rate`: the
    /// closest rate in [`supported_rates`](Self::supported_rates) within 0.01
    /// of it, or 1.0 for a rate within 0.01 of 1.0 when
    /// [`playback_speeds`](Self::playback_speeds) is not empty.
    /// `None` if the app does not list it, or if the command is not enabled.
    /// Right after the connect, see
    /// [`commands`](Self::commands).
    #[must_use]
    pub fn listed_rate(&self, rate: f32) -> Option<f32> {
        if !self.supports(Command::ChangePlaybackRate) {
            return None;
        }
        let rates = &self.supported_rates;
        rates
            .iter()
            .copied()
            .filter(|&r| same_rate(r, rate))
            .min_by(|a, b| (a - rate).abs().total_cmp(&(b - rate).abs()))
            .or_else(|| {
                // The same rule as `playback_speeds`.
                let speed = |r: f32| r > 0.0 && r <= MAX_PLAYBACK_SPEED && !same_rate(r, 1.0);
                (same_rate(rate, 1.0) && rates.iter().copied().any(speed)).then_some(1.0)
            })
    }

    /// True if `command` is enabled. False if the app sent no list, see
    /// [`listed`](Self::listed). Right after the connect, see
    /// [`commands`](Self::commands).
    #[must_use]
    pub fn supports(&self, command: Command) -> bool {
        self.commands.contains(&command)
    }

    /// Whether [`commands`](Self::commands) lists `command`, see [`listed`].
    /// Right after the connect, see
    /// [`commands`](Self::commands).
    #[must_use]
    pub fn listed(&self, command: Command) -> Option<bool> {
        listed(&self.commands, command)
    }

    /// Seconds to skip forward, or back if `forward` is false: the
    /// [`skip_interval`] of
    /// [`skip_forward_interval`](Self::skip_forward_interval) or
    /// [`skip_backward_interval`](Self::skip_backward_interval). Always above
    /// 0, so negate it to skip back. Right after the connect, see
    /// [`commands`](Self::commands).
    #[must_use]
    pub const fn skip_interval(&self, forward: bool) -> f64 {
        skip_interval(if forward {
            self.skip_forward_interval
        } else {
            self.skip_backward_interval
        })
    }

    /// True if `rate` plays at a normal speed: 1.0, or a rate in
    /// [`playback_speeds`](Self::playback_speeds). If the app lists no such
    /// speeds, rates above 0 and below 2.0 count as normal speeds.
    /// Other rates are fast forward and rewind speeds.
    /// Returns false for 0, which is paused. Rates are compared with 1.0 and
    /// with listed speeds within 0.01. NaN counts as a normal speed, because
    /// the rate is then not known. Right after the connect, see
    /// [`commands`](Self::commands).
    #[must_use]
    pub fn is_playback_speed(&self, rate: f32) -> bool {
        is_playback_speed(rate, &self.supported_rates)
    }
}

/// Whether `commands`, the app's command list (see [`NowPlaying::commands`]),
/// has `command`. `None` if the list is empty: then the app sent no list, or
/// nothing plays, and the command can still work.
#[must_use]
pub fn listed(commands: &[Command], command: Command) -> Option<bool> {
    (!commands.is_empty()).then(|| commands.contains(&command))
}

/// Seconds to skip for the app's skip `interval` (see
/// [`NowPlaying::skip_forward_interval`] and
/// [`NowPlaying::skip_backward_interval`]). Always above 0, so negate it to
/// skip back.
///
/// The device sends the interval as a 64-bit float, but the MRP skip command
/// sends a 32-bit float. So `interval` is used only if it is in the range of
/// positive normal 32-bit floats: from `f32::MIN_POSITIVE` to `f32::MAX`.
/// Else, or without an interval, the result is 10 s.
#[must_use]
pub const fn skip_interval(interval: Option<f64>) -> f64 {
    match interval {
        Some(s) if s >= f32::MIN_POSITIVE as f64 && s <= f32::MAX as f64 => s,
        _ => DEFAULT_SKIP_INTERVAL,
    }
}

/// Position in seconds at `now` (MRP time, see [`cocoa_time`]).
///
/// `elapsed` is the position at `elapsed_timestamp` (MRP time). See
/// [`NowPlaying::elapsed`], [`NowPlaying::elapsed_timestamp`],
/// [`NowPlaying::rate`] and [`NowPlaying::duration`]. These values are
/// treated as missing if they are not finite. Without a timestamp or a rate,
/// the result is `elapsed`. A timestamp after `now` counts as `now`, so a
/// clock difference between the device and this host does not move the
/// position back. `None` without `elapsed`, if `now` is not finite, or if the
/// result is not finite. Never below 0 or above a duration greater than 0.
#[must_use]
pub const fn position(
    elapsed: Option<f64>,
    elapsed_timestamp: Option<f64>,
    rate: Option<f32>,
    duration: Option<f64>,
    now: f64,
) -> Option<f64> {
    let Some(elapsed) = finite(elapsed) else {
        return None;
    };
    if !now.is_finite() {
        return None;
    }
    let pos = match (finite(elapsed_timestamp), rate) {
        (Some(ts), Some(rate)) if rate.is_finite() => {
            let since = now - ts;
            let since = if since < 0.0 { 0.0 } else { since };
            elapsed + since * rate as f64
        }
        _ => elapsed,
    };
    if !pos.is_finite() {
        return None;
    }
    let pos = pos.max(0.0);
    match duration {
        Some(d) if d > 0.0 => Some(pos.min(d)),
        _ => Some(pos),
    }
}

/// Subtitle setting from the subtitle `options` (see
/// [`NowPlaying::subtitle_languages`]), the `current` option (see
/// [`NowPlaying::subtitle_language`]) and whether subtitles show (see
/// [`NowPlaying::captions_enabled`]).
///
/// In this order: `None` if `options` is empty; `Auto` if `current` is
/// automatic (see [`LanguageOption::is_auto`]); `Off` if `captions_enabled`
/// is false; `Track` with the [`language_index`] of `current` if it finds
/// the option. Else `None` if subtitles are on but the track is not known:
/// a current option that is not in the list, or `captions_enabled` true
/// without a current option. Else `Off`.
#[must_use]
pub fn subtitle_state(
    options: &[LanguageOption],
    current: Option<&LanguageOption>,
    captions_enabled: Option<bool>,
) -> Option<SubtitleState> {
    if options.is_empty() {
        return None;
    }
    if current.is_some_and(LanguageOption::is_auto) {
        return Some(SubtitleState::Auto);
    }
    if captions_enabled == Some(false) {
        return Some(SubtitleState::Off);
    }
    if let Some(i) = current.and_then(|c| language_index(options, c)) {
        return Some(SubtitleState::Track(i));
    }
    let on = current.is_some() || captions_enabled == Some(true);
    (!on).then_some(SubtitleState::Off)
}

/// Index of the chapter that plays at `position` seconds.
///
/// Uses the same 1 s margin as [`next_chapter_start`], so a seek to a chapter
/// start counts as in that chapter. Chapters without a start are skipped.
/// Expects chapters sorted by start: the result is the last chapter before
/// the first one that starts after the margin. `None` before the first
/// chapter with a start, or if `position` is NaN.
#[must_use]
pub fn chapter_index(chapters: &[Chapter], position: f64) -> Option<usize> {
    chapters
        .iter()
        .enumerate()
        .filter_map(|(i, c)| Some((i, c.start?)))
        .take_while(|&(_, s)| s <= position + 1.0)
        .last()
        .map(|(i, _)| i)
}

/// Start of the first chapter that starts more than 1 s after `position` seconds.
///
/// The margin makes a seek to a chapter start count as in that chapter.
/// Chapters without a start are skipped. Expects chapters sorted by start.
/// `None` if `position` is NaN.
#[must_use]
pub fn next_chapter_start(chapters: &[Chapter], position: f64) -> Option<f64> {
    chapters
        .iter()
        .filter_map(|c| c.start)
        .find(|&s| s > position + 1.0)
}

/// Start of the current chapter, or of the previous one in the first 3 s of
/// a chapter.
///
/// Chapters without a start are skipped. Expects chapters sorted by start.
/// `None` if there is no such chapter, or if `position` is NaN.
#[must_use]
pub fn previous_chapter_start(chapters: &[Chapter], position: f64) -> Option<f64> {
    chapters
        .iter()
        .filter_map(|c| c.start)
        .take_while(|&s| s < position - 3.0)
        .last()
}

/// How to go to the next chapter.
///
/// [`ChapterJump::Command`] if `commands` (see
/// [`NowPlaying::commands`]) has [`Command::NextChapter`]. Else a seek to the
/// [`next_chapter_start`] after `position` seconds. `None` if there is no
/// such start or no position.
#[must_use]
pub fn next_chapter_jump(
    commands: &[Command],
    chapters: &[Chapter],
    position: Option<f64>,
) -> Option<ChapterJump> {
    if commands.contains(&Command::NextChapter) {
        return Some(ChapterJump::Command);
    }
    // Video players often send chapters but do not support the command.
    next_chapter_start(chapters, position?).map(ChapterJump::Seek)
}

/// How to go to the start of the current chapter, or of the previous one in
/// the first 3 s of a chapter.
///
/// [`ChapterJump::Command`] if `commands` (see
/// [`NowPlaying::commands`]) has [`Command::PreviousChapter`]. Else a seek to
/// the [`previous_chapter_start`] of `position` seconds. If there is no such
/// start, a seek to 0 if `chapters` is not empty. `None` without a position
/// or without chapters.
#[must_use]
pub fn previous_chapter_jump(
    commands: &[Command],
    chapters: &[Chapter],
    position: Option<f64>,
) -> Option<ChapterJump> {
    if commands.contains(&Command::PreviousChapter) {
        return Some(ChapterJump::Command);
    }
    let start = previous_chapter_start(chapters, position?);
    // Before the first chapter start, go to the start of the item.
    start
        .or_else(|| (!chapters.is_empty()).then_some(0.0))
        .map(ChapterJump::Seek)
}

/// Index of `current` in `options`.
///
/// The current option the device sends often differs from its list entry.
/// For an automatic option ([`LanguageOption::is_auto`]), the first automatic
/// entry, `None` if there is none. Else, if `current` has an identifier, the
/// first entry with that identifier. Without an identifier, the first equal
/// entry.
#[must_use]
pub fn language_index(options: &[LanguageOption], current: &LanguageOption) -> Option<usize> {
    if current.is_auto() {
        return options.iter().position(LanguageOption::is_auto);
    }
    // An equal entry has the same identifier, so a second search finds nothing.
    current.identifier.as_ref().map_or_else(
        || options.iter().position(|o| o == current),
        |id| {
            options
                .iter()
                .position(|o| o.identifier.as_ref() == Some(id))
        },
    )
}

/// See [`NowPlaying::is_playback_speed`].
fn is_playback_speed(rate: f32, supported_rates: &[f32]) -> bool {
    if rate.is_nan() || same_rate(rate, 1.0) {
        return true;
    }
    if rate <= 0.0 {
        return false;
    }
    let mut speeds = supported_rates
        .iter()
        .copied()
        .filter(|&r| r > 0.0 && r <= MAX_PLAYBACK_SPEED && !same_rate(r, 1.0))
        .peekable();
    if speeds.peek().is_none() {
        // Fast forward speeds usually start at 2.0.
        return rate > 0.0 && rate < MAX_PLAYBACK_SPEED;
    }
    speeds.any(|r| same_rate(r, rate))
}

/// The rate to show for `state`: 0 when paused or stopped. Some apps send a
/// paused item with rate 1.
const fn rate_for(state: Option<PlaybackState>, rate: Option<f32>) -> Option<f32> {
    match state {
        Some(PlaybackState::Paused | PlaybackState::Stopped) if rate.is_some() => Some(0.0),
        _ => rate,
    }
}

/// Duration, elapsed time and its timestamp. A value that is not finite is
/// skipped, so the metadata value is used instead, or `None`. The timestamp
/// comes from the same source as the elapsed time.
fn times(
    info: Option<&NowPlayingInfo>,
    meta: Option<&ContentItemMetadata>,
) -> (Option<f64>, Option<f64>, Option<f64>) {
    let duration = finite(info.and_then(|i| i.duration)).or_else(|| finite(meta?.duration));
    let (elapsed, ts) = finite(info.and_then(|i| i.elapsed_time)).map_or_else(
        || {
            (
                finite(meta.and_then(|m| m.elapsed_time)),
                finite(meta.and_then(|m| m.elapsed_time_timestamp)),
            )
        },
        |e| (Some(e), finite(info.and_then(|i| i.timestamp))),
    );
    (duration, elapsed, ts)
}

/// `None` if `v` is not finite. NaN is never equal to itself, so it would
/// count as a change on each update.
const fn finite(v: Option<f64>) -> Option<f64> {
    match v {
        Some(v) if v.is_finite() => Some(v),
        _ => None,
    }
}

/// Drops values that are not finite from the fields that [`times`] and
/// [`Player::rate`] do not cover, and chapter durations that overflow when
/// computed. Chapter starts are filtered in `copy_item`.
fn drop_non_finite(np: &mut NowPlaying) {
    np.release_date = finite(np.release_date);
    np.supported_rates.retain(|r| r.is_finite());
    np.skip_forward_interval = finite(np.skip_forward_interval);
    np.skip_backward_interval = finite(np.skip_backward_interval);
    np.rating_range = np
        .rating_range
        .filter(|(min, max)| min.is_finite() && max.is_finite());
    for c in &mut np.chapters {
        c.duration = finite(c.duration);
    }
    for q in &mut np.up_next {
        q.duration = finite(q.duration);
    }
}

/// True if the rates differ by less than 0.01. False if one is NaN or
/// infinite.
#[must_use]
pub const fn same_rate(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.01
}

/// Replaces `kept` by `new` if `new` is set and differs. True if replaced.
fn merge<T: Clone + PartialEq>(kept: &mut Option<T>, new: Option<&T>) -> bool {
    let Some(new) = new else {
        return false;
    };
    match kept {
        Some(kept) if kept == new => false,
        // Keeps the buffer of a kept string.
        Some(kept) => {
            kept.clone_from(new);
            true
        }
        None => {
            *kept = Some(new.clone());
            true
        }
    }
}

/// As [`merge`], but compares the floats of the colors by their bits. NaN
/// is never equal to itself, so it would count as a change on each update.
fn merge_color(kept: &mut Option<proto::Color>, new: Option<&proto::Color>) -> bool {
    fn bits(c: &proto::Color) -> [Option<u32>; 4] {
        // All fields are named, so this function does not compile when the
        // message gets a field that is not named here.
        let proto::Color {
            red,
            green,
            blue,
            alpha,
        } = *c;
        [red, green, blue, alpha].map(|v| v.map(f32::to_bits))
    }
    let Some(new) = new else {
        return false;
    };
    if kept.as_ref().is_some_and(|kept| bits(kept) == bits(new)) {
        return false;
    }
    *kept = Some(*new);
    true
}

/// Replaces the list `kept` by `new` if `new` has an entry and differs.
/// True if replaced.
fn merge_list<T: Clone + PartialEq>(kept: &mut Vec<T>, new: &[T]) -> bool {
    if new.is_empty() || kept == new {
        return false;
    }
    kept.clear();
    kept.extend_from_slice(new);
    true
}

/// Merges a client message of the device into the kept one. True if the
/// kept message changed.
///
/// A field is replaced only when `new` carries it. Not taken, because iOS
/// does not write them: field 9, a process id of 0 or less and a user id
/// of 0. Field 5 is not taken, because iOS writes its own number there. A
/// result of more than [`MAX_KEPT_LEN`] bytes is cut to the bundle id and
/// the display name.
fn merge_client(kept: &mut NowPlayingClient, new: &NowPlayingClient) -> bool {
    let had_more = kept.process_identifier.is_some()
        || kept.parent_application_bundle_identifier.is_some()
        || kept.process_user_identifier.is_some()
        || kept.tint_color.is_some()
        || !kept.extended_bundle_identifier_hierarchys.is_empty()
        || kept.icon_url.is_some();
    let name_changed = merge(&mut kept.display_name, new.display_name.as_ref());
    let pid = new.process_identifier.as_ref().filter(|&&p| p > 0);
    let uid = new.process_user_identifier.as_ref().filter(|&&u| u != 0);
    let mut changed = name_changed;
    changed |= merge(&mut kept.process_identifier, pid);
    changed |= merge(
        &mut kept.parent_application_bundle_identifier,
        new.parent_application_bundle_identifier.as_ref(),
    );
    changed |= merge(&mut kept.process_user_identifier, uid);
    changed |= merge_color(&mut kept.tint_color, new.tint_color.as_ref());
    changed |= merge_list(
        &mut kept.extended_bundle_identifier_hierarchys,
        &new.extended_bundle_identifier_hierarchys,
    );
    changed |= merge(&mut kept.icon_url, new.icon_url.as_ref());
    if changed && kept.encoded_len() > MAX_KEPT_LEN {
        *kept = NowPlayingClient {
            bundle_identifier: kept.bundle_identifier.take(),
            display_name: kept.display_name.take(),
            ..Default::default()
        };
        // The cut form differs from the form before the merge only in
        // these cases.
        return name_changed || had_more;
    }
    changed
}

/// Merges a player message of the device into the kept one, which has the
/// same identifier. True if the kept message changed.
///
/// A field is replaced only when `new` carries it. Not taken, because iOS
/// does not write them: field 3 and an audio session type of 0. A result of
/// more than [`MAX_KEPT_LEN`] bytes is cut to the identifier.
fn merge_player(kept: &mut NowPlayingPlayer, new: &NowPlayingPlayer) -> bool {
    let had_more = kept.display_name.is_some()
        || kept.audio_session_type.is_some()
        || !kept.mx_session_i_ds.is_empty()
        || kept.audio_session_id.is_some()
        || kept.icon_url.is_some();
    let session_type = new.audio_session_type.as_ref().filter(|&&t| t != 0);
    let mut changed = merge(&mut kept.display_name, new.display_name.as_ref());
    changed |= merge(&mut kept.audio_session_type, session_type);
    changed |= merge_list(&mut kept.mx_session_i_ds, &new.mx_session_i_ds);
    changed |= merge(&mut kept.audio_session_id, new.audio_session_id.as_ref());
    changed |= merge(&mut kept.icon_url, new.icon_url.as_ref());
    if changed && kept.encoded_len() > MAX_KEPT_LEN {
        *kept = NowPlayingPlayer {
            identifier: kept.identifier.take(),
            ..Default::default()
        };
        // The cut form differs from the form before the merge only then.
        return had_more;
    }
    changed
}

/// The next revision number. Each number is given one time, and none is 0.
const fn next_revision(revisions: &mut u64) -> u64 {
    *revisions += 1;
    *revisions
}

#[derive(Debug)]
struct Player {
    id: String,
    /// Merged player message of the device. `None` until the device sends a
    /// player message with this identifier.
    message: Option<NowPlayingPlayer>,
    /// Revision of `message`, 0 without one.
    revision: u64,
    state: Option<i32>,
    state_timestamp: Option<f64>,
    info: Option<NowPlayingInfo>,
    commands: Vec<CommandInfo>,
    items: Vec<ContentItem>,
    location: usize,
    // From the info plist of the current item. Read when its bytes change.
    additional: Option<AdditionalMetadata>,
}

impl Player {
    const fn new(id: String) -> Self {
        Self {
            id,
            message: None,
            revision: 0,
            state: None,
            state_timestamp: None,
            info: None,
            commands: Vec::new(),
            items: Vec::new(),
            location: 0,
            additional: None,
        }
    }

    /// Merges `new`, a player message with the identifier of this player,
    /// into the kept message. True if the kept message changed.
    fn keep_message(&mut self, new: &NowPlayingPlayer) -> bool {
        if let Some(kept) = &mut self.message {
            return merge_player(kept, new);
        }
        let mut kept = NowPlayingPlayer {
            identifier: Some(self.id.clone()),
            ..Default::default()
        };
        merge_player(&mut kept, new);
        self.message = Some(kept);
        true
    }

    /// Info plist bytes of the current item.
    fn info_data(&self) -> Option<&bytes::Bytes> {
        self.metadata()?.now_playing_info_data.as_ref()
    }

    /// Reads the info plist of the current item if its bytes differ from
    /// `before`, the bytes that `additional` was read from.
    fn read_additional(&mut self, before: Option<&bytes::Bytes>) {
        if self.info_data() != before {
            self.additional = self.info_data().and_then(|d| AdditionalMetadata::parse(d));
        }
    }

    fn item(&self) -> Option<&ContentItem> {
        self.items.get(self.location)
    }

    fn metadata(&self) -> Option<&ContentItemMetadata> {
        self.item()?.metadata.as_ref()
    }

    fn set_state(&mut self, msg: SetStateMessage) {
        // Ignore updates that are older than the current state.
        if let (Some(new), Some(old)) = (msg.playback_state_timestamp, self.state_timestamp)
            && new < old
        {
            return;
        }
        if msg.playback_state.is_some() {
            self.state = msg.playback_state;
        }
        if msg.playback_state_timestamp.is_some() {
            self.state_timestamp = msg.playback_state_timestamp;
        }
        if let Some(mut info) = msg.now_playing_info {
            // Not read, and it would keep the receive buffer in memory.
            info.artwork_data_digest = None;
            self.info = Some(info);
        }
        if let Some(mut c) = msg.supported_commands {
            strip_commands(&mut c.supported_commands);
            self.commands = c.supported_commands;
        }
        if let Some(q) = msg.playback_queue {
            self.set_queue(q);
        }
    }

    fn set_queue(&mut self, queue: PlaybackQueue) {
        let location = queue
            .location
            .and_then(|l| usize::try_from(l).ok())
            .unwrap_or(0);
        let mut items = queue.content_items;
        let before = self.info_data().cloned();
        let mut old = std::mem::take(&mut self.items);
        let same_item = match (items.get(location), old.get(self.location)) {
            (Some(n), Some(o)) => n.identifier.is_some() && n.identifier == o.identifier,
            _ => false,
        };
        for item in &mut items {
            let known = old
                .iter_mut()
                .find(|o| o.identifier.is_some() && o.identifier == item.identifier);
            // Data that the state does not read is not kept.
            strip(item);
            own_info_data(item, known.as_deref());
            // Pushed queues often have no details. Keep the ones that are known.
            if let Some(o) = known {
                keep_details(item, o);
            }
        }
        // Pushed queues often have only the current item. Keep the known next items.
        if same_item && items.len() == location + 1 && old.len() > self.location + 1 {
            items.extend(old.drain(self.location + 1..));
        }
        self.items = items;
        self.location = location;
        self.read_additional(before.as_ref());
    }

    /// `scratch` is a buffer for the merge, kept between calls.
    fn update_items(&mut self, items: Vec<ContentItem>, scratch: &mut Vec<u8>) {
        let before = self.info_data().cloned();
        for mut new in items {
            let Some(old) = self
                .items
                .iter_mut()
                .find(|i| i.identifier.is_some() && i.identifier == new.identifier)
            else {
                continue;
            };
            // Data that the state does not read is not kept.
            strip(&mut new);
            if old.metadata.is_none() {
                own_info_data(&mut new, None);
            }
            if let Some(mut meta) = new.metadata {
                match &mut old.metadata {
                    // Protobuf merge keeps fields that are not set in the update.
                    Some(m) => {
                        // Protobuf merge appends repeated fields. A new list replaces the old one.
                        if !meta.alternative_formats.is_empty() {
                            m.alternative_formats.clear();
                        }
                        // Equal info plist bytes: the stored copy stays.
                        if meta.now_playing_info_data == m.now_playing_info_data {
                            meta.now_playing_info_data = None;
                        }
                        scratch.clear();
                        meta.encode(scratch).unwrap_or_default();
                        // The merge copies the bytes fields out of `scratch`.
                        m.merge(scratch.as_slice()).unwrap_or_default();
                    }
                    None => old.metadata = Some(meta),
                }
            }
            if new.lyrics.is_some() {
                old.lyrics = new.lyrics;
            }
            if new.info.is_some() {
                old.info = new.info;
            }
            if !new.available_language_options.is_empty() {
                old.available_language_options = new.available_language_options;
            }
            if !new.current_language_options.is_empty() {
                old.current_language_options = new.current_language_options;
            }
            if !new.sections.is_empty() {
                old.sections = new.sections;
            }
        }
        self.read_additional(before.as_ref());
    }

    /// `supported_rates` as in [`NowPlaying::supported_rates`].
    fn playback_state(&self, supported_rates: &[f32]) -> Option<PlaybackState> {
        let state = PlaybackState::try_from(self.state?).ok()?;
        match state {
            PlaybackState::Paused if self.metadata().is_none() => None,
            PlaybackState::Playing => match self.rate() {
                Some(0.0) => Some(PlaybackState::Paused),
                Some(r) if !is_playback_speed(r, supported_rates) => Some(PlaybackState::Seeking),
                _ => Some(state),
            },
            _ => Some(state),
        }
    }

    /// A rate that is not finite is skipped, so the metadata rate is used
    /// instead, or `None`. NaN is never equal to itself, so it would count as
    /// a change on each update.
    ///
    /// An item rate of 0 while the state is Playing counts as 1. The Apple TV
    /// app keeps the item rate at 0 while a video plays (tvOS 27.2).
    fn rate(&self) -> Option<f32> {
        let finite = |r: Option<f32>| r.filter(|r| r.is_finite());
        if let Some(rate) = finite(self.info.as_ref().and_then(|i| i.playback_rate)) {
            return Some(rate);
        }
        match finite(self.metadata()?.playback_rate) {
            Some(0.0) if self.state == Some(PlaybackState::Playing as i32) => Some(1.0),
            rate => rate,
        }
    }
}

#[derive(Debug)]
struct Client {
    /// Merged client message of the device. Always has a bundle id.
    message: NowPlayingClient,
    /// Revision of `message`.
    revision: u64,
    default_commands: Vec<CommandInfo>,
    players: Vec<Player>,
    active_player: Option<String>,
}

impl Client {
    fn bundle_id(&self) -> &str {
        self.message
            .bundle_identifier
            .as_deref()
            .unwrap_or_default()
    }

    /// The player that `player` names, or the default player. A player
    /// message with an identifier is merged into the kept message of its
    /// player, which gets a new revision from `revisions` if the kept
    /// message changed.
    fn player_mut(
        &mut self,
        player: Option<&NowPlayingPlayer>,
        revisions: &mut u64,
    ) -> &mut Player {
        let named = player.filter(|p| p.identifier.is_some());
        let id = named
            .and_then(|p| p.identifier.as_deref())
            .unwrap_or(DEFAULT_PLAYER);
        let i = if let Some(i) = self.players.iter().position(|p| p.id == id) {
            i
        } else {
            self.players.push(Player::new(id.to_owned()));
            self.players.len() - 1
        };
        let p = &mut self.players[i];
        if let Some(new) = named
            && p.keep_message(new)
        {
            p.revision = next_revision(revisions);
        }
        p
    }

    fn active(&self) -> Option<&Player> {
        let id = self.active_player.as_deref().unwrap_or(DEFAULT_PLAYER);
        self.players.iter().find(|p| p.id == id)
    }
}

/// Tracks clients (apps) and players from device messages.
///
/// Pass every received message to [`apply`](Self::apply) and read
/// [`now_playing`](Self::now_playing).
#[derive(Debug, Default)]
pub struct NowPlayingState {
    clients: Vec<Client>,
    active_client: Option<String>,
    /// A `SetNowPlayingClientMessage` with a bundle id was received. Until
    /// then, the client of the now playing player is the active client.
    client_message_seen: bool,
    /// Buffer for merging item updates.
    scratch: Vec<u8>,
    /// Last revision number given to a kept client or player message.
    revisions: u64,
    /// Revisions of the kept messages that [`active_player`](Self::active_player)
    /// gave at the last change of `version`: the client, then the player.
    /// 0 stands for no message.
    active_revisions: (u64, u64),
    /// See [`active_player_version`](Self::active_player_version).
    version: u64,
}

impl NowPlayingState {
    /// Empty state.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Applies a message. Returns `true` if it was a now playing message.
    pub fn apply(&mut self, env: &Envelope) -> Result<bool, Error> {
        if env.is::<SetStateMessage>() {
            let msg: SetStateMessage = env.payload()?;
            // Replies to queue requests have no player path.
            let player = match &msg.player_path {
                Some(path) => self.player_mut(Some(path)),
                None => self.active_player_mut(),
            };
            if let Some(p) = player {
                p.set_state(msg);
            }
        } else if env.is::<UpdateContentItemMessage>() {
            let msg: UpdateContentItemMessage = env.payload()?;
            let mut scratch = std::mem::take(&mut self.scratch);
            if let Some(p) = self.player_mut(msg.player_path.as_ref()) {
                p.update_items(msg.content_items, &mut scratch);
            }
            self.scratch = scratch;
        } else if env.is::<SetNowPlayingClientMessage>() {
            let msg: SetNowPlayingClientMessage = env.payload()?;
            if let Some((c, _)) = msg.client.as_ref().and_then(|c| self.client_mut(c)) {
                let id = c.bundle_id().to_owned();
                self.active_client = Some(id);
                self.client_message_seen = true;
            }
        } else if env.is::<SetNowPlayingPlayerMessage>() {
            self.set_active_player(&env.payload()?);
        } else if env.is::<UpdatePlayerMessage>() {
            let msg: UpdatePlayerMessage = env.payload()?;
            if let Some(path) = &msg.player_path
                && path.player.is_some()
            {
                self.player_mut(Some(path));
            }
        } else if env.is::<UpdateClientMessage>() {
            let msg: UpdateClientMessage = env.payload()?;
            if let Some(c) = &msg.client {
                self.client_mut(c);
            }
        } else if env.is::<RemoveClientMessage>() {
            self.remove_client(env.payload()?);
        } else if env.is::<RemovePlayerMessage>() {
            self.remove_player(&env.payload()?);
        } else if env.is::<SetDefaultSupportedCommandsMessage>() {
            self.set_default_commands(env.payload()?);
        } else {
            return Ok(false);
        }
        self.update_version();
        Ok(true)
    }

    /// Counts `version` up if the result of
    /// [`active_player`](Self::active_player) changed.
    fn update_version(&mut self) {
        let revisions = self.active_client().map_or((0, 0), |c| {
            let player = c.active().map_or(0, |p| p.revision);
            (c.revision, player)
        });
        if revisions != self.active_revisions {
            self.active_revisions = revisions;
            self.version += 1;
        }
    }

    fn set_active_player(&mut self, msg: &SetNowPlayingPlayerMessage) {
        let client_message_seen = self.client_message_seen;
        if let Some(path) = &msg.player_path
            && let Some((c, revisions)) = path.client.as_ref().and_then(|c| self.client_mut(c))
        {
            let id = c.player_mut(path.player.as_ref(), revisions).id.clone();
            c.active_player = Some(id);
            // tvOS 27.2.1 does not always send `SetNowPlayingClientMessage`.
            if !client_message_seen {
                let bundle_id = c.bundle_id().to_owned();
                self.active_client = Some(bundle_id);
            }
        }
    }

    fn remove_client(&mut self, msg: RemoveClientMessage) {
        if let Some(id) = msg.client.and_then(|c| c.bundle_identifier) {
            self.clients.retain(|c| c.bundle_id() != id);
            if self.active_client.as_deref() == Some(&id) {
                self.active_client = None;
            }
        }
    }

    fn remove_player(&mut self, msg: &RemovePlayerMessage) {
        let Some(path) = &msg.player_path else {
            return;
        };
        let id = path.player.as_ref().and_then(|p| p.identifier.as_deref());
        let bundle = path
            .client
            .as_ref()
            .and_then(|c| c.bundle_identifier.as_deref());
        if let (Some(bundle), Some(id)) = (bundle, id)
            && let Some(c) = self.clients.iter_mut().find(|c| c.bundle_id() == bundle)
        {
            c.players.retain(|p| p.id != id);
            if c.active_player.as_deref() == Some(id) {
                c.active_player = None;
            }
        }
    }

    fn set_default_commands(&mut self, msg: SetDefaultSupportedCommandsMessage) {
        if let Some(path) = &msg.player_path
            && let Some((c, _)) = path.client.as_ref().and_then(|c| self.client_mut(c))
        {
            let mut commands = msg
                .supported_commands
                .map_or_default(|s| s.supported_commands);
            strip_commands(&mut commands);
            c.default_commands = commands;
        }
    }

    /// Bundle id of the active app.
    #[must_use]
    pub fn active_app(&self) -> Option<&str> {
        self.active_client.as_deref()
    }

    /// The active app and its active player, as the device named them.
    /// `None` without an active app.
    ///
    /// Each value is the merge of the client or player messages that the
    /// device sent for it: a later message replaces a kept field only when
    /// it carries that field, and a repeated field only when it has an
    /// entry. A kept message holds only what iOS writes into a player path:
    /// a client has no fields 5 and 9, no process id of 0 or less and no
    /// user id of 0; a player has no field 3 and no audio session type 0.
    /// A player message without an identifier is not kept. A kept message
    /// of more than 4096 bytes after encoding is cut: a client to its bundle
    /// id and display name, a player to its identifier.
    #[must_use]
    pub fn active_player(&self) -> Option<ActivePlayer<'_>> {
        let client = self.active_client()?;
        Some(ActivePlayer {
            client: &client.message,
            player: client.active().and_then(|p| p.message.as_ref()),
        })
    }

    /// A number that changes when the result of
    /// [`active_player`](Self::active_player) changes: another active app,
    /// another active player, or a changed field of one of the two kept
    /// messages. A message that changes none of them leaves it as it is.
    #[must_use]
    pub const fn active_player_version(&self) -> u64 {
        self.version
    }

    /// Id of the current item. Request details with
    /// [`playback_queue_details`](crate::messages::playback_queue_details) when it changes.
    #[must_use]
    pub fn item_id(&self) -> Option<&str> {
        self.active_client()?
            .active()?
            .item()?
            .identifier
            .as_deref()
    }

    /// Bundle id and player id of the active player if it has a playback
    /// state but no current item.
    ///
    /// A new connection gets no item for a paused player in the background.
    /// This can also happen later, when the active player loses its item.
    /// Request it with [`playback_queue_item`](crate::messages::playback_queue_item)
    /// once for each player that this returns. The reply has no player path
    /// and updates the active player.
    #[must_use]
    pub fn player_without_item(&self) -> Option<PlayerRef<'_>> {
        let client = self.active_client()?;
        let player = client.active()?;
        (player.state.is_some() && player.item().is_none()).then_some(PlayerRef {
            bundle_id: client.bundle_id(),
            player_id: &player.id,
        })
    }

    /// Snapshot of the active player.
    #[must_use]
    pub fn now_playing(&self) -> NowPlaying {
        let Some(client) = self.active_client() else {
            return NowPlaying::default();
        };
        let mut np = NowPlaying {
            app: client.message.bundle_identifier.clone(),
            app_name: client.message.display_name.clone(),
            ..NowPlaying::default()
        };
        let Some(player) = client.active() else {
            np.commands = enabled(&client.default_commands);
            return np;
        };
        let info = player.info.as_ref();
        let meta = player.metadata();
        let s = |m: Option<&String>, i: Option<&String>| text(m).or_else(|| text(i));

        np.title = s(
            meta.and_then(|m| m.title.as_ref()),
            info.and_then(|i| i.title.as_ref()),
        );
        np.artist = s(
            meta.and_then(|m| m.track_artist_name.as_ref()),
            info.and_then(|i| i.artist.as_ref()),
        );
        np.album = s(
            meta.and_then(|m| m.album_name.as_ref()),
            info.and_then(|i| i.album.as_ref()),
        );
        if let Some(m) = meta {
            copy_metadata(m, &mut np);
            // `additional` is always read from the bytes of the current item.
            debug_assert_eq!(
                player.additional,
                player
                    .info_data()
                    .and_then(|d| AdditionalMetadata::parse(d))
            );
            if let Some(extra) = &player.additional {
                extra.copy_to(&mut np);
            }
        }
        np.is_live = np.is_live.or_else(|| info?.is_always_live);
        np.is_advertisement = np.is_advertisement.or_else(|| info?.is_advertisement);
        np.is_explicit = np.is_explicit.or_else(|| info?.is_explicit_track);
        np.radio_station = np
            .radio_station
            .take()
            .or_else(|| text(info?.radio_station_name.as_ref()));
        np.content_identifier = meta.and_then(|m| m.content_identifier.clone());
        np.artwork_url = meta.and_then(|m| m.artwork_url.clone());
        if meta.is_some_and(|m| m.artwork_available == Some(true)) || np.artwork_url.is_some() {
            np.artwork_id = meta
                .and_then(|m| m.artwork_identifier.clone())
                .or_else(|| np.content_identifier.clone())
                .or_else(|| player.item()?.identifier.clone());
        }
        (np.duration, np.elapsed, np.elapsed_timestamp) = times(info, meta);
        np.rate = player.rate();
        np.shuffle = mode(&player.commands, Command::ChangeShuffleMode, |c| {
            c.shuffle_mode
        })
        .or_else(|| info?.shuffle_mode)
        .and_then(|v| proto::shuffle_mode::Enum::try_from(v).ok());
        np.repeat = mode(&player.commands, Command::ChangeRepeatMode, |c| {
            c.repeat_mode
        })
        .or_else(|| info?.repeat_mode)
        .and_then(|v| proto::repeat_mode::Enum::try_from(v).ok());
        let commands = if player.commands.is_empty() {
            &client.default_commands
        } else {
            &player.commands
        };
        np.commands = enabled(commands);
        let find = |cmd: Command| command_info(commands, cmd);
        if let Some(item) = player.item() {
            copy_item(item, &mut np);
        }
        np.up_next = player
            .items
            .iter()
            .skip(player.location + 1)
            .map(queue_item)
            .collect();
        np.supported_rates =
            find(Command::ChangePlaybackRate).map_or_default(|c| c.supported_rates.clone());
        np.state = player.playback_state(&np.supported_rates);
        // Uses the raw state, because `playback_state` is `None` for a paused
        // player without metadata.
        let raw_state = player.state.and_then(|s| PlaybackState::try_from(s).ok());
        np.rate = rate_for(raw_state, np.rate);
        let interval = |cmd| find(cmd).and_then(|c| c.preferred_intervals.first().copied());
        np.skip_forward_interval = interval(Command::SkipForward);
        np.skip_backward_interval = interval(Command::SkipBackward);
        np.liked = find(Command::LikeTrack).and_then(|c| c.active);
        np.disliked = find(Command::DislikeTrack).and_then(|c| c.active);
        np.rating_range =
            find(Command::RateTrack).and_then(|c| Some((c.minimum_rating?, c.maximum_rating?)));
        drop_non_finite(&mut np);
        np
    }

    fn active_client(&self) -> Option<&Client> {
        let id = self.active_client.as_deref()?;
        self.clients.iter().find(|c| c.bundle_id() == id)
    }

    /// The client with the bundle id of `client`, made if it is new, and
    /// the revision counter for [`Client::player_mut`]. Merges `client`
    /// into the kept message. `None` without a bundle id.
    fn client_mut(&mut self, client: &NowPlayingClient) -> Option<(&mut Client, &mut u64)> {
        let id = client.bundle_identifier.as_deref()?;
        let i = if let Some(i) = self.clients.iter().position(|c| c.bundle_id() == id) {
            i
        } else {
            self.clients.push(Client {
                message: NowPlayingClient {
                    bundle_identifier: Some(id.to_owned()),
                    ..Default::default()
                },
                revision: next_revision(&mut self.revisions),
                default_commands: Vec::new(),
                players: Vec::new(),
                active_player: None,
            });
            self.clients.len() - 1
        };
        let c = &mut self.clients[i];
        if merge_client(&mut c.message, client) {
            c.revision = next_revision(&mut self.revisions);
        }
        Some((c, &mut self.revisions))
    }

    fn active_player_mut(&mut self) -> Option<&mut Player> {
        let id = self.active_client.as_deref()?;
        let client = self.clients.iter_mut().find(|c| c.bundle_id() == id)?;
        let player = client.active_player.as_deref().unwrap_or(DEFAULT_PLAYER);
        client.players.iter_mut().find(|p| p.id == player)
    }

    fn player_mut(&mut self, path: Option<&PlayerPath>) -> Option<&mut Player> {
        let path = path?;
        let (client, revisions) = self.client_mut(path.client.as_ref()?)?;
        Some(client.player_mut(path.player.as_ref(), revisions))
    }
}

/// Apps send empty strings for missing values.
fn text(s: Option<&String>) -> Option<String> {
    s.filter(|s| !s.is_empty()).cloned()
}

/// Four character code as text, for example `ec+3` (Dolby Atmos) for [`proto::AudioFormat::codec`].
#[must_use]
pub fn four_cc(code: u32) -> String {
    code.to_be_bytes().iter().map(|&b| char::from(b)).collect()
}

/// Removes the data of `item` and its sections that the state does not read.
///
/// A decoded `Bytes` field is a slice of the receive buffer, so a stored
/// field keeps the whole buffer in memory. Only the info plist of `item`
/// itself stays, see [`own_info_data`].
fn strip(item: &mut ContentItem) {
    item.artwork_data = None;
    item.data_artworks = Vec::new();
    item.animated_artwork_preview_frames = Vec::new();
    item.animated_artworks = Vec::new();
    if let Some(token) = item.lyrics.as_mut().and_then(|l| l.token.as_mut()) {
        token.user_data = None;
    }
    if let Some(m) = &mut item.metadata {
        m.purchase_info_data = None;
        m.app_metrics_data = None;
        m.user_info_data = None;
        m.device_specific_user_info_data = None;
        m.collection_info_data = None;
        m.current_playback_date_data = None;
        m.artwork_url_templates_data = None;
        m.transition_info_data = None;
    }
    for s in &mut item.sections {
        strip(s);
        if let Some(m) = &mut s.metadata {
            m.now_playing_info_data = None;
        }
    }
}

/// Removes the data of `commands` that the state does not read, see [`strip`].
fn strip_commands(commands: &mut [CommandInfo]) {
    for c in commands {
        c.proactive_command_options = None;
        c.dialog_options = None;
        c.playback_session_requirements = None;
    }
}

/// Replaces the info plist of `item` with bytes that are not a slice of the
/// receive buffer: the bytes of `known` if they are equal, else a copy.
fn own_info_data(item: &mut ContentItem, known: Option<&ContentItem>) {
    let Some(data) = item
        .metadata
        .as_mut()
        .and_then(|m| m.now_playing_info_data.as_mut())
    else {
        return;
    };
    let known = known.and_then(|k| k.metadata.as_ref()?.now_playing_info_data.as_ref());
    *data = match known {
        Some(k) if k == data => k.clone(),
        _ => bytes::Bytes::copy_from_slice(data),
    };
}

/// Moves details that `new` lacks from `old`.
fn keep_details(new: &mut ContentItem, old: &mut ContentItem) {
    if new.available_language_options.is_empty() {
        new.available_language_options = std::mem::take(&mut old.available_language_options);
    }
    if new.current_language_options.is_empty() {
        new.current_language_options = std::mem::take(&mut old.current_language_options);
    }
    if new.sections.is_empty() {
        new.sections = std::mem::take(&mut old.sections);
    }
    if new.info.is_none() {
        new.info = old.info.take();
    }
}

/// Copies description, languages and chapters.
fn copy_item(item: &ContentItem, np: &mut NowPlaying) {
    np.description = text(item.info.as_ref());
    for option in item
        .available_language_options
        .iter()
        .flat_map(|g| &g.language_options)
    {
        match option.r#type() {
            LanguageType::Audible => np.audio_languages.push(option.clone()),
            LanguageType::Legible => np.subtitle_languages.push(option.clone()),
        }
    }
    for option in &item.current_language_options {
        let current = match option.r#type() {
            LanguageType::Audible => &mut np.audio_language,
            LanguageType::Legible => &mut np.subtitle_language,
        };
        *current = Some(option.clone());
    }
    np.chapters = item
        .sections
        .iter()
        .map(|s| {
            let m = s.metadata.as_ref();
            Chapter {
                title: text(m.and_then(|m| m.title.as_ref())),
                start: finite(m.and_then(|m| m.start_time)),
                duration: finite(m.and_then(|m| m.duration)).filter(|d| *d >= 0.0),
            }
        })
        .collect();
    // Apps send only the start of each chapter.
    let end = finite(item.metadata.as_ref().and_then(|m| m.duration)).filter(|d| *d > 0.0);
    // From the last chapter to the first. `next` is the start of the chapter
    // after `chapter`, or the end of the item.
    let mut next = end;
    for chapter in np.chapters.iter_mut().rev() {
        if chapter.duration.is_none() {
            // Not for starts out of order.
            chapter.duration = chapter
                .start
                .zip(next)
                .map(|(s, e)| e - s)
                .filter(|d| *d >= 0.0);
        }
        next = chapter.start;
    }
}

fn queue_item(item: &ContentItem) -> QueueItem {
    let m = item.metadata.as_ref();
    QueueItem {
        id: item.identifier.clone(),
        title: text(m.and_then(|m| m.title.as_ref())),
        artist: text(m.and_then(|m| m.track_artist_name.as_ref())),
        duration: m.and_then(|m| m.duration),
    }
}

/// Copies the metadata fields that need no fallback.
fn copy_metadata(m: &ContentItemMetadata, np: &mut NowPlaying) {
    np.subtitle = text(m.subtitle.as_ref());
    np.album_artist = text(m.album_artist_name.as_ref());
    np.composer = text(m.composer.as_ref());
    np.director = text(m.director_name.as_ref());
    np.genre = text(m.genre.as_ref());
    np.album_year = text(m.album_year.as_ref());
    np.release_date = m.release_date;
    np.track_number = m.track_number;
    np.track_count = m.total_track_count;
    np.disc_number = m.disc_number;
    np.disc_count = m.total_disc_count;
    np.series_name = text(m.series_name.as_ref());
    np.season = m.season_number;
    np.episode = m.episode_number;
    np.radio_station = text(m.radio_station_name.as_ref());
    np.media_type = m.media_type.and_then(|v| MediaType::try_from(v).ok());
    np.media_sub_type = m
        .media_sub_type
        .and_then(|v| MediaSubType::try_from(v).ok());
    np.is_live = m.is_always_live;
    np.is_advertisement = m.is_advertisement;
    np.is_explicit = m.is_explicit_item;
    np.content_rating = text(m.localized_content_rating.as_ref());
    np.in_wish_list = m.is_in_wish_list;
    np.lyrics_available = m.lyrics_available;
    np.chapter_count = m.chapter_count;
    np.language_options_available = m.language_options_available;
    np.audio_format.clone_from(&m.active_format);
}

/// Fields from `TVRAdditionalMetadata` in an archived info dictionary.
/// The Apple TV app sends season, episode, genre and rating only there.
#[derive(Debug, Default, PartialEq)]
struct AdditionalMetadata {
    season: Option<i32>,
    episode: Option<i32>,
    subtitle: Option<String>,
    genre: Option<String>,
    content_rating: Option<String>,
}

impl AdditionalMetadata {
    /// `None` if `data` is not an archive with `TVRAdditionalMetadata`.
    fn parse(data: &[u8]) -> Option<Self> {
        let archive = bplist::decode(data).ok()?;
        let objects = archive.get("$objects")?.as_array()?;
        let root = archive.get("$top")?.get("root")?;
        let extra = archived_entry(objects, root, "TVRAdditionalMetadata")?;
        let get = |key| archived_entry(objects, extra, key);
        let number = |key| {
            get(key).and_then(|v| match v {
                bplist::Value::String(s) => s.parse().ok(),
                _ => v.as_i64().and_then(|n| i32::try_from(n).ok()),
            })
        };
        let string = |key| {
            get(key)
                .and_then(bplist::Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        };
        Some(Self {
            season: number("avkt/com.apple.avkit.seasonNumber"),
            episode: number("avkt/com.apple.avkit.episodeNumber"),
            subtitle: string("mdta/com.apple.hls.episode-title"),
            genre: string("mdta/com.apple.hls.genre"),
            content_rating: string("mdta/com.apple.hls.rating-display-name"),
        })
    }

    /// Copies the fields to `np`. Fields that are already set are kept.
    fn copy_to(&self, np: &mut NowPlaying) {
        if np.season.is_some()
            && np.episode.is_some()
            && np.subtitle.is_some()
            && np.genre.is_some()
            && np.content_rating.is_some()
        {
            return;
        }
        np.season = np.season.or(self.season);
        np.episode = np.episode.or(self.episode);
        if np.subtitle.is_none() {
            np.subtitle.clone_from(&self.subtitle);
        }
        if np.genre.is_none() {
            np.genre.clone_from(&self.genre);
        }
        if np.content_rating.is_none() {
            np.content_rating.clone_from(&self.content_rating);
        }
        // The title of an episode is the series name.
        if np.series_name.is_none() && np.episode.is_some() {
            np.series_name.clone_from(&np.title);
        }
    }
}

/// Value for `key` in an archived `NSDictionary`, with UID references resolved.
fn archived_entry<'v, 'a>(
    objects: &'v [bplist::Value<'a>],
    dict: &'v bplist::Value<'a>,
    key: &str,
) -> Option<&'v bplist::Value<'a>> {
    let resolve = |v| bplist::resolve(objects, v);
    let dict = resolve(dict)?;
    let keys = dict.get("NS.keys")?.as_array()?;
    let values = dict.get("NS.objects")?.as_array()?;
    let i = keys
        .iter()
        .position(|k| resolve(k).and_then(bplist::Value::as_str) == Some(key))?;
    resolve(values.get(i)?)
}

fn enabled(commands: &[CommandInfo]) -> Vec<Command> {
    commands
        .iter()
        .filter(|c| c.enabled != Some(false))
        .filter_map(|c| Command::try_from(c.command?).ok())
        .collect()
}

/// The entry for `cmd`: the first enabled one, else the first one.
fn command_info(commands: &[CommandInfo], cmd: Command) -> Option<&CommandInfo> {
    let mut entries = commands.iter().filter(|c| c.command == Some(cmd as i32));
    let first = entries.next()?;
    if first.enabled != Some(false) {
        return Some(first);
    }
    entries.find(|c| c.enabled != Some(false)).or(Some(first))
}

fn mode(
    commands: &[CommandInfo],
    cmd: Command,
    f: impl Fn(&CommandInfo) -> Option<i32>,
) -> Option<i32> {
    command_info(commands, cmd).and_then(f)
}

#[cfg(test)]
mod tests {
    use ratv_codec::time::system_time;

    use super::*;
    use crate::Payload;
    use crate::envelope::test_envelope;
    use crate::proto::{PlaybackQueue, SupportedCommands};

    fn env<P: Payload>(p: &P) -> Envelope {
        test_envelope(p, None)
    }

    #[test]
    fn additional_metadata() {
        let data = include_bytes!("../testdata/tv_app_info.bplist");
        let mut np = NowPlaying {
            title: Some("Slow Horses".into()),
            genre: Some("Drama".into()),
            ..NowPlaying::default()
        };
        AdditionalMetadata::parse(data).unwrap().copy_to(&mut np);
        assert_eq!(np.season, Some(1));
        assert_eq!(np.episode, Some(1));
        assert_eq!(np.series_name.as_deref(), Some("Slow Horses"));
        assert_eq!(np.subtitle.as_deref(), Some("Failure\u{2019}s Contagious"));
        assert_eq!(np.content_rating.as_deref(), Some("12+"));
        // Values from the metadata are kept.
        assert_eq!(np.genre.as_deref(), Some("Drama"));

        assert_eq!(AdditionalMetadata::parse(b"not a plist"), None);
    }

    /// Archived info dictionary with `entries` in `TVRAdditionalMetadata`.
    fn info_archive(entries: Vec<(&'static str, bplist::Value<'static>)>) -> bytes::Bytes {
        use bplist::Value as P;
        let (keys, values): (Vec<_>, Vec<_>) =
            entries.into_iter().map(|(k, v)| (P::from(k), v)).unzip();
        let dict = |keys, values| {
            P::Dict(vec![
                ("NS.keys".into(), P::Array(keys)),
                ("NS.objects".into(), P::Array(values)),
            ])
        };
        P::Dict(vec![
            ("$top".into(), P::Dict(vec![("root".into(), P::Uid(1))])),
            (
                "$objects".into(),
                P::Array(vec![
                    P::from("$null"),
                    dict(vec![P::from("TVRAdditionalMetadata")], vec![P::Uid(2)]),
                    dict(keys, values),
                ]),
            ),
        ])
        .encode()
        .into()
    }

    #[test]
    fn null_additional_metadata_is_not_set() {
        use bplist::Value as P;
        let data = info_archive(vec![
            ("avkt/com.apple.avkit.seasonNumber", P::Int(2)),
            ("avkt/com.apple.avkit.episodeNumber", P::Uid(0)),
            ("mdta/com.apple.hls.episode-title", P::Uid(0)),
            ("mdta/com.apple.hls.genre", P::from("Drama")),
        ]);
        assert_eq!(
            AdditionalMetadata::parse(&data),
            Some(AdditionalMetadata {
                season: Some(2),
                genre: Some("Drama".into()),
                ..AdditionalMetadata::default()
            })
        );
        // `$null` in place of the dictionary.
        let data: bytes::Bytes = P::Dict(vec![
            ("$top".into(), P::Dict(vec![("root".into(), P::Uid(0))])),
            ("$objects".into(), P::Array(vec![P::from("$null")])),
        ])
        .encode()
        .into();
        assert_eq!(AdditionalMetadata::parse(&data), None);
    }

    #[test]
    fn additional_metadata_follows_the_items() {
        use bplist::Value as P;
        let season = |n| info_archive(vec![("avkt/com.apple.avkit.seasonNumber", P::Int(n))]);
        let with_info = |title: &str, data: Option<bytes::Bytes>| {
            let mut item = item("a", title);
            item.metadata.as_mut().unwrap().now_playing_info_data = data;
            item
        };
        let update = |item: ContentItem| UpdateContentItemMessage {
            player_path: path("com.apple.TVMusic", None),
            content_items: vec![item],
        };
        let queue = |item: ContentItem| SetStateMessage {
            player_path: path("com.apple.TVMusic", None),
            playback_queue: Some(PlaybackQueue {
                location: Some(0),
                content_items: vec![item],
                ..Default::default()
            }),
            ..Default::default()
        };
        let mut s = NowPlayingState::new();
        set_client(&mut s, "com.apple.TVMusic");
        s.apply(&env(&queue(with_info("Show", Some(season(1))))))
            .unwrap();
        assert_eq!(s.now_playing().season, Some(1));

        // An update with a new dictionary replaces the values.
        s.apply(&env(&update(with_info("Show", Some(season(2))))))
            .unwrap();
        assert_eq!(s.now_playing().season, Some(2));
        // An update without a dictionary keeps them.
        s.apply(&env(&update(with_info("Other", None)))).unwrap();
        let np = s.now_playing();
        assert_eq!(np.title.as_deref(), Some("Other"));
        assert_eq!(np.season, Some(2));
        // A dictionary that cannot be read removes them.
        let bad = bytes::Bytes::from_static(b"not a plist");
        s.apply(&env(&update(with_info("Other", Some(bad)))))
            .unwrap();
        assert_eq!(s.now_playing().season, None);

        // A new queue reads the dictionary of the new item.
        s.apply(&env(&queue(with_info("Show", Some(season(3))))))
            .unwrap();
        assert_eq!(s.now_playing().season, Some(3));
        s.apply(&env(&queue(item("b", "Movie")))).unwrap();
        assert_eq!(s.now_playing().season, None);

        // Two items: the values follow the location.
        let named = |id: &str, n| {
            let mut item = item(id, "Show");
            item.metadata.as_mut().unwrap().now_playing_info_data = Some(season(n));
            item
        };
        let two = |location| SetStateMessage {
            player_path: path("com.apple.TVMusic", None),
            playback_queue: Some(PlaybackQueue {
                location: Some(location),
                content_items: vec![named("a", 4), named("b", 5)],
                ..Default::default()
            }),
            ..Default::default()
        };
        s.apply(&env(&two(0))).unwrap();
        assert_eq!(s.now_playing().season, Some(4));
        s.apply(&env(&two(1))).unwrap();
        assert_eq!(s.now_playing().season, Some(5));
        // An update for an item that is not the current one changes nothing.
        s.apply(&env(&update(named("a", 6)))).unwrap();
        assert_eq!(s.now_playing().season, Some(5));
        s.apply(&env(&two(0))).unwrap();
        assert_eq!(s.now_playing().season, Some(4));

        // An update gives metadata to an item that has none.
        let mut bare = item("c", "Show");
        bare.metadata = None;
        s.apply(&env(&queue(bare))).unwrap();
        assert_eq!(s.now_playing().season, None);
        s.apply(&env(&update(named("c", 7)))).unwrap();
        assert_eq!(s.now_playing().season, Some(7));
    }

    #[test]
    fn item_update_replaces_alternative_formats() {
        let update = |codec: u32| {
            let mut item = item("a", "Song");
            item.metadata.as_mut().unwrap().alternative_formats = vec![proto::AudioFormat {
                codec: Some(codec),
                ..Default::default()
            }];
            UpdateContentItemMessage {
                player_path: path("com.apple.TVMusic", None),
                content_items: vec![item],
            }
        };
        let mut s = NowPlayingState::new();
        set_client(&mut s, "com.apple.TVMusic");
        let msg = SetStateMessage {
            player_path: path("com.apple.TVMusic", None),
            playback_queue: Some(PlaybackQueue {
                location: Some(0),
                content_items: vec![item("a", "Song")],
                ..Default::default()
            }),
            ..Default::default()
        };
        s.apply(&env(&msg)).unwrap();
        let formats = |s: &NowPlayingState| {
            let meta = s.clients[0].players[0].metadata().unwrap();
            meta.alternative_formats
                .iter()
                .map(|f| f.codec)
                .collect::<Vec<_>>()
        };
        assert_eq!(formats(&s), []);
        s.apply(&env(&update(1))).unwrap();
        assert_eq!(formats(&s), [Some(1)]);
        s.apply(&env(&update(2))).unwrap();
        assert_eq!(formats(&s), [Some(2)]);
        // An update without formats keeps the list.
        let mut title = update(3);
        title.content_items[0]
            .metadata
            .as_mut()
            .unwrap()
            .alternative_formats
            .clear();
        s.apply(&env(&title)).unwrap();
        assert_eq!(formats(&s), [Some(2)]);
    }

    #[test]
    fn remove_player_of_unknown_client_adds_no_client() {
        let mut s = NowPlayingState::new();
        let rm = RemovePlayerMessage {
            player_path: path("unknown", Some("p1")),
        };
        s.apply(&env(&rm)).unwrap();
        assert!(s.clients.is_empty());

        // A known client stays, without the player.
        let mut msg = playing();
        msg.player_path = path("tv", Some("p1"));
        s.apply(&env(&msg)).unwrap();
        assert_eq!(s.clients[0].players.len(), 1);
        s.apply(&env(&rm)).unwrap();
        assert_eq!(s.clients[0].players.len(), 1);
        let rm = RemovePlayerMessage {
            player_path: path("tv", Some("p1")),
        };
        s.apply(&env(&rm)).unwrap();
        assert_eq!(s.clients.len(), 1);
        assert!(s.clients[0].players.is_empty());
    }

    #[test]
    fn known_duration_is_above_zero() {
        let mut np = NowPlaying::default();
        assert_eq!(np.known_duration(), None);
        for (duration, known) in [(0.0, None), (-1.0, None), (0.5, Some(0.5))] {
            np.duration = Some(duration);
            assert_eq!(np.known_duration(), known);
        }
    }

    #[test]
    fn playback_speeds() {
        let mut np = NowPlaying::default();
        assert_eq!(np.playback_speeds(), [] as [f32; 0]);
        np.supported_rates = vec![1.0];
        assert_eq!(np.playback_speeds(), [] as [f32; 0]);
        // Close to 1.0 counts as 1.0, as in `is_playback_speed`.
        np.supported_rates = vec![1.0001, 0.999];
        assert_eq!(np.playback_speeds(), [] as [f32; 0]);
        // Rates within 0.01 count as one speed.
        np.supported_rates = vec![1.25, 1.255];
        assert_eq!(np.playback_speeds(), [1.0, 1.25]);
        // A listed speed close to 0 does not make 0 a speed.
        np.supported_rates = vec![0.005];
        assert!(!np.is_playback_speed(0.0));
        np.supported_rates = vec![-2.0, 2.0, 0.5, 96.0, 1.5, 0.0, 1.25];
        assert_eq!(np.playback_speeds(), [0.5, 1.0, 1.25, 1.5, 2.0]);
    }

    #[test]
    fn accepts_rate() {
        let mut np = NowPlaying {
            commands: vec![Command::ChangePlaybackRate],
            ..Default::default()
        };
        assert!(!np.accepts_rate(1.0));
        // Fast forward and rewind rates only, as in the Apple TV app: 1.0 and 1.5 are not listed.
        np.supported_rates = vec![-96.0, -48.0, -24.0, -8.0, 8.0, 24.0, 48.0, 96.0];
        assert!(np.accepts_rate(8.0));
        assert!(np.accepts_rate(-24.0));
        assert!(!np.accepts_rate(1.0));
        assert!(!np.accepts_rate(1.5));
        // 1.0 counts when the app lists other normal speeds.
        np.supported_rates = vec![0.5, 1.5, 2.0];
        assert!(np.accepts_rate(1.0));
        assert_eq!(np.listed_rate(1.505), Some(1.5));
        assert_eq!(np.listed_rate(1.0), Some(1.0));
        assert_eq!(np.listed_rate(1.25), None);
        // The closest listed rate.
        np.supported_rates = vec![1.245, 1.25];
        assert_eq!(np.listed_rate(1.25), Some(1.25));
        assert!(!np.accepts_rate(0.0));
        // A rate close to 1.0 alone does not make 1.0 a speed.
        np.supported_rates = vec![1.005];
        assert_eq!(np.listed_rate(0.993), None);
        np.supported_rates = vec![1.0];
        assert!(np.accepts_rate(1.0));
        assert!(!np.accepts_rate(1.5));
        np.supported_rates = vec![1.0, 1.5];
        assert!(np.accepts_rate(1.0) && np.accepts_rate(1.5));
        // Agrees with `playback_speeds` for a speed close to 0.
        np.supported_rates = vec![0.005];
        assert!(np.playback_speeds().iter().all(|&r| np.accepts_rate(r)));
        // Not sent when the command is not enabled.
        np.commands.clear();
        assert_eq!(np.listed_rate(0.005), None);
    }

    #[test]
    fn subtitles_auto() {
        let mut np = NowPlaying::default();
        assert!(!np.subtitles_auto());
        let option = |tag: &str| LanguageOption {
            r#type: Some(LanguageType::Legible as i32),
            language_tag: Some(tag.into()),
            ..Default::default()
        };
        np.subtitle_language = Some(option("sv"));
        assert!(!np.subtitles_auto());
        np.subtitle_language = Some(option(AUTO_LANGUAGE));
        assert!(np.subtitles_auto());
        assert!(option(AUTO_LANGUAGE).is_auto());
        assert!(!option("sv").is_auto());
    }

    #[allow(
        clippy::unnecessary_wraps,
        reason = "most callers set an `Option` field"
    )]
    fn path(bundle: &str, player: Option<&str>) -> Option<PlayerPath> {
        Some(PlayerPath {
            origin: None,
            client: Some(NowPlayingClient {
                bundle_identifier: Some(bundle.into()),
                display_name: Some("Music".into()),
                ..Default::default()
            }),
            player: player.map(|id| NowPlayingPlayer {
                identifier: Some(id.into()),
                ..Default::default()
            }),
        })
    }

    #[test]
    fn chapter_duration_not_negative() {
        let chapter = |start| {
            let mut c = item("c", "Chapter");
            let m = c.metadata.as_mut().unwrap();
            m.start_time = Some(start);
            m.duration = None;
            c
        };
        let mut current = item("a", "Live");
        // Duration 0, as for a live stream, and starts out of order.
        current.metadata.as_mut().unwrap().duration = Some(0.0);
        current.sections = vec![chapter(50.0), chapter(10.0)];
        let mut np = NowPlaying::default();
        copy_item(&current, &mut np);
        let durations: Vec<_> = np.chapters.iter().map(|c| c.duration).collect();
        assert_eq!(durations, [None, None]);
        // The last chapter needs an item length above 0.
        current.sections = vec![chapter(0.0)];
        copy_item(&current, &mut np);
        assert_eq!(np.chapters[0].duration, None);
        // A sent duration below 0 is computed instead.
        current.metadata.as_mut().unwrap().duration = Some(100.0);
        current.sections[0].metadata.as_mut().unwrap().duration = Some(-5.0);
        copy_item(&current, &mut np);
        assert_eq!(np.chapters[0].duration, Some(100.0));
    }

    fn item(id: &str, title: &str) -> ContentItem {
        ContentItem {
            identifier: Some(id.into()),
            metadata: Some(ContentItemMetadata {
                title: Some(title.into()),
                duration: Some(200.0),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    fn set_client(s: &mut NowPlayingState, bundle: &str) {
        let msg = SetNowPlayingClientMessage {
            client: path(bundle, None).unwrap().client,
        };
        assert!(s.apply(&env(&msg)).unwrap());
    }

    fn playing() -> SetStateMessage {
        SetStateMessage {
            player_path: path("com.apple.TVMusic", None),
            playback_state: Some(PlaybackState::Playing as i32),
            playback_state_timestamp: Some(100.0),
            now_playing_info: Some(NowPlayingInfo {
                artist: Some("Artist".into()),
                elapsed_time: Some(10.0),
                timestamp: Some(1000.0),
                playback_rate: Some(1.0),
                ..Default::default()
            }),
            supported_commands: Some(SupportedCommands {
                supported_commands: vec![
                    CommandInfo {
                        command: Some(Command::Play as i32),
                        ..Default::default()
                    },
                    CommandInfo {
                        command: Some(Command::Pause as i32),
                        enabled: Some(false),
                        ..Default::default()
                    },
                    CommandInfo {
                        command: Some(Command::ChangeShuffleMode as i32),
                        shuffle_mode: Some(proto::shuffle_mode::Enum::Songs as i32),
                        ..Default::default()
                    },
                ],
            }),
            playback_queue: Some(PlaybackQueue {
                location: Some(0),
                content_items: vec![item("a", "Song")],
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[test]
    fn artwork_id() {
        let mut s = NowPlayingState::new();
        set_client(&mut s, "com.apple.TVMusic");
        let mut msg = playing();
        assert!(s.apply(&env(&msg)).unwrap());
        assert_eq!(s.now_playing().artwork_id, None);

        let item = &mut msg.playback_queue.as_mut().unwrap().content_items[0];
        item.artwork_data = Some(bytes::Bytes::from_static(b"image"));
        let meta = item.metadata.as_mut().unwrap();
        meta.artwork_available = Some(true);
        assert!(s.apply(&env(&msg)).unwrap());
        assert_eq!(s.now_playing().artwork_id.as_deref(), Some("a"));

        let meta = msg.playback_queue.as_mut().unwrap().content_items[0]
            .metadata
            .as_mut()
            .unwrap();
        meta.artwork_identifier = Some("art-1".into());
        meta.artwork_url = Some("https://example.com/a.jpg".into());
        assert!(s.apply(&env(&msg)).unwrap());
        let np = s.now_playing();
        assert_eq!(np.artwork_id.as_deref(), Some("art-1"));
        assert_eq!(np.artwork_url.as_deref(), Some("https://example.com/a.jpg"));
        assert_eq!(
            np.artwork_url_sized(300, 300).as_deref(),
            Some("https://example.com/a.jpg")
        );
        let templated = NowPlaying {
            artwork_id: Some("https://img.example.com/cover.jpg/{w}x{h}{c}.{f}".into()),
            ..NowPlaying::default()
        };
        assert_eq!(
            templated.artwork_url_sized(500, 0).as_deref(),
            Some("https://img.example.com/cover.jpg/500x500bb.jpg")
        );
        assert_eq!(
            templated.artwork_url_sized(0, 300).as_deref(),
            Some("https://img.example.com/cover.jpg/300x300bb.jpg")
        );
        assert_eq!(
            templated.artwork_url_sized(0, 0).as_deref(),
            Some("https://img.example.com/cover.jpg/600x600bb.jpg")
        );
        assert_eq!(
            templated.artwork_url_sized(400, 300).as_deref(),
            Some("https://img.example.com/cover.jpg/400x300bb.jpg")
        );
        assert_eq!(NowPlaying::default().artwork_url_sized(1, 1), None);
        // The state does not keep image data.
        let player = s.active_client().unwrap().active().unwrap();
        assert_eq!(player.item().unwrap().artwork_data, None);
    }

    #[test]
    fn set_state() {
        let mut s = NowPlayingState::new();
        assert_eq!(s.now_playing(), NowPlaying::default());
        set_client(&mut s, "com.apple.TVMusic");
        assert!(s.apply(&env(&playing())).unwrap());

        let np = s.now_playing();
        assert_eq!(s.active_app(), Some("com.apple.TVMusic"));
        assert_eq!(np.app_name.as_deref(), Some("Music"));
        assert_eq!(np.state, Some(PlaybackState::Playing));
        assert_eq!(np.title.as_deref(), Some("Song"));
        assert_eq!(np.artist.as_deref(), Some("Artist"));
        assert_eq!(np.duration, Some(200.0));
        assert_eq!(np.shuffle, Some(proto::shuffle_mode::Enum::Songs));
        assert!(np.supports(Command::Play));
        assert!(!np.supports(Command::Pause));
        assert_eq!(np.position(1005.0), Some(15.0));
        assert_eq!(np.position(5000.0), Some(200.0));
        let nan_ts = NowPlaying {
            elapsed_timestamp: Some(f64::NAN),
            ..np.clone()
        };
        assert_eq!(nan_ts.position(5000.0), np.elapsed);
        let nan_elapsed = NowPlaying {
            elapsed: Some(f64::NAN),
            ..np.clone()
        };
        assert_eq!(nan_elapsed.position(5000.0), None);
        // Without a timestamp, the elapsed time is limited too.
        for (elapsed, position) in [(500.0, 200.0), (-3.0, 0.0)] {
            let fixed = NowPlaying {
                elapsed: Some(elapsed),
                elapsed_timestamp: None,
                ..np.clone()
            };
            assert_eq!(fixed.position(5000.0), Some(position));
        }
        // Finite input that overflows: `None`, also with a duration.
        let overflow = NowPlaying {
            elapsed_timestamp: Some(-1.7e308),
            rate: Some(2.0),
            ..np.clone()
        };
        assert_eq!(overflow.position(5000.0), None);
        // Also when it overflows below 0.
        let backward = NowPlaying {
            rate: Some(-2.0),
            ..overflow
        };
        assert_eq!(backward.position(5000.0), None);
        assert_eq!(np.position(f64::NAN), None);
    }

    #[test]
    fn position_at() {
        let np = NowPlaying {
            elapsed: Some(10.0),
            elapsed_timestamp: Some(100.0),
            rate: Some(1.0),
            duration: Some(20.0),
            ..NowPlaying::default()
        };
        let at = |secs: f64| system_time(secs).unwrap();
        assert_eq!(np.position_at(at(105.0)), Some(15.0));
        assert_eq!(np.position_at(at(200.0)), Some(20.0));
        // A time before 2001 is a negative MRP time.
        let early = NowPlaying {
            elapsed_timestamp: Some(-10.0),
            ..np
        };
        let before = at(-5.0);
        assert_eq!(early.position_at(before), Some(15.0));
    }

    #[test]
    fn position_free_fn() {
        let pos = |ts, rate, now| position(Some(10.0), ts, rate, Some(20.0), now);
        assert_eq!(pos(Some(100.0), Some(1.0), 105.0), Some(15.0));
        // A timestamp after `now` does not move the position back.
        assert_eq!(pos(Some(100.0), Some(1.0), 95.0), Some(10.0));
        assert_eq!(pos(Some(100.0), Some(-1.0), 95.0), Some(10.0));
        // Values that are not finite are missing.
        assert_eq!(pos(Some(100.0), Some(f32::NAN), 105.0), Some(10.0));
        assert_eq!(pos(Some(f64::INFINITY), Some(1.0), 105.0), Some(10.0));
        assert_eq!(pos(None, Some(1.0), 105.0), Some(10.0));
        assert_eq!(pos(Some(100.0), None, 105.0), Some(10.0));
        // A `now` that is not finite gives `None`, also without a timestamp.
        for now in [f64::NEG_INFINITY, f64::INFINITY, f64::NAN] {
            assert_eq!(pos(Some(100.0), Some(1.0), now), None, "{now}");
            assert_eq!(pos(None, None, now), None, "{now}");
        }
        assert_eq!(position(Some(f64::NAN), None, None, None, 0.0), None);
        assert_eq!(position(None, Some(1.0), Some(1.0), None, 0.0), None);
        // A duration of 0 or below, or one that is not finite, is no limit.
        assert_eq!(position(Some(30.0), None, None, Some(0.0), 0.0), Some(30.0));
        assert_eq!(
            position(Some(30.0), None, None, Some(f64::NAN), 0.0),
            Some(30.0)
        );
        assert_eq!(pos(Some(100.0), Some(1.0), 200.0), Some(20.0));
        assert_eq!(pos(Some(100.0), Some(-1.0), 200.0), Some(0.0));
    }

    #[test]
    fn same_rate() {
        assert!(super::same_rate(1.0, 1.009));
        assert!(!super::same_rate(1.0, 1.02));
        assert!(!super::same_rate(f32::NAN, f32::NAN));
        assert!(!super::same_rate(f32::INFINITY, f32::INFINITY));
    }

    #[test]
    fn listed() {
        let mut np = NowPlaying::default();
        assert_eq!(np.listed(Command::Play), None);
        np.commands = vec![Command::Pause];
        assert_eq!(np.listed(Command::Pause), Some(true));
        assert_eq!(np.listed(Command::Play), Some(false));
        assert_eq!(super::listed(&[], Command::Play), None);
    }

    #[test]
    fn skip_interval() {
        let mut np = NowPlaying::default();
        assert_eq!(np.skip_interval(true), DEFAULT_SKIP_INTERVAL);
        np.skip_forward_interval = Some(30.0);
        np.skip_backward_interval = Some(15.0);
        assert_eq!(np.skip_interval(true), 30.0);
        assert_eq!(np.skip_interval(false), 15.0);
        for bad in [
            0.0,
            -0.0,
            -5.0,
            1e-40,
            1e-50,
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::from(f32::MAX) * 2.0,
        ] {
            np.skip_backward_interval = Some(bad);
            assert_eq!(np.skip_interval(false), DEFAULT_SKIP_INTERVAL, "{bad}");
            assert_eq!(super::skip_interval(Some(bad)), DEFAULT_SKIP_INTERVAL);
        }
        for good in [f64::from(f32::MIN_POSITIVE), f64::from(f32::MAX)] {
            np.skip_backward_interval = Some(good);
            assert_eq!(np.skip_interval(false), good);
            assert_eq!(super::skip_interval(Some(good)), good);
        }
        assert_eq!(super::skip_interval(None), DEFAULT_SKIP_INTERVAL);
    }

    #[test]
    fn rates_and_ratings() {
        let mut s = NowPlayingState::new();
        set_client(&mut s, "com.apple.TVMusic");
        let mut msg = playing();
        let infos = &mut msg.supported_commands.as_mut().unwrap().supported_commands;
        infos.push(CommandInfo {
            command: Some(Command::ChangePlaybackRate as i32),
            supported_rates: vec![0.5, 1.0, 1.5, 2.0],
            ..Default::default()
        });
        infos.push(CommandInfo {
            command: Some(Command::LikeTrack as i32),
            active: Some(true),
            ..Default::default()
        });
        infos.push(CommandInfo {
            command: Some(Command::RateTrack as i32),
            minimum_rating: Some(0.0),
            maximum_rating: Some(5.0),
            ..Default::default()
        });
        assert!(s.apply(&env(&msg)).unwrap());
        let np = s.now_playing();
        assert_eq!(np.supported_rates, [0.5, 1.0, 1.5, 2.0]);
        assert_eq!(np.liked, Some(true));
        assert_eq!(np.disliked, None);
        assert_eq!(np.rating_range, Some((0.0, 5.0)));
    }

    #[test]
    fn duplicate_commands() {
        let mut s = NowPlayingState::new();
        set_client(&mut s, "com.apple.TVMusic");
        let mut msg = playing();
        let infos = &mut msg.supported_commands.as_mut().unwrap().supported_commands;
        let rates = |enabled, supported_rates| CommandInfo {
            command: Some(Command::ChangePlaybackRate as i32),
            enabled,
            supported_rates,
            ..Default::default()
        };
        let interval = |enabled, interval| CommandInfo {
            command: Some(Command::SkipForward as i32),
            enabled,
            preferred_intervals: vec![interval],
            ..Default::default()
        };
        let repeat = |enabled, mode: proto::repeat_mode::Enum| CommandInfo {
            command: Some(Command::ChangeRepeatMode as i32),
            enabled,
            repeat_mode: Some(mode as i32),
            ..Default::default()
        };
        infos.extend([
            rates(Some(false), vec![8.0]),
            rates(None, vec![1.0, 1.5]),
            rates(Some(true), vec![2.0]),
            interval(Some(false), 10.0),
            interval(Some(true), 15.0),
            repeat(Some(false), proto::repeat_mode::Enum::One),
            repeat(None, proto::repeat_mode::Enum::All),
        ]);
        assert!(s.apply(&env(&msg)).unwrap());
        let np = s.now_playing();
        assert_eq!(np.supported_rates, [1.0, 1.5]);
        assert_eq!(np.listed_rate(1.5), Some(1.5));
        assert_eq!(np.skip_forward_interval, Some(15.0));
        assert_eq!(np.repeat, Some(proto::repeat_mode::Enum::All));

        // All entries disabled: the first one.
        let infos = &mut msg.supported_commands.as_mut().unwrap().supported_commands;
        infos.retain(|c| c.command != Some(Command::SkipForward as i32));
        infos.extend([interval(Some(false), 10.0), interval(Some(false), 15.0)]);
        assert!(s.apply(&env(&msg)).unwrap());
        assert_eq!(s.now_playing().skip_forward_interval, Some(10.0));
    }

    #[test]
    fn extra_metadata() {
        let mut s = NowPlayingState::new();
        set_client(&mut s, "com.apple.TVMusic");
        let mut msg = playing();
        let queue = msg.playback_queue.as_mut().unwrap();
        let meta = queue.content_items[0].metadata.as_mut().unwrap();
        meta.composer = Some("Bach".into());
        meta.track_number = Some(3);
        meta.total_track_count = Some(12);
        meta.media_type = Some(MediaType::Audio as i32);
        meta.media_sub_type = Some(MediaSubType::Music as i32);
        meta.chapter_count = Some(4);
        meta.active_format = Some(proto::AudioFormat {
            spatialized: Some(true),
            ..Default::default()
        });
        msg.now_playing_info.as_mut().unwrap().is_always_live = Some(true);
        assert!(s.apply(&env(&msg)).unwrap());
        let np = s.now_playing();
        assert_eq!(np.composer.as_deref(), Some("Bach"));
        assert_eq!((np.track_number, np.track_count), (Some(3), Some(12)));
        assert_eq!(np.media_type, Some(MediaType::Audio));
        assert_eq!(np.media_sub_type, Some(MediaSubType::Music));
        assert_eq!(np.chapter_count, Some(4));
        assert_eq!(np.audio_format.unwrap().spatialized, Some(true));
        // The metadata has no value, so it comes from the now playing info.
        assert_eq!(np.is_live, Some(true));
    }

    #[test]
    fn empty_text_and_four_cc() {
        let mut s = NowPlayingState::new();
        set_client(&mut s, "com.apple.TVMusic");
        let mut msg = playing();
        let queue = msg.playback_queue.as_mut().unwrap();
        queue.content_items[0].metadata.as_mut().unwrap().composer = Some(String::new());
        assert!(s.apply(&env(&msg)).unwrap());
        assert_eq!(s.now_playing().composer, None);
        assert_eq!(four_cc(1_700_997_939), "ec+3");
    }

    fn language(kind: LanguageType, tag: &str) -> LanguageOption {
        LanguageOption {
            r#type: Some(kind as i32),
            language_tag: Some(tag.into()),
            ..Default::default()
        }
    }

    /// Item `id` with a section and a value in each field that the state
    /// does not read. `info` is the info plist of the item.
    fn item_with_unused_data(id: &str, info: &'static [u8]) -> ContentItem {
        let unused = || Some(bytes::Bytes::from_static(b"unused"));
        let images = || {
            vec![proto::DataArtwork {
                image_data: unused(),
                ..Default::default()
            }]
        };
        let fill = |item: &mut ContentItem, info: &'static [u8]| {
            item.artwork_data = unused();
            item.data_artworks = images();
            item.animated_artwork_preview_frames = images();
            item.animated_artworks = vec![proto::AnimatedArtwork {
                frames: images(),
                ..Default::default()
            }];
            item.lyrics = Some(proto::LyricsItem {
                token: Some(proto::LyricsToken {
                    user_data: unused(),
                    ..Default::default()
                }),
                ..Default::default()
            });
            let m = item.metadata.as_mut().unwrap();
            m.purchase_info_data = unused();
            m.app_metrics_data = unused();
            m.user_info_data = unused();
            m.device_specific_user_info_data = unused();
            m.collection_info_data = unused();
            m.current_playback_date_data = unused();
            m.artwork_url_templates_data = unused();
            m.transition_info_data = unused();
            m.now_playing_info_data = Some(bytes::Bytes::from_static(info));
        };
        let mut section = item("section", "Chapter");
        fill(&mut section, b"section info");
        let mut item = item(id, "Show");
        fill(&mut item, info);
        item.sections = vec![section];
        item
    }

    /// Checks that `item` and its section hold none of the data that
    /// `item_with_unused_data` adds, except the info plist of `item`.
    fn assert_no_unused_data(item: &ContentItem) {
        let section = &item.sections[0];
        for i in [item, section] {
            assert_eq!(i.artwork_data, None);
            assert_eq!(i.data_artworks, []);
            assert_eq!(i.animated_artwork_preview_frames, []);
            assert_eq!(i.animated_artworks, []);
            let token = i.lyrics.as_ref().unwrap().token.as_ref().unwrap();
            assert_eq!(token.user_data, None);
            let m = i.metadata.as_ref().unwrap();
            let unused = [
                &m.purchase_info_data,
                &m.app_metrics_data,
                &m.user_info_data,
                &m.device_specific_user_info_data,
                &m.collection_info_data,
                &m.current_playback_date_data,
                &m.artwork_url_templates_data,
                &m.transition_info_data,
            ];
            assert_eq!(unused, [&None; 8]);
        }
        assert_eq!(
            section.metadata.as_ref().unwrap().now_playing_info_data,
            None
        );
    }

    #[test]
    fn stored_items_do_not_hold_the_receive_buffer() {
        let queue = |item: ContentItem| SetStateMessage {
            player_path: path("com.apple.TVMusic", None),
            now_playing_info: Some(NowPlayingInfo {
                artwork_data_digest: Some(bytes::Bytes::from_static(b"digest")),
                ..Default::default()
            }),
            playback_queue: Some(PlaybackQueue {
                location: Some(0),
                content_items: vec![item],
                ..Default::default()
            }),
            ..Default::default()
        };
        let update = |item: ContentItem| UpdateContentItemMessage {
            player_path: path("com.apple.TVMusic", None),
            content_items: vec![item],
        };
        let stored = |s: &NowPlayingState| s.clients[0].players[0].items[0].clone();
        // The stored info plist and true if it is a slice of the payload of `e`.
        let info = |s: &NowPlayingState, e: &Envelope| {
            let data = s.clients[0].players[0].info_data().unwrap().clone();
            let buffer = e.payload_bytes().unwrap().as_ptr_range();
            let inside = buffer.contains(&data.as_ptr());
            (data, inside)
        };
        let mut s = NowPlayingState::new();
        set_client(&mut s, "com.apple.TVMusic");

        // A queue: the info plist is a copy.
        let e = env(&queue(item_with_unused_data("a", b"info 1")));
        s.apply(&e).unwrap();
        assert_no_unused_data(&stored(&s));
        let (first, inside) = info(&s, &e);
        assert_eq!((&first[..], inside), (&b"info 1"[..], false));
        let player = &s.clients[0].players[0];
        assert_eq!(player.info.as_ref().unwrap().artwork_data_digest, None);

        // The same info plist again: the stored bytes are used again.
        s.apply(&env(&queue(item_with_unused_data("a", b"info 1"))))
            .unwrap();
        assert_no_unused_data(&stored(&s));
        assert_eq!(
            s.clients[0].players[0].info_data().unwrap().as_ptr(),
            first.as_ptr()
        );
        s.apply(&env(&update(item_with_unused_data("a", b"info 1"))))
            .unwrap();
        assert_no_unused_data(&stored(&s));
        assert_eq!(
            s.clients[0].players[0].info_data().unwrap().as_ptr(),
            first.as_ptr()
        );

        // An update with a new info plist.
        let e = env(&update(item_with_unused_data("a", b"info 2")));
        s.apply(&e).unwrap();
        assert_no_unused_data(&stored(&s));
        let (data, inside) = info(&s, &e);
        assert_eq!((&data[..], inside), (&b"info 2"[..], false));

        // An update for an item that has no metadata.
        let mut bare = item("b", "Show");
        bare.metadata = None;
        s.apply(&env(&queue(bare))).unwrap();
        let e = env(&update(item_with_unused_data("b", b"info 3")));
        s.apply(&e).unwrap();
        assert_no_unused_data(&stored(&s));
        let (data, inside) = info(&s, &e);
        assert_eq!((&data[..], inside), (&b"info 3"[..], false));
    }

    #[test]
    fn stored_commands_do_not_hold_the_receive_buffer() {
        let unused = || Some(bytes::Bytes::from_static(b"unused"));
        let dictionary = || {
            Some(proto::Dictionary {
                pair: vec![proto::KeyValuePair {
                    key: "key".into(),
                    value: proto::Value {
                        data_value: unused(),
                        ..Default::default()
                    },
                }],
            })
        };
        // Two commands. With `fill`, each has a value in each field that the
        // state does not read.
        let commands = |first: Command, fill: bool| {
            let info = |command: Command, enabled| {
                let mut c = CommandInfo {
                    command: Some(command as i32),
                    enabled: Some(enabled),
                    ..Default::default()
                };
                if fill {
                    c.proactive_command_options = Some(proto::CommandOptions {
                        playback_session: unused(),
                        ..Default::default()
                    });
                    c.dialog_options = dictionary();
                    c.playback_session_requirements = dictionary();
                }
                c
            };
            Some(SupportedCommands {
                supported_commands: vec![info(first, true), info(Command::Stop, false)],
            })
        };
        let defaults = |fill| SetDefaultSupportedCommandsMessage {
            player_path: path("com.apple.TVMusic", None),
            supported_commands: commands(Command::Play, fill),
            ..Default::default()
        };
        let state = |fill| SetStateMessage {
            player_path: path("com.apple.TVMusic", None),
            supported_commands: commands(Command::Pause, fill),
            ..Default::default()
        };
        let assert_no_unused_data = |stored: &[CommandInfo]| {
            assert_eq!(stored.len(), 2);
            for c in stored {
                assert_eq!(c.proactive_command_options, None);
                assert_eq!(c.dialog_options, None);
                assert_eq!(c.playback_session_requirements, None);
            }
        };
        let mut s = NowPlayingState::new();
        let mut plain = NowPlayingState::new();
        set_client(&mut s, "com.apple.TVMusic");
        set_client(&mut plain, "com.apple.TVMusic");

        s.apply(&env(&defaults(true))).unwrap();
        plain.apply(&env(&defaults(false))).unwrap();
        assert_no_unused_data(&s.clients[0].default_commands);
        assert_eq!(s.now_playing().commands, [Command::Play]);
        assert_eq!(s.now_playing(), plain.now_playing());

        s.apply(&env(&state(true))).unwrap();
        plain.apply(&env(&state(false))).unwrap();
        assert_no_unused_data(&s.clients[0].players[0].commands);
        assert_eq!(s.now_playing().commands, [Command::Pause]);
        assert_eq!(s.now_playing(), plain.now_playing());
    }

    #[test]
    fn details_kept_after_pushed_queue() {
        let mut s = NowPlayingState::new();
        set_client(&mut s, "com.apple.TVMusic");
        // Reply to `playback_queue_details`: details and next items.
        let mut msg = playing();
        let mut current = item("a", "Movie");
        current.info = Some("About".into());
        current.available_language_options = vec![proto::LanguageOptionGroup {
            language_options: vec![
                language(LanguageType::Audible, "en"),
                language(LanguageType::Legible, "sv"),
            ],
            ..Default::default()
        }];
        current.current_language_options = vec![language(LanguageType::Legible, "sv")];
        let chapter = |id, start| {
            let mut c = item(id, "Chapter");
            let m = c.metadata.as_mut().unwrap();
            m.start_time = Some(start);
            m.duration = None;
            c
        };
        current.sections = vec![chapter("c1", 0.0), chapter("c2", 50.0)];
        // A duration that is not finite is computed from the next start.
        current.sections[0].metadata.as_mut().unwrap().duration = Some(f64::NAN);
        msg.playback_queue.as_mut().unwrap().content_items =
            vec![current, item("b", "Next"), item("c", "Last")];
        assert!(s.apply(&env(&msg)).unwrap());
        assert_eq!(s.item_id(), Some("a"));

        // Pushed update: only the current item, without details.
        assert!(s.apply(&env(&playing())).unwrap());
        let np = s.now_playing();
        assert_eq!(np.description.as_deref(), Some("About"));
        assert_eq!(np.audio_languages, [language(LanguageType::Audible, "en")]);
        assert_eq!(
            np.subtitle_languages,
            [language(LanguageType::Legible, "sv")]
        );
        assert_eq!(
            np.subtitle_language,
            Some(language(LanguageType::Legible, "sv"))
        );
        assert_eq!(np.audio_language, None);
        let chapters: Vec<_> = np.chapters.iter().map(|c| (c.start, c.duration)).collect();
        // The item is 200 s long.
        assert_eq!(
            chapters,
            [(Some(0.0), Some(50.0)), (Some(50.0), Some(150.0))]
        );
        let next: Vec<_> = np.up_next.iter().map(|i| i.id.as_deref()).collect();
        assert_eq!(next, [Some("b"), Some("c")]);

        // A new item drops the old next items.
        let mut msg = playing();
        msg.playback_queue.as_mut().unwrap().content_items = vec![item("b", "Next")];
        assert!(s.apply(&env(&msg)).unwrap());
        let np = s.now_playing();
        assert_eq!(np.up_next, []);
        assert_eq!(np.audio_languages, []);
        assert_eq!(s.item_id(), Some("b"));
    }

    #[test]
    fn current_auto_subtitles_not_added() {
        let sv = language(LanguageType::Legible, "sv");
        let auto = language(LanguageType::Legible, AUTO_LANGUAGE);
        let mut s = NowPlayingState::new();
        set_client(&mut s, "com.apple.TVMusic");
        let mut msg = playing();
        let current = &mut msg.playback_queue.as_mut().unwrap().content_items[0];
        current.available_language_options = vec![proto::LanguageOptionGroup {
            language_options: vec![sv.clone()],
            ..Default::default()
        }];
        current.current_language_options = vec![auto.clone()];
        assert!(s.apply(&env(&msg)).unwrap());
        let on = s.now_playing();
        // The list holds only what the device lists.
        assert_eq!(on.subtitle_languages, std::slice::from_ref(&sv));
        assert_eq!(on.subtitle_language, Some(auto.clone()));
        assert_eq!(on.subtitle_state(), Some(SubtitleState::Auto));
        assert_eq!(on.subtitle_language_index(), None);

        // Another current option changes the snapshot, and back.
        let update = |options: Vec<LanguageOption>| UpdateContentItemMessage {
            player_path: path("com.apple.TVMusic", None),
            content_items: vec![ContentItem {
                identifier: Some("a".into()),
                current_language_options: options,
                ..Default::default()
            }],
        };
        s.apply(&env(&update(vec![sv.clone()]))).unwrap();
        let off = s.now_playing();
        assert_eq!(off.subtitle_languages, std::slice::from_ref(&sv));
        assert_ne!(off, on);
        s.apply(&env(&update(vec![auto.clone()]))).unwrap();
        assert_eq!(s.now_playing(), on);

        // An automatic option that the device lists stays in the list.
        let mut np = NowPlaying::default();
        let mut item = item("a", "Movie");
        item.available_language_options = vec![proto::LanguageOptionGroup {
            language_options: vec![auto.clone(), sv.clone()],
            ..Default::default()
        }];
        item.current_language_options = vec![auto.clone()];
        copy_item(&item, &mut np);
        assert_eq!(np.subtitle_languages, [auto, sv]);
        assert_eq!(np.subtitle_language_index(), Some(0));
        // An automatic audio option.
        let mut np = NowPlaying::default();
        let audio = language(LanguageType::Audible, AUTO_LANGUAGE);
        item.available_language_options.clear();
        item.current_language_options = vec![audio.clone()];
        copy_item(&item, &mut np);
        assert_eq!(np.subtitle_languages, []);
        assert_eq!(np.audio_languages, []);
        assert_eq!(np.audio_language, Some(audio));
    }

    #[test]
    fn chapter_starts() {
        let np = NowPlaying {
            chapters: [0.0, 100.0, 200.0]
                .map(|s| Chapter {
                    start: Some(s),
                    ..Default::default()
                })
                .to_vec(),
            ..Default::default()
        };
        assert_eq!(np.next_chapter_start(50.0), Some(100.0));
        assert_eq!(np.next_chapter_start(100.2), Some(200.0));
        assert_eq!(np.next_chapter_start(250.0), None);
        assert_eq!(np.previous_chapter_start(150.0), Some(100.0));
        assert_eq!(np.previous_chapter_start(101.0), Some(0.0));
        assert_eq!(np.previous_chapter_start(1.0), None);
    }

    #[test]
    fn chapter_jumps() {
        let mut np = NowPlaying {
            chapters: [10.0, 100.0, 200.0]
                .map(|s| Chapter {
                    start: Some(s),
                    ..Default::default()
                })
                .to_vec(),
            elapsed: Some(150.0),
            elapsed_timestamp: Some(0.0),
            rate: Some(0.0),
            ..Default::default()
        };
        assert_eq!(np.next_chapter_jump(0.0), Some(ChapterJump::Seek(200.0)));
        assert_eq!(
            np.previous_chapter_jump(0.0),
            Some(ChapterJump::Seek(100.0))
        );
        assert!(np.can_next_chapter(0.0));
        // Not finite `now` gives no position.
        assert_eq!(np.next_chapter_jump(f64::NAN), None);
        assert!(!np.can_previous_chapter(f64::NAN));
        // Before the first chapter start, the previous jump goes to 0.
        np.elapsed = Some(5.0);
        assert_eq!(np.previous_chapter_jump(0.0), Some(ChapterJump::Seek(0.0)));
        // After the last chapter start, there is no next chapter.
        np.elapsed = Some(250.0);
        assert_eq!(np.next_chapter_jump(0.0), None);
        assert!(!np.can_next_chapter(0.0));
        // A listed command wins, also without a position.
        np.commands = vec![Command::NextChapter, Command::PreviousChapter];
        np.elapsed = None;
        assert_eq!(np.next_chapter_jump(0.0), Some(ChapterJump::Command));
        assert_eq!(np.previous_chapter_jump(0.0), Some(ChapterJump::Command));
        // Each command counts on its own.
        np.commands = vec![Command::NextChapter];
        np.elapsed = Some(150.0);
        assert_eq!(np.next_chapter_jump(0.0), Some(ChapterJump::Command));
        assert_eq!(
            np.previous_chapter_jump(0.0),
            Some(ChapterJump::Seek(100.0))
        );
        np.commands.clear();
        // In the first 3 s of the first chapter, the previous jump goes to 0.
        np.elapsed = Some(12.0);
        assert_eq!(np.previous_chapter_jump(0.0), Some(ChapterJump::Seek(0.0)));
        // Chapters without a start: no next start, the previous jump goes to 0.
        np.chapters = vec![Chapter::default()];
        assert_eq!(np.next_chapter_jump(0.0), None);
        assert_eq!(np.previous_chapter_jump(0.0), Some(ChapterJump::Seek(0.0)));
        // The free functions give the same.
        let pos = np.position(0.0);
        assert_eq!(
            previous_chapter_jump(&np.commands, &np.chapters, pos),
            Some(ChapterJump::Seek(0.0))
        );
        assert_eq!(next_chapter_jump(&np.commands, &np.chapters, pos), None);
        // Without chapters and without the command, nothing works.
        np.chapters.clear();
        np.elapsed = Some(5.0);
        assert!(!np.can_next_chapter(0.0));
        assert!(!np.can_previous_chapter(0.0));
        assert_eq!(previous_chapter_jump(&[], &[], None), None);
    }

    #[test]
    fn chapter_index_method() {
        let chapter = |start| Chapter {
            start,
            ..Default::default()
        };
        let mut np = NowPlaying {
            chapters: vec![
                chapter(Some(10.0)),
                chapter(None),
                chapter(Some(100.0)),
                chapter(Some(200.0)),
            ],
            ..Default::default()
        };
        // Before the first chapter.
        assert_eq!(np.chapter_index(5.0), None);
        // NaN position.
        assert_eq!(np.chapter_index(f64::NAN), None);
        assert_eq!(np.chapter_index(9.0), Some(0));
        assert_eq!(np.chapter_index(50.0), Some(0));
        // A seek to a chapter start can land just before it.
        assert_eq!(np.chapter_index(99.5), Some(2));
        assert_eq!(np.chapter_index(98.9), Some(0));
        assert_eq!(np.chapter_index(250.0), Some(3));
        assert_eq!(np.chapter_index(f64::INFINITY), Some(3));
        // Agrees with the next and previous chapter starts.
        for pos in [9.0, 50.0, 98.9, 99.0, 99.5, 101.0, 104.0, 199.5, 250.0] {
            let i = np.chapter_index(pos).unwrap();
            let next = np.chapters[i + 1..].iter().find_map(|c| c.start);
            assert_eq!(np.next_chapter_start(pos), next, "{pos}");
            let start = np.chapters[i].start.unwrap();
            if pos > start + 3.0 {
                assert_eq!(np.previous_chapter_start(pos), Some(start), "{pos}");
            }
        }
        // Out of order: chapters after a higher start are not used.
        np.chapters = vec![chapter(Some(0.0)), chapter(Some(50.0)), chapter(Some(20.0))];
        assert_eq!(np.chapter_index(30.0), Some(0));
        np.chapters.clear();
        assert_eq!(np.chapter_index(30.0), None);
    }

    /// The free functions work on slices without a `NowPlaying`.
    #[test]
    fn slice_functions() {
        let chapter = |start| Chapter {
            start: Some(start),
            ..Default::default()
        };
        let chapters = [chapter(0.0), chapter(60.0), chapter(120.0)];
        assert_eq!(chapter_index(&chapters, 70.0), Some(1));
        assert_eq!(next_chapter_start(&chapters, 70.0), Some(120.0));
        assert_eq!(previous_chapter_start(&chapters, 70.0), Some(60.0));
        assert_eq!(previous_chapter_start(&chapters, 62.0), Some(0.0));
        assert_eq!(chapter_index(&[], 70.0), None);

        let sv = LanguageOption {
            identifier: Some("3".into()),
            ..language(LanguageType::Legible, "sv")
        };
        let auto = language(LanguageType::Legible, AUTO_LANGUAGE);
        let options = [sv.clone(), auto.clone()];
        assert_eq!(language_index(&options, &auto), Some(1));
        assert_eq!(language_index(&options, &sv), Some(0));
        assert_eq!(language_index(&[], &sv), None);
    }

    #[test]
    fn language_index_method() {
        let tagged = |kind, tag: &str, id: &str| LanguageOption {
            identifier: Some(id.into()),
            display_name: Some(tag.to_uppercase()),
            ..language(kind, tag)
        };
        let mut np = NowPlaying {
            audio_languages: vec![
                tagged(LanguageType::Audible, "en", "1"),
                tagged(LanguageType::Audible, "sv", "2"),
            ],
            ..Default::default()
        };
        assert_eq!(np.audio_language_index(), None);
        // The current option has the same identifier, but other fields differ.
        np.audio_language = Some(LanguageOption {
            identifier: Some("2".into()),
            ..Default::default()
        });
        assert_eq!(np.audio_language_index(), Some(1));
        // No identifier: an equal entry.
        np.audio_languages = vec![
            language(LanguageType::Audible, "en"),
            language(LanguageType::Audible, "sv"),
        ];
        np.audio_language = Some(language(LanguageType::Audible, "sv"));
        assert_eq!(np.audio_language_index(), Some(1));
        // No identifier: an entry with one is not equal.
        np.audio_languages[1].identifier = Some("y".into());
        assert_eq!(np.audio_language_index(), None);
        // An entry without identifier does not match a current option with one.
        np.audio_language = Some(LanguageOption {
            identifier: Some("z".into()),
            ..language(LanguageType::Audible, "en")
        });
        np.audio_languages[0].identifier = None;
        assert_eq!(np.audio_language_index(), None);
        // No match.
        np.audio_language = Some(language(LanguageType::Audible, "de"));
        assert_eq!(np.audio_language_index(), None);
        // An automatic audio option matches the first automatic entry.
        np.audio_languages
            .push(tagged(LanguageType::Audible, AUTO_LANGUAGE, "a"));
        np.audio_language = Some(tagged(LanguageType::Audible, AUTO_LANGUAGE, "b"));
        assert_eq!(np.audio_language_index(), Some(2));

        let sv = tagged(LanguageType::Legible, "sv", "3");
        let auto = language(LanguageType::Legible, AUTO_LANGUAGE);
        np.subtitle_languages = vec![sv.clone(), auto.clone()];
        np.subtitle_language = Some(auto.clone());
        assert_eq!(np.subtitle_language_index(), Some(1));
        // A listed automatic entry that differs from the current option.
        np.subtitle_language = Some(LanguageOption {
            identifier: Some("auto".into()),
            display_name: Some("Auto".into()),
            ..auto
        });
        assert_eq!(np.subtitle_language_index(), Some(1));
        np.subtitle_language = Some(sv);
        assert_eq!(np.subtitle_language_index(), Some(0));
        np.subtitle_language = None;
        assert_eq!(np.subtitle_language_index(), None);
    }

    #[test]
    fn subtitle_state() {
        let sv = LanguageOption {
            identifier: Some("3".into()),
            ..language(LanguageType::Legible, "sv")
        };
        let auto = language(LanguageType::Legible, AUTO_LANGUAGE);
        let mut np = NowPlaying::default();
        assert_eq!(np.subtitle_state(), None);
        np.subtitle_languages = vec![sv];
        assert_eq!(np.subtitle_state(), Some(SubtitleState::Off));
        np.subtitle_language = Some(LanguageOption {
            identifier: Some("3".into()),
            ..Default::default()
        });
        assert_eq!(np.subtitle_state(), Some(SubtitleState::Track(0)));
        np.captions_enabled = Some(true);
        assert_eq!(np.subtitle_state(), Some(SubtitleState::Track(0)));
        // Companion says that no subtitles show.
        np.captions_enabled = Some(false);
        assert_eq!(np.subtitle_state(), Some(SubtitleState::Off));
        // Automatic subtitles do not always show.
        np.subtitle_languages.push(auto.clone());
        np.subtitle_language = Some(auto);
        assert_eq!(np.subtitle_state(), Some(SubtitleState::Auto));
        np.captions_enabled = None;
        assert_eq!(np.subtitle_state(), Some(SubtitleState::Auto));
        // On, but the track is not in the list.
        np.subtitle_language = Some(language(LanguageType::Legible, "de"));
        assert_eq!(np.subtitle_state(), None);
        // Companion says that subtitles show, but no current option is known.
        np.subtitle_language = None;
        np.captions_enabled = Some(true);
        assert_eq!(np.subtitle_state(), None);
        // The free function gives the same results.
        let options = &np.subtitle_languages;
        assert_eq!(super::subtitle_state(options, None, Some(true)), None);
        assert_eq!(
            super::subtitle_state(options, None, None),
            Some(SubtitleState::Off)
        );
        assert_eq!(
            super::subtitle_state(options, options.last(), Some(false)),
            Some(SubtitleState::Auto)
        );
        assert_eq!(
            super::subtitle_state(options, options.first(), None),
            Some(SubtitleState::Track(0))
        );
        assert_eq!(super::subtitle_state(&[], options.first(), None), None);
    }

    #[test]
    fn artwork_mime_type() {
        let mut np = NowPlaying::default();
        assert_eq!(np.artwork_mime_type(), None);
        for (data, mime) in [
            (&b"\xff\xd8\xff\xe0"[..], Some("image/jpeg")),
            (b"\x89PNG\r\n", Some("image/png")),
            (b"RIFF\0\0\0\0WEBPVP8", Some("image/webp")),
            (b"GIF89a", None),
            (b"", None),
        ] {
            np.artwork_data = Some(bytes::Bytes::from_static(data));
            assert_eq!(np.artwork_mime_type(), mime);
        }
    }

    #[test]
    fn reply_without_path_updates_active_player() {
        let mut s = NowPlayingState::new();
        set_client(&mut s, "com.apple.TVMusic");
        assert!(s.apply(&env(&playing())).unwrap());
        let mut reply = SetStateMessage {
            playback_queue: playing().playback_queue,
            ..Default::default()
        };
        reply.playback_queue.as_mut().unwrap().content_items[0].info = Some("About".into());
        assert!(s.apply(&env(&reply)).unwrap());
        assert_eq!(s.now_playing().description.as_deref(), Some("About"));
    }

    #[test]
    fn rate_changes_state() {
        let mut s = NowPlayingState::new();
        set_client(&mut s, "com.apple.TVMusic");
        let mut msg = playing();
        msg.now_playing_info.as_mut().unwrap().playback_rate = Some(0.0);
        s.apply(&env(&msg)).unwrap();
        assert_eq!(s.now_playing().state, Some(PlaybackState::Paused));
        assert_eq!(s.now_playing().position(2000.0), Some(10.0));

        // Paused with rate 1: the rate is 0, so the position stays.
        msg.playback_state = Some(PlaybackState::Paused as i32);
        msg.now_playing_info.as_mut().unwrap().playback_rate = Some(1.0);
        s.apply(&env(&msg)).unwrap();
        assert_eq!(s.now_playing().state, Some(PlaybackState::Paused));
        assert_eq!(s.now_playing().rate, Some(0.0));
        assert_eq!(s.now_playing().position(2000.0), Some(10.0));
        msg.playback_state = Some(PlaybackState::Playing as i32);

        msg.playback_state_timestamp = Some(101.0);
        msg.now_playing_info.as_mut().unwrap().playback_rate = Some(2.0);
        s.apply(&env(&msg)).unwrap();
        assert_eq!(s.now_playing().state, Some(PlaybackState::Seeking));

        // Without a list of speeds, 1.5 is a normal speed.
        msg.now_playing_info.as_mut().unwrap().playback_rate = Some(1.5);
        s.apply(&env(&msg)).unwrap();
        assert_eq!(s.now_playing().state, Some(PlaybackState::Playing));

        // With a list, 2.0 is a normal speed too.
        let infos = &mut msg.supported_commands.as_mut().unwrap().supported_commands;
        infos.push(CommandInfo {
            command: Some(Command::ChangePlaybackRate as i32),
            supported_rates: vec![0.5, 1.0, 2.0],
            ..Default::default()
        });
        msg.now_playing_info.as_mut().unwrap().playback_rate = Some(2.0);
        s.apply(&env(&msg)).unwrap();
        assert_eq!(s.now_playing().state, Some(PlaybackState::Playing));

        // A rate or position that is not finite is not known.
        let info = msg.now_playing_info.as_mut().unwrap();
        info.playback_rate = Some(f32::NAN);
        info.elapsed_time = Some(f64::NAN);
        info.timestamp = Some(f64::INFINITY);
        s.apply(&env(&msg)).unwrap();
        assert_eq!(s.now_playing().rate, None);
        assert_eq!(s.now_playing().elapsed, None);
        assert_eq!(s.now_playing().elapsed_timestamp, None);
        assert_eq!(s.now_playing().state, Some(PlaybackState::Playing));
        // A metadata value is used instead, if there is one.
        let item = &mut msg.playback_queue.as_mut().unwrap().content_items[0];
        let meta = item.metadata.as_mut().unwrap();
        meta.playback_rate = Some(1.0);
        meta.elapsed_time = Some(5.0);
        meta.elapsed_time_timestamp = Some(1000.0);
        s.apply(&env(&msg)).unwrap();
        assert_eq!(s.now_playing().rate, Some(1.0));
        assert_eq!(s.now_playing().elapsed, Some(5.0));
        assert_eq!(s.now_playing().elapsed_timestamp, Some(1000.0));
    }

    /// The Apple TV app sends state Playing with item rate 0 while a video
    /// plays, and no now playing info.
    #[test]
    fn playing_with_metadata_rate_zero() {
        let mut s = NowPlayingState::new();
        set_client(&mut s, "com.apple.TVMusic");
        let mut msg = playing();
        msg.now_playing_info = None;
        let meta = msg.playback_queue.as_mut().unwrap().content_items[0]
            .metadata
            .as_mut()
            .unwrap();
        meta.playback_rate = Some(0.0);
        meta.elapsed_time = Some(176.0);
        meta.elapsed_time_timestamp = Some(1000.0);
        s.apply(&env(&msg)).unwrap();
        assert_eq!(s.now_playing().state, Some(PlaybackState::Playing));
        assert_eq!(s.now_playing().rate, Some(1.0));
        assert_eq!(s.now_playing().position(1010.0), Some(186.0));

        // The device sends no timestamp, so the position stays at elapsed.
        let meta = msg.playback_queue.as_mut().unwrap().content_items[0]
            .metadata
            .as_mut()
            .unwrap();
        meta.elapsed_time = Some(179.0);
        meta.elapsed_time_timestamp = None;
        s.apply(&env(&msg)).unwrap();
        assert_eq!(s.now_playing().rate, Some(1.0));
        assert_eq!(s.now_playing().position(1010.0), Some(179.0));
        // With a timestamp, the position moves only if the rate is not 0.
        msg.playback_queue.as_mut().unwrap().content_items[0]
            .metadata
            .as_mut()
            .unwrap()
            .elapsed_time_timestamp = Some(1000.0);

        // Paused with item rate 0 stays paused.
        msg.playback_state = Some(PlaybackState::Paused as i32);
        msg.playback_state_timestamp = Some(101.0);
        s.apply(&env(&msg)).unwrap();
        assert_eq!(s.now_playing().state, Some(PlaybackState::Paused));
        assert_eq!(s.now_playing().rate, Some(0.0));
        assert_eq!(s.now_playing().position(1010.0), Some(179.0));

        // An info block without a rate, or with a rate that is not finite.
        msg.playback_state = Some(PlaybackState::Playing as i32);
        msg.playback_state_timestamp = Some(102.0);
        for rate in [None, Some(f32::NAN)] {
            msg.now_playing_info = Some(NowPlayingInfo {
                playback_rate: rate,
                ..Default::default()
            });
            s.apply(&env(&msg)).unwrap();
            assert_eq!(s.now_playing().state, Some(PlaybackState::Playing));
            assert_eq!(s.now_playing().rate, Some(1.0));
        }

        // A now playing info rate of 0 still means paused.
        msg.now_playing_info = Some(NowPlayingInfo {
            playback_rate: Some(0.0),
            ..Default::default()
        });
        s.apply(&env(&msg)).unwrap();
        assert_eq!(s.now_playing().state, Some(PlaybackState::Paused));
        assert_eq!(s.now_playing().rate, Some(0.0));
    }

    #[test]
    fn non_finite_values_dropped() {
        let info = NowPlayingInfo {
            duration: Some(f64::NAN),
            elapsed_time: Some(f64::NAN),
            timestamp: Some(1.0),
            ..Default::default()
        };
        let meta = ContentItemMetadata {
            duration: Some(200.0),
            elapsed_time: Some(10.0),
            elapsed_time_timestamp: Some(f64::INFINITY),
            ..Default::default()
        };
        // With NaN in the info, the metadata value is used.
        assert_eq!(
            times(Some(&info), Some(&meta)),
            (Some(200.0), Some(10.0), None)
        );
        assert_eq!(times(Some(&info), None), (None, None, None));

        let mut np = NowPlaying {
            release_date: Some(f64::NAN),
            supported_rates: vec![f32::NAN, 1.5],
            skip_forward_interval: Some(f64::INFINITY),
            skip_backward_interval: Some(10.0),
            rating_range: Some((0.0, f32::NAN)),
            // A computed duration that overflowed.
            chapters: vec![Chapter {
                start: Some(5.0),
                duration: Some(f64::INFINITY),
                ..Default::default()
            }],
            up_next: vec![QueueItem {
                duration: Some(f64::NAN),
                ..Default::default()
            }],
            ..Default::default()
        };
        drop_non_finite(&mut np);
        assert_eq!(np.release_date, None);
        assert_eq!(np.supported_rates, [1.5]);
        assert_eq!(np.skip_forward_interval, None);
        assert_eq!(np.skip_backward_interval, Some(10.0));
        assert_eq!(np.rating_range, None);
        assert_eq!(
            (np.chapters[0].start, np.chapters[0].duration),
            (Some(5.0), None)
        );
        assert_eq!(np.up_next[0].duration, None);
        // Equal to itself, so a new message with the same data is no change.
        assert_eq!(np, np.clone());
    }

    #[test]
    fn playback_speed() {
        let fallback: &[f32] = &[];
        for (rate, normal) in [
            (1.0, true),
            (1.005, true),
            (0.5, true),
            (1.5, true),
            (1.995, true),
            (2.0, false),
            (8.0, false),
            (-2.0, false),
            (-1.0, false),
            (f32::NAN, true),
        ] {
            assert_eq!(is_playback_speed(rate, fallback), normal, "{rate}");
        }
        // Only 1.0 and fast forward and rewind speeds listed: as without a list.
        assert!(is_playback_speed(1.5, &[1.0, 8.0, -2.0]));
        let listed = &[0.5, 1.0, 1.25, 2.0, 8.0];
        for (rate, normal) in [
            (1.0, true),
            (0.5, true),
            (1.25, true),
            (2.0, true),
            (1.5, false),
            (8.0, false),
            (-2.0, false),
        ] {
            assert_eq!(is_playback_speed(rate, listed), normal, "{rate}");
        }
        let np = NowPlaying {
            supported_rates: listed.to_vec(),
            ..NowPlaying::default()
        };
        assert!(np.is_playback_speed(2.0));
        assert!(!np.is_playback_speed(1.5));
    }

    #[test]
    fn player_without_item() {
        let mut s = NowPlayingState::new();
        assert_eq!(s.player_without_item(), None);
        set_client(&mut s, "app");
        // No player yet.
        assert_eq!(s.player_without_item(), None);
        let paused = SetStateMessage {
            player_path: path("app", None),
            playback_state: Some(PlaybackState::Paused as i32),
            ..Default::default()
        };
        s.apply(&env(&paused)).unwrap();
        assert_eq!(
            s.player_without_item(),
            Some(PlayerRef {
                bundle_id: "app",
                player_id: DEFAULT_PLAYER
            })
        );
        assert_eq!(s.now_playing().state, None);

        // The reply to `playback_queue_item` has no player path.
        let reply = SetStateMessage {
            playback_queue: playing().playback_queue,
            ..Default::default()
        };
        s.apply(&env(&reply)).unwrap();
        assert_eq!(s.player_without_item(), None);
        let np = s.now_playing();
        assert_eq!(np.state, Some(PlaybackState::Paused));
        assert_eq!(np.title.as_deref(), Some("Song"));
        assert_eq!(s.item_id(), Some("a"));
    }

    #[test]
    fn old_state_ignored() {
        let mut s = NowPlayingState::new();
        set_client(&mut s, "com.apple.TVMusic");
        s.apply(&env(&playing())).unwrap();
        let old = SetStateMessage {
            player_path: path("com.apple.TVMusic", None),
            playback_state: Some(PlaybackState::Stopped as i32),
            playback_state_timestamp: Some(50.0),
            ..Default::default()
        };
        s.apply(&env(&old)).unwrap();
        assert_eq!(s.now_playing().state, Some(PlaybackState::Playing));
    }

    #[test]
    fn paused_without_metadata_is_none() {
        let mut s = NowPlayingState::new();
        set_client(&mut s, "app");
        let msg = SetStateMessage {
            player_path: path("app", None),
            playback_state: Some(PlaybackState::Paused as i32),
            now_playing_info: Some(NowPlayingInfo {
                playback_rate: Some(1.0),
                ..Default::default()
            }),
            ..Default::default()
        };
        s.apply(&env(&msg)).unwrap();
        assert_eq!(s.now_playing().state, None);
        // Paused, so the rate is 0 also without a state.
        assert_eq!(s.now_playing().rate, Some(0.0));
        assert_eq!(rate_for(Some(PlaybackState::Stopped), Some(1.0)), Some(0.0));
        assert_eq!(rate_for(Some(PlaybackState::Playing), Some(1.5)), Some(1.5));
    }

    #[test]
    fn content_item_update_merges() {
        let mut s = NowPlayingState::new();
        set_client(&mut s, "com.apple.TVMusic");
        s.apply(&env(&playing())).unwrap();
        let update = UpdateContentItemMessage {
            player_path: path("com.apple.TVMusic", None),
            content_items: vec![
                ContentItem {
                    identifier: Some("a".into()),
                    metadata: Some(ContentItemMetadata {
                        album_name: Some("Album".into()),
                        genre: Some("Rock".into()),
                        ..Default::default()
                    }),
                    info: Some("info".into()),
                    ..Default::default()
                },
                item("unknown", "Other"),
            ],
        };
        s.apply(&env(&update)).unwrap();
        let np = s.now_playing();
        assert_eq!(np.title.as_deref(), Some("Song"));
        assert_eq!(np.album.as_deref(), Some("Album"));
        assert_eq!(np.genre.as_deref(), Some("Rock"));
    }

    #[test]
    fn active_client_from_player_without_client_message() {
        let mut s = NowPlayingState::new();
        let set_player = |s: &mut NowPlayingState, bundle: &str| {
            let msg = SetNowPlayingPlayerMessage {
                player_path: path(bundle, Some("p1")),
            };
            assert!(s.apply(&env(&msg)).unwrap());
        };
        let mut msg = playing();
        msg.player_path = path("tv", Some("p1"));
        s.apply(&env(&msg)).unwrap();
        assert_eq!(s.active_app(), None);

        set_player(&mut s, "tv");
        assert_eq!(s.active_app(), Some("tv"));
        assert_eq!(s.now_playing().state, Some(PlaybackState::Playing));

        // A switch to another app follows the player.
        set_player(&mut s, "other");
        assert_eq!(s.active_app(), Some("other"));

        // A player message without a bundle id is ignored.
        let msg = SetNowPlayingPlayerMessage {
            player_path: Some(PlayerPath {
                client: Some(NowPlayingClient::default()),
                ..Default::default()
            }),
        };
        s.apply(&env(&msg)).unwrap();
        assert_eq!(s.active_app(), Some("other"));

        // A removed client is set again by the next player message.
        let rm = RemoveClientMessage {
            client: path("other", None).unwrap().client,
        };
        s.apply(&env(&rm)).unwrap();
        assert_eq!(s.active_app(), None);
        set_player(&mut s, "other");
        assert_eq!(s.active_app(), Some("other"));

        // A client message without a bundle id keeps the fallback.
        let msg = SetNowPlayingClientMessage {
            client: Some(NowPlayingClient::default()),
        };
        s.apply(&env(&msg)).unwrap();
        set_player(&mut s, "tv");
        assert_eq!(s.active_app(), Some("tv"));

        // After a client message, only client messages set the active client.
        set_client(&mut s, "other");
        set_player(&mut s, "tv");
        assert_eq!(s.active_app(), Some("other"));
        // Also after the active client is removed.
        let rm = RemoveClientMessage {
            client: path("other", None).unwrap().client,
        };
        s.apply(&env(&rm)).unwrap();
        set_player(&mut s, "tv");
        assert_eq!(s.active_app(), None);
    }

    #[test]
    fn active_player_and_removal() {
        let mut s = NowPlayingState::new();
        set_client(&mut s, "tv");
        let mut msg = playing();
        msg.player_path = path("tv", Some("p1"));
        s.apply(&env(&msg)).unwrap();
        // Default player has no state yet.
        assert_eq!(s.now_playing().state, None);

        let set = SetNowPlayingPlayerMessage {
            player_path: path("tv", Some("p1")),
        };
        s.apply(&env(&set)).unwrap();
        assert_eq!(s.now_playing().state, Some(PlaybackState::Playing));

        let rm = RemovePlayerMessage {
            player_path: path("tv", Some("p1")),
        };
        s.apply(&env(&rm)).unwrap();
        assert_eq!(s.now_playing().state, None);

        let defaults = SetDefaultSupportedCommandsMessage {
            player_path: path("tv", None),
            supported_commands: Some(SupportedCommands {
                supported_commands: vec![CommandInfo {
                    command: Some(Command::Stop as i32),
                    ..Default::default()
                }],
            }),
            ..Default::default()
        };
        s.apply(&env(&defaults)).unwrap();
        assert!(s.now_playing().supports(Command::Stop));

        s.apply(&env(&UpdatePlayerMessage {
            player_path: path("tv", Some("p2")),
        }))
        .unwrap();
        s.apply(&env(&UpdateClientMessage {
            client: path("other", None).unwrap().client,
        }))
        .unwrap();

        let rm = RemoveClientMessage {
            client: path("tv", None).unwrap().client,
        };
        s.apply(&env(&rm)).unwrap();
        assert_eq!(s.active_app(), None);
        assert_eq!(s.now_playing(), NowPlaying::default());
    }

    #[test]
    fn unrelated_message() {
        let mut s = NowPlayingState::new();
        assert!(
            !s.apply(&env(&proto::SetConnectionStateMessage::default()))
                .unwrap()
        );
    }

    fn thin_client(bundle: &str) -> NowPlayingClient {
        NowPlayingClient {
            bundle_identifier: Some(bundle.into()),
            ..Default::default()
        }
    }

    fn full_client() -> NowPlayingClient {
        NowPlayingClient {
            process_identifier: Some(42),
            bundle_identifier: Some("app".into()),
            tint_color: Some(proto::Color {
                red: Some(0.5),
                green: Some(0.25),
                blue: Some(1.0),
                alpha: Some(1.0),
            }),
            display_name: Some("App".into()),
            icon_url: Some("https://example.com/icon.png".into()),
            ..Default::default()
        }
    }

    fn named_player(id: &str) -> NowPlayingPlayer {
        NowPlayingPlayer {
            identifier: Some(id.into()),
            ..Default::default()
        }
    }

    fn keep_client(s: &mut NowPlayingState, client: NowPlayingClient) {
        let msg = SetNowPlayingClientMessage {
            client: Some(client),
        };
        assert!(s.apply(&env(&msg)).unwrap());
    }

    fn keep_player(s: &mut NowPlayingState, client: NowPlayingClient, player: NowPlayingPlayer) {
        let msg = SetNowPlayingPlayerMessage {
            player_path: Some(PlayerPath {
                client: Some(client),
                player: Some(player),
                ..Default::default()
            }),
        };
        assert!(s.apply(&env(&msg)).unwrap());
    }

    /// A state message with the state Playing for this path.
    fn keep_state(
        s: &mut NowPlayingState,
        client: NowPlayingClient,
        player: Option<NowPlayingPlayer>,
    ) {
        let msg = SetStateMessage {
            player_path: Some(PlayerPath {
                client: Some(client),
                player,
                ..Default::default()
            }),
            playback_state: Some(PlaybackState::Playing as i32),
            ..Default::default()
        };
        assert!(s.apply(&env(&msg)).unwrap());
    }

    /// The kept client and player messages of the active player.
    fn kept(s: &NowPlayingState) -> (NowPlayingClient, Option<NowPlayingPlayer>) {
        let active = s.active_player().unwrap();
        (active.client.clone(), active.player.cloned())
    }

    #[test]
    fn active_player_gives_the_kept_messages() {
        let mut s = NowPlayingState::new();
        assert_eq!(s.active_player(), None);
        // A state for an app that is not active.
        keep_state(&mut s, thin_client("other"), None);
        assert_eq!(s.active_player(), None);

        keep_client(&mut s, full_client());
        assert_eq!(kept(&s), (full_client(), None));
        // A state whose path has no player: the client and no player.
        keep_state(&mut s, thin_client("app"), None);
        assert_eq!(kept(&s), (full_client(), None));

        keep_player(&mut s, thin_client("app"), named_player("player-1"));
        assert_eq!(kept(&s), (full_client(), Some(named_player("player-1"))));

        // It follows a change of the active app.
        keep_client(&mut s, thin_client("other"));
        assert_eq!(kept(&s), (thin_client("other"), None));
        keep_client(&mut s, thin_client("app"));
        assert_eq!(kept(&s), (full_client(), Some(named_player("player-1"))));
    }

    #[test]
    fn kept_client_merges_fields() {
        let mut s = NowPlayingState::new();
        keep_client(&mut s, full_client());
        // A path with only the bundle id keeps all fields.
        keep_state(&mut s, thin_client("app"), None);
        assert_eq!(kept(&s).0, full_client());
        // A new display name replaces only that field.
        let renamed = NowPlayingClient {
            display_name: Some("New".into()),
            ..thin_client("app")
        };
        s.apply(&env(&UpdateClientMessage {
            client: Some(renamed),
        }))
        .unwrap();
        let expected = NowPlayingClient {
            display_name: Some("New".into()),
            ..full_client()
        };
        assert_eq!(kept(&s).0, expected);
        assert_eq!(s.now_playing().app_name.as_deref(), Some("New"));
    }

    #[test]
    fn kept_repeated_fields_are_replaced_as_a_whole() {
        let mut s = NowPlayingState::new();
        let with = |entries: &[&str]| NowPlayingClient {
            extended_bundle_identifier_hierarchys: entries.iter().map(|&e| e.into()).collect(),
            ..thin_client("app")
        };
        keep_client(&mut s, with(&["a", "b"]));
        assert_eq!(kept(&s).0, with(&["a", "b"]));
        keep_client(&mut s, with(&["c"]));
        assert_eq!(kept(&s).0, with(&["c"]));
        // A client without entries keeps the list.
        keep_client(&mut s, thin_client("app"));
        assert_eq!(kept(&s).0, with(&["c"]));

        let sessions = |ids: &[i64]| NowPlayingPlayer {
            mx_session_i_ds: ids.to_vec(),
            ..named_player("player-1")
        };
        keep_player(&mut s, thin_client("app"), sessions(&[1, 2]));
        assert_eq!(kept(&s).1, Some(sessions(&[1, 2])));
        keep_player(&mut s, thin_client("app"), sessions(&[3]));
        assert_eq!(kept(&s).1, Some(sessions(&[3])));
        keep_player(&mut s, thin_client("app"), named_player("player-1"));
        assert_eq!(kept(&s).1, Some(sessions(&[3])));
    }

    #[test]
    fn kept_client_holds_only_what_ios_writes() {
        let cleared = [
            NowPlayingClient {
                process_identifier: Some(0),
                ..thin_client("app")
            },
            NowPlayingClient {
                process_identifier: Some(-1),
                ..thin_client("app")
            },
            NowPlayingClient {
                process_user_identifier: Some(0),
                ..thin_client("app")
            },
            NowPlayingClient {
                now_playing_visibility: Some(1),
                ..thin_client("app")
            },
            NowPlayingClient {
                is_empty_deprecated: Some(true),
                ..thin_client("app")
            },
        ];
        for client in cleared {
            let mut s = NowPlayingState::new();
            keep_client(&mut s, client.clone());
            assert_eq!(kept(&s).0, thin_client("app"), "{client:?}");
        }

        let mut s = NowPlayingState::new();
        let ids = NowPlayingClient {
            process_identifier: Some(42),
            process_user_identifier: Some(501),
            ..thin_client("app")
        };
        keep_client(&mut s, ids.clone());
        assert_eq!(kept(&s).0, ids);
        // A later process id of 0 and user id of 0 do not erase them.
        let version = s.active_player_version();
        let zero = NowPlayingClient {
            process_identifier: Some(0),
            process_user_identifier: Some(0),
            ..thin_client("app")
        };
        keep_client(&mut s, zero);
        assert_eq!(kept(&s).0, ids);
        assert_eq!(s.active_player_version(), version);
    }

    #[test]
    fn kept_player_holds_only_what_ios_writes() {
        let mut s = NowPlayingState::new();
        keep_client(&mut s, thin_client("app"));
        let default = NowPlayingPlayer {
            is_default_player: Some(true),
            audio_session_type: Some(0),
            ..named_player("player-1")
        };
        keep_player(&mut s, thin_client("app"), default);
        assert_eq!(kept(&s).1, Some(named_player("player-1")));
        let typed = NowPlayingPlayer {
            audio_session_type: Some(2),
            ..named_player("player-1")
        };
        keep_player(&mut s, thin_client("app"), typed.clone());
        assert_eq!(kept(&s).1, Some(typed.clone()));
        // A later type of 0 does not erase it.
        let zero = NowPlayingPlayer {
            audio_session_type: Some(0),
            ..named_player("player-1")
        };
        keep_player(&mut s, thin_client("app"), zero);
        assert_eq!(kept(&s).1, Some(typed));
    }

    #[test]
    fn player_without_identifier_is_not_kept() {
        let mut s = NowPlayingState::new();
        keep_client(&mut s, thin_client("app"));
        let unnamed = NowPlayingPlayer {
            display_name: Some("Player".into()),
            ..Default::default()
        };
        keep_state(&mut s, thin_client("app"), Some(unnamed));
        assert_eq!(kept(&s), (thin_client("app"), None));
        // The state of that player is kept under the default player.
        assert_eq!(s.now_playing().state, Some(PlaybackState::Playing));
        assert_eq!(s.clients[0].players[0].id, DEFAULT_PLAYER);
        assert_eq!(s.clients[0].players[0].message, None);
    }

    #[test]
    fn large_kept_messages_are_cut() {
        let cut = NowPlayingClient {
            display_name: Some("App".into()),
            ..thin_client("app")
        };
        // One client message of 5000 bytes.
        let mut s = NowPlayingState::new();
        let large = NowPlayingClient {
            icon_url: Some("u".repeat(5000)),
            ..full_client()
        };
        assert!(large.encoded_len() > 5000);
        keep_client(&mut s, large.clone());
        assert_eq!(kept(&s).0, cut);
        // The same message again is cut to the same form: no change.
        let version = s.active_player_version();
        keep_client(&mut s, large);
        assert_eq!(kept(&s).0, cut);
        assert_eq!(s.active_player_version(), version);

        // Two client messages below the limit that merge to 5000 bytes.
        let mut s = NowPlayingState::new();
        let first = NowPlayingClient {
            icon_url: Some("u".repeat(3000)),
            ..full_client()
        };
        let second = NowPlayingClient {
            parent_application_bundle_identifier: Some("p".repeat(2000)),
            ..thin_client("app")
        };
        assert!(first.encoded_len() < MAX_KEPT_LEN && second.encoded_len() < MAX_KEPT_LEN);
        keep_client(&mut s, first.clone());
        assert_eq!(kept(&s).0, first);
        let version = s.active_player_version();
        keep_client(&mut s, second);
        assert_eq!(kept(&s).0, cut);
        assert_ne!(s.active_player_version(), version);

        // A message of exactly the limit is kept.
        let mut s = NowPlayingState::new();
        let mut exact = thin_client("app");
        exact.icon_url = Some(String::new());
        let room = MAX_KEPT_LEN - exact.encoded_len();
        // The length of the text takes one byte more.
        exact.icon_url = Some("u".repeat(room - 1));
        assert_eq!(exact.encoded_len(), MAX_KEPT_LEN);
        keep_client(&mut s, exact.clone());
        assert_eq!(kept(&s).0, exact);

        // A player message of 5000 bytes is kept as its identifier.
        let large = NowPlayingPlayer {
            display_name: Some("Player".into()),
            icon_url: Some("u".repeat(5000)),
            ..named_player("player-1")
        };
        keep_player(&mut s, thin_client("app"), large);
        assert_eq!(kept(&s).1, Some(named_player("player-1")));
    }

    #[test]
    fn removed_client_and_player_leave_active_player() {
        let mut s = NowPlayingState::new();
        keep_client(&mut s, full_client());
        keep_player(&mut s, thin_client("app"), named_player("player-1"));
        assert_eq!(kept(&s).1, Some(named_player("player-1")));
        let version = s.active_player_version();
        let rm = RemovePlayerMessage {
            player_path: Some(PlayerPath {
                client: Some(thin_client("app")),
                player: Some(named_player("player-1")),
                ..Default::default()
            }),
        };
        s.apply(&env(&rm)).unwrap();
        assert_eq!(kept(&s), (full_client(), None));
        assert_ne!(s.active_player_version(), version);

        let version = s.active_player_version();
        let rm = RemoveClientMessage {
            client: Some(thin_client("app")),
        };
        s.apply(&env(&rm)).unwrap();
        assert_eq!(s.active_player(), None);
        assert_eq!(s.active_app(), None);
        assert_ne!(s.active_player_version(), version);
        // A client with the same bundle id starts without the old fields.
        keep_client(&mut s, thin_client("app"));
        assert_eq!(kept(&s), (thin_client("app"), None));
    }

    #[test]
    fn active_player_version_follows_the_result() {
        let mut s = NowPlayingState::new();
        let start = s.active_player_version();
        // A message of an app that is not active.
        keep_state(&mut s, full_client(), Some(named_player("player-1")));
        assert_eq!(s.active_player_version(), start);

        // A new active app.
        keep_client(&mut s, thin_client("app"));
        let app = s.active_player_version();
        assert_ne!(app, start);
        // A new active player.
        keep_player(&mut s, thin_client("app"), named_player("player-1"));
        let player = s.active_player_version();
        assert_ne!(player, app);

        // The same client and player again, in each kind of message.
        keep_client(&mut s, full_client());
        keep_player(&mut s, full_client(), named_player("player-1"));
        keep_state(&mut s, full_client(), Some(named_player("player-1")));
        assert_eq!(s.active_player_version(), player);
        // A message of an app that is not active, also a new one.
        keep_state(&mut s, thin_client("other"), Some(named_player("player-2")));
        let renamed_other = NowPlayingClient {
            display_name: Some("Other".into()),
            ..thin_client("other")
        };
        keep_state(&mut s, renamed_other, None);
        assert_eq!(s.active_player_version(), player);
        // A player of the active app that is not active.
        keep_state(&mut s, thin_client("app"), Some(named_player("player-2")));
        assert_eq!(s.active_player_version(), player);

        // A new display name of the active client.
        let renamed = NowPlayingClient {
            display_name: Some("New".into()),
            ..thin_client("app")
        };
        keep_state(&mut s, renamed, None);
        let name = s.active_player_version();
        assert_ne!(name, player);
        // A changed field of the active player.
        let typed = NowPlayingPlayer {
            audio_session_type: Some(2),
            ..named_player("player-1")
        };
        keep_state(&mut s, thin_client("app"), Some(typed));
        let field = s.active_player_version();
        assert_ne!(field, name);
        // Another active player.
        keep_player(&mut s, thin_client("app"), named_player("player-2"));
        let second = s.active_player_version();
        assert_ne!(second, field);

        // A removed active player.
        let rm = RemovePlayerMessage {
            player_path: Some(PlayerPath {
                client: Some(thin_client("app")),
                player: Some(named_player("player-2")),
                ..Default::default()
            }),
        };
        s.apply(&env(&rm)).unwrap();
        assert_ne!(s.active_player_version(), second);
        // A message that is no now playing message.
        let version = s.active_player_version();
        assert!(
            !s.apply(&env(&proto::SetConnectionStateMessage::default()))
                .unwrap()
        );
        assert_eq!(s.active_player_version(), version);
    }

    #[test]
    fn tint_color_is_compared_by_bits() {
        // Red, green, blue and alpha.
        type Rgba = [Option<f32>; 4];
        let bits = |c: Rgba| c.map(|v| v.map(f32::to_bits));
        let tinted = |[red, green, blue, alpha]: Rgba| NowPlayingClient {
            tint_color: Some(proto::Color {
                red,
                green,
                blue,
                alpha,
            }),
            ..thin_client("app")
        };
        // Sends the color and checks that the kept color has the bits that
        // were sent. True if the version changed.
        let send = |s: &mut NowPlayingState, color: Rgba| {
            let version = s.active_player_version();
            keep_client(s, tinted(color));
            let kept = s.active_player().unwrap().client.tint_color.unwrap();
            assert_eq!(
                bits([kept.red, kept.green, kept.blue, kept.alpha]),
                bits(color)
            );
            s.active_player_version() != version
        };
        let nan = f32::NAN;
        let other_nan = f32::from_bits(0x7fc0_0001);
        assert!(other_nan.is_nan());
        assert_ne!(nan.to_bits(), other_nan.to_bits());

        let mut s = NowPlayingState::new();
        keep_client(&mut s, thin_client("app"));
        // A color where the kept client has none counts.
        assert!(send(&mut s, [Some(nan), Some(0.25), None, Some(1.0)]));
        // The same NaN again, in a client and a state message: no change.
        assert!(!send(&mut s, [Some(nan), Some(0.25), None, Some(1.0)]));
        let version = s.active_player_version();
        keep_state(
            &mut s,
            tinted([Some(nan), Some(0.25), None, Some(1.0)]),
            None,
        );
        assert_eq!(s.active_player_version(), version);
        // A NaN with other bits counts.
        assert!(send(&mut s, [Some(other_nan), Some(0.25), None, Some(1.0)]));
        // Another value counts, the same value again does not.
        assert!(send(&mut s, [Some(0.0), Some(0.25), None, Some(1.0)]));
        assert!(!send(&mut s, [Some(0.0), Some(0.25), None, Some(1.0)]));
        // A change of the sign of zero counts.
        assert!(send(&mut s, [Some(-0.0), Some(0.25), None, Some(1.0)]));
        // A change of only green counts, and one of only alpha.
        assert!(send(&mut s, [Some(-0.0), Some(0.5), None, Some(1.0)]));
        assert!(send(&mut s, [Some(-0.0), Some(0.5), None, Some(0.5)]));
        // A field that is set where the kept color has none counts, and a
        // field that is not set where the kept color has one.
        assert!(send(&mut s, [Some(-0.0), Some(0.5), Some(0.0), Some(0.5)]));
        assert!(send(&mut s, [Some(-0.0), Some(0.5), None, Some(0.5)]));
    }
}
