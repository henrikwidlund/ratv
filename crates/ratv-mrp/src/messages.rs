//! Builders for the messages a remote control sends.
//!
//! Connection setup order: [`device_info`] (request), [`connected`],
//! [`client_updates_config`], then `GET_KEYBOARD_SESSION_MESSAGE` with
//! [`encode_type`](crate::encode_type). Before the connection closes:
//! [`disconnected`].
//!
//! The values follow `mediaremoted`, the MRP client of iOS.

use std::sync::LazyLock;

use bytes::Bytes;
use prost::Message as _;

use crate::music_queue;
use crate::proto::{
    self, AudioBuffer, AudioDataBlock, AudioFormatSettings, AudioStreamPacketDescription,
    AudioTime, ClientUpdatesConfigMessage, Command, CommandOptions, DeviceInfoMessage,
    GetVolumeControlCapabilitiesMessage, GetVolumeMessage, GetVolumeMutedMessage, LanguageOption,
    ModifyOutputContextRequestMessage, NowPlayingClient, PlaybackQueueRequestMessage, PlayerPath,
    RegisterVoiceInputDeviceMessage, SendCommandMessage, SendVoiceInputMessage,
    SetConnectionStateMessage, SetVolumeMessage, SetVolumeMutedMessage, TextInputMessage,
    VoiceInputDeviceDescriptor,
};

/// Client identity sent in [`device_info`].
#[derive(Debug, Clone, Copy)]
pub struct ClientInfo<'a> {
    /// Stable unique id, usually a UUID string.
    pub unique_identifier: &'a str,
    /// Name shown on the device.
    pub name: &'a str,
    /// iOS build version, for example `18M60`.
    pub system_build_version: &'a str,
}

/// First message of a connection. The device answers with its own device info.
///
/// Names the client as `mediaremoted` of iOS does. It has no application
/// bundle version.
#[must_use]
pub fn device_info(client: &ClientInfo<'_>) -> DeviceInfoMessage {
    DeviceInfoMessage {
        unique_identifier: Some(client.unique_identifier.to_owned()),
        name: client.name.to_owned(),
        localized_model_name: Some("iPhone".to_owned()),
        system_build_version: Some(client.system_build_version.to_owned()),
        application_bundle_identifier: Some("com.apple.mediaremoted".to_owned()),
        protocol_version: Some(1),
        last_supported_message_type: Some(139),
        supports_system_pairing: Some(true),
        allows_pairing: Some(true),
        system_media_application: Some("com.apple.Music".to_owned()),
        supports_acl: Some(true),
        supports_shared_queue: Some(true),
        shared_queue_version: Some(3),
        device_class: Some(proto::device_class::Enum::IPhone as i32),
        logical_device_count: Some(1),
        system_podcast_application: Some("com.apple.podcasts".to_owned()),
        system_books_application: Some("com.apple.iBooks".to_owned()),
        ..Default::default()
    }
}

/// Tells the device the connection is ready.
#[must_use]
pub const fn connected() -> SetConnectionStateMessage {
    SetConnectionStateMessage {
        state: Some(proto::set_connection_state_message::ConnectionState::Connected as i32),
    }
}

/// Tells the device that the client leaves. Send it before the connection
/// closes.
#[must_use]
pub const fn disconnected() -> SetConnectionStateMessage {
    SetConnectionStateMessage {
        state: Some(proto::set_connection_state_message::ConnectionState::Disconnected as i32),
    }
}

/// Subscribes to now playing, volume and output device updates. Does not
/// ask for artwork or keyboard updates.
#[must_use]
pub const fn client_updates_config() -> ClientUpdatesConfigMessage {
    ClientUpdatesConfigMessage {
        now_playing_updates: Some(true),
        artwork_updates: Some(false),
        volume_updates: Some(true),
        keyboard_updates: Some(false),
        output_device_updates: Some(true),
        system_endpoint_updates: Some(false),
        subscribed_player_paths: Vec::new(),
    }
}

/// Playback command without options.
#[must_use]
pub const fn command(command: Command) -> SendCommandMessage {
    command_with(command, None)
}

/// Adds the options `commandID` and `sendOptions` 0 where they are not set,
/// as the sender of a command does on iOS. Keeps every other option.
///
/// `command_id` is a new UUID in upper case for each command, see
/// [`UuidText`](crate::UuidText).
pub fn resolve_command(msg: &mut SendCommandMessage, command_id: &str) {
    let options = msg.options.get_or_insert_default();
    if options.command_id.is_none() {
        options.command_id = Some(command_id.to_owned());
    }
    // 0 is the value `None`. It is sent as a field.
    options.send_options.get_or_insert(0);
}

const fn command_with(command: Command, options: Option<CommandOptions>) -> SendCommandMessage {
    SendCommandMessage {
        command: Some(command as i32),
        options,
        player_path: None,
    }
}

/// Seeks to `position` seconds. A value that is not finite is sent as is, so
/// check the value first.
#[must_use]
pub fn seek(position: f64) -> SendCommandMessage {
    command_with(
        Command::SeekToPlaybackPosition,
        Some(CommandOptions {
            playback_position: Some(position),
            ..Default::default()
        }),
    )
}

/// Skips `seconds` forward, or backward if negative. NaN skips forward.
/// A value that is not finite is sent as is, so check the value first.
#[must_use]
pub fn skip(seconds: f32) -> SendCommandMessage {
    let cmd = if seconds < 0.0 {
        Command::SkipBackward
    } else {
        Command::SkipForward
    };
    command_with(
        cmd,
        Some(CommandOptions {
            skip_interval: Some(seconds.abs()),
            ..Default::default()
        }),
    )
}

/// Sets the playback rate, 1.0 is normal speed. A value that is not finite
/// is sent as is, so check the value first.
#[must_use]
pub fn playback_rate(rate: f32) -> SendCommandMessage {
    command_with(
        Command::ChangePlaybackRate,
        Some(CommandOptions {
            playback_rate: Some(rate),
            ..Default::default()
        }),
    )
}

/// Rates the current item. See `NowPlaying::rating_range`. A value that is
/// not finite is sent as is, so check the value first.
#[must_use]
pub fn rate_track(rating: f32) -> SendCommandMessage {
    command_with(
        Command::RateTrack,
        Some(CommandOptions {
            rating: Some(rating),
            ..Default::default()
        }),
    )
}

/// Likes the current item, or removes the like if `liked` is false.
#[must_use]
pub fn like_track(liked: bool) -> SendCommandMessage {
    feedback(Command::LikeTrack, liked)
}

/// Dislikes the current item, or removes the dislike if `disliked` is false.
#[must_use]
pub fn dislike_track(disliked: bool) -> SendCommandMessage {
    feedback(Command::DislikeTrack, disliked)
}

fn feedback(command: Command, active: bool) -> SendCommandMessage {
    // `negative` turns the command off.
    let options = (!active).then(|| CommandOptions {
        negative: Some(true),
        ..Default::default()
    });
    command_with(command, options)
}

/// Turns on an audio or subtitle language from `ContentItem::available_language_options`
/// or from the language lists of `NowPlaying`.
#[must_use]
pub fn enable_language(option: &LanguageOption) -> SendCommandMessage {
    language(Command::EnableLanguageOption, option)
}

/// Turns off an audio or subtitle language.
#[must_use]
pub fn disable_language(option: &LanguageOption) -> SendCommandMessage {
    language(Command::DisableLanguageOption, option)
}

/// Turns off subtitles when the current subtitle is not known or is automatic.
/// The device may show another subtitle instead. Otherwise prefer
/// [`disable_language`] with the current one.
#[must_use]
pub fn disable_subtitles() -> SendCommandMessage {
    let option = LanguageOption {
        r#type: Some(proto::language_option::Type::Legible as i32),
        ..Default::default()
    };
    language(Command::DisableLanguageOption, &option)
}

fn language(command: Command, option: &LanguageOption) -> SendCommandMessage {
    command_with(
        command,
        Some(CommandOptions {
            language_option: Some(archive_language(option).into()),
            ..Default::default()
        }),
    )
}

/// The device expects the option in an `NSKeyedArchiver` binary plist:
/// a `_MRLanguageOptionProtobuf` object with the protobuf in `data`.
fn archive_language(option: &LanguageOption) -> Vec<u8> {
    use ratv_codec::bplist::Value;

    fn class(names: [&'static str; 3]) -> Value<'static> {
        Value::Dict(vec![
            (
                "$classes".into(),
                Value::Array(names.map(|n| Value::String(n.into())).to_vec()),
            ),
            ("$classname".into(), Value::String(names[0].into())),
        ])
    }
    let objects = vec![
        Value::String("$null".into()),
        Value::Dict(vec![
            ("$class".into(), Value::Uid(4)),
            ("data".into(), Value::Uid(2)),
        ]),
        Value::Dict(vec![
            ("$class".into(), Value::Uid(3)),
            ("NS.data".into(), Value::Data(option.encode_to_vec().into())),
        ]),
        class(["NSMutableData", "NSData", "NSObject"]),
        class(["_MRLanguageOptionProtobuf", "PBCodable", "NSObject"]),
    ];
    Value::Dict(vec![
        ("$version".into(), Value::Int(100_000)),
        ("$archiver".into(), Value::String("NSKeyedArchiver".into())),
        (
            "$top".into(),
            Value::Dict(vec![("root".into(), Value::Uid(1))]),
        ),
        ("$objects".into(), Value::Array(objects)),
    ])
    .encode()
}

/// Plays the queue item `offset` items after the current one. 1 is the next item.
///
/// Music rejects `content_item_id`, so the offset is used.
#[must_use]
pub fn play_queue_offset(offset: i32) -> SendCommandMessage {
    command_with(
        Command::PlayItemInPlaybackQueue,
        Some(CommandOptions {
            playback_queue_offset: Some(offset),
            ..Default::default()
        }),
    )
}

/// Bundle identifier of the Music app of tvOS.
const MUSIC_BUNDLE_ID: &str = "com.apple.TVMusic";

/// Makes `msg` a command for the Music app.
///
/// Its player path then holds only a client with the bundle identifier
/// `com.apple.TVMusic`. A player path that `msg` has is replaced.
/// The device then runs the command in the Music app, also when another
/// app is the active one.
#[must_use]
pub fn for_music(mut msg: SendCommandMessage) -> SendCommandMessage {
    msg.player_path = Some(PlayerPath {
        client: Some(NowPlayingClient {
            bundle_identifier: Some(MUSIC_BUNDLE_ID.to_owned()),
            ..Default::default()
        }),
        ..Default::default()
    });
    msg
}

/// First of the two commands that replace the queue of the Music app. Send
/// [`set_music_queue`] after its answer.
///
/// The command has `sendOptions` 1 and the player path of [`for_music`],
/// as iOS 27 sends it to tvOS 27 (a public capture, pull request 227 of
/// `unfoldedcircle/integration-appletv`). What the command does on the
/// device is not known.
#[must_use]
pub fn prepare_for_set_queue() -> SendCommandMessage {
    for_music(command_with(
        Command::PrepareForSetQueue,
        Some(CommandOptions {
            send_options: Some(1),
            ..Default::default()
        }),
    ))
}

/// Replaces the queue of the Music app with Apple Music catalog songs, in
/// the order of `songs`.
///
/// `album` is the id of the album of all songs, if they are from one
/// album. With `play` the device starts the first song; without it the
/// Music app is paused on the first song.
///
/// The command has `sendOptions` 1 and the player path of [`for_music`].
/// The queue data is a binary plist with a track list in it. Its form
/// comes from the same capture as [`prepare_for_set_queue`]; the account,
/// the device id and the token of the capture are not sent. The meaning of
/// most fields of the track list is not known.
///
/// Nothing is checked: an empty list and ids that the device does not know
/// are sent as they are.
#[must_use]
pub fn set_music_queue(songs: &[u64], album: Option<u64>, play: bool) -> SendCommandMessage {
    for_music(command_with(
        Command::SetPlaybackQueue,
        Some(CommandOptions {
            send_options: Some(1),
            system_app_playback_queue_data: Some(
                music_queue::queue_data(songs, album, play).into(),
            ),
            ..Default::default()
        }),
    ))
}

/// Sets the shuffle mode.
#[must_use]
pub fn shuffle(mode: proto::shuffle_mode::Enum) -> SendCommandMessage {
    command_with(
        Command::ChangeShuffleMode,
        Some(CommandOptions {
            shuffle_mode: Some(mode as i32),
            ..Default::default()
        }),
    )
}

/// Sets the repeat mode.
#[must_use]
pub fn repeat(mode: proto::repeat_mode::Enum) -> SendCommandMessage {
    command_with(
        Command::ChangeRepeatMode,
        Some(CommandOptions {
            repeat_mode: Some(mode as i32),
            ..Default::default()
        }),
    )
}

/// Sets the volume, 0.0 to 1.0, of an output device. Other values are
/// limited to this range, and -0.0 becomes 0.0. NaN is sent as is, so check the value
/// first.
///
/// Use [`output_device_uid`](crate::output_device_uid) for the connected device.
#[must_use]
pub fn set_volume(volume: f32, output_device_uid: &str) -> SetVolumeMessage {
    SetVolumeMessage {
        // `+ 0.0` turns -0.0 into 0.0.
        volume: Some(volume.clamp(0.0, 1.0) + 0.0),
        output_device_uid: Some(output_device_uid.to_owned()),
        details: None,
    }
}

/// Asks for the volume of an output device. The reply is `GetVolumeResultMessage`.
///
/// The reply has no UID, so [`VolumeState`](crate::VolumeState) takes it as the
/// volume of the connected device. Ask only for that device.
#[must_use]
pub fn get_volume(output_device_uid: &str) -> GetVolumeMessage {
    GetVolumeMessage {
        output_device_uid: Some(output_device_uid.to_owned()),
    }
}

/// Asks how the volume of an output device can be controlled.
/// The reply is `GetVolumeControlCapabilitiesResultMessage`.
///
/// The reply has no UID, so [`VolumeState`](crate::VolumeState) takes it as the
/// volume control of the connected device. Ask only for that device.
#[must_use]
pub fn get_volume_control_capabilities(
    output_device_uid: &str,
) -> GetVolumeControlCapabilitiesMessage {
    GetVolumeControlCapabilitiesMessage {
        output_device_uid: Some(output_device_uid.to_owned()),
    }
}

/// Asks if an output device is muted. The reply is `GetVolumeMutedResultMessage`.
///
/// The reply has no UID, so [`VolumeState`](crate::VolumeState) takes it as the
/// mute state of the connected device. Ask only for that device.
#[must_use]
pub fn get_volume_muted(output_device_uid: &str) -> GetVolumeMutedMessage {
    GetVolumeMutedMessage {
        output_device_uid: Some(output_device_uid.to_owned()),
    }
}

/// Adds AirPlay output devices to the group of the connected device.
#[must_use]
pub fn add_output_devices(uids: &[&str]) -> ModifyOutputContextRequestMessage {
    let mut msg = modify_output_context();
    msg.adding_devices = owned(uids);
    msg.cluster_aware_adding_devices = owned(uids);
    msg
}

/// Removes AirPlay output devices from the group of the connected device.
#[must_use]
pub fn remove_output_devices(uids: &[&str]) -> ModifyOutputContextRequestMessage {
    let mut msg = modify_output_context();
    msg.removing_devices = owned(uids);
    msg.cluster_aware_removing_devices = owned(uids);
    msg
}

/// Replaces the output devices of the connected device.
#[must_use]
pub fn set_output_devices(uids: &[&str]) -> ModifyOutputContextRequestMessage {
    let mut msg = modify_output_context();
    msg.setting_devices = owned(uids);
    msg.cluster_aware_setting_devices = owned(uids);
    msg
}

fn modify_output_context() -> ModifyOutputContextRequestMessage {
    ModifyOutputContextRequestMessage {
        r#type: Some(
            proto::modify_output_context_request_message::Type::SharedAudioPresentation as i32,
        ),
        ..Default::default()
    }
}

fn owned(uids: &[&str]) -> Vec<String> {
    uids.iter().map(|&u| u.to_owned()).collect()
}

/// Mutes or unmutes an output device.
#[must_use]
pub fn set_volume_muted(muted: bool, output_device_uid: &str) -> SetVolumeMutedMessage {
    SetVolumeMutedMessage {
        is_muted: Some(muted),
        output_device_uid: Some(output_device_uid.to_owned()),
        details: None,
    }
}

/// Changes the text of the focused text field.
#[must_use]
pub fn text_input(text: &str, action: proto::action_type::Enum) -> TextInputMessage {
    TextInputMessage {
        timestamp: None,
        text: Some(text.to_owned()),
        action_type: Some(action as i32),
    }
}

/// Requests metadata and artwork of the current item.
///
/// iOS also sets `request_id` to a new UUID in upper case; the caller sets it.
#[must_use]
pub fn playback_queue_request(
    artwork_width: f64,
    artwork_height: f64,
) -> PlaybackQueueRequestMessage {
    PlaybackQueueRequestMessage {
        location: Some(0),
        length: Some(1),
        include_metadata: Some(true),
        artwork_width: Some(artwork_width),
        artwork_height: Some(artwork_height),
        return_content_item_assets_in_user_completion: Some(true),
        ..Default::default()
    }
}

/// Sample rate of voice input.
pub const VOICE_SAMPLE_RATE: u32 = 16_000;
/// Samples in one voice input packet (20 ms).
pub const VOICE_FRAMES: u32 = 320;

/// Voice input format: Opus, 16 kHz, mono, as `AVAudioFormat` settings in a binary plist.
/// The keys are the ones Apple's Remote app sends.
static VOICE_FORMAT: LazyLock<Bytes> = LazyLock::new(|| {
    use ratv_codec::bplist::Value;

    // `opus` as a four character code.
    const OPUS: i64 = 0x6f70_7573;
    Value::Dict(vec![
        (
            "AVSampleRateKey".into(),
            Value::Real(f64::from(VOICE_SAMPLE_RATE)),
        ),
        ("AVFormatIDKey".into(), Value::Int(OPUS)),
        ("AVNumberOfChannelsKey".into(), Value::Int(1)),
    ])
    .encode()
    .into()
});

fn voice_format() -> AudioFormatSettings {
    AudioFormatSettings {
        format_settings_plist_data: Some(VOICE_FORMAT.clone()),
    }
}

/// Registers a voice input device for Siri. The reply is
/// `RegisterVoiceInputDeviceResponseMessage`.
///
/// While [`Button::Siri`](crate::hid::Button::Siri) is held, the device sends
/// `SetRecordingStateMessage` with `Recording`; then send [`voice_input`] packets.
#[must_use]
pub fn register_voice_input() -> RegisterVoiceInputDeviceMessage {
    RegisterVoiceInputDeviceMessage {
        device_descriptor: Some(VoiceInputDeviceDescriptor {
            supported_formats: vec![voice_format()],
            default_format: Some(voice_format()),
        }),
    }
}

/// One Opus packet of 20 ms that starts at sample `start`.
#[must_use]
pub fn voice_input(packet: Bytes, start: u32) -> SendVoiceInputMessage {
    let len = u32::try_from(packet.len()).unwrap_or(u32::MAX);
    SendVoiceInputMessage {
        data_block: Some(AudioDataBlock {
            buffer: Some(AudioBuffer {
                format_settings: Some(voice_format()),
                packet_capacity: Some(1),
                maximum_packet_size: Some(len.into()),
                packet_count: Some(1),
                contents: Some(packet),
                packet_descriptions: vec![AudioStreamPacketDescription {
                    start_offset: Some(0),
                    variable_frames_in_packet: Some(0),
                    data_byte_size: Some(len),
                }],
            }),
            time: Some(AudioTime {
                timestamp: Some(f64::from(start)),
                sample_rate: Some(f64::from(VOICE_SAMPLE_RATE)),
            }),
            gain: Some(1.0),
        }),
    }
}

/// Requests the current item with its metadata. No artwork. See
/// [`NowPlayingState::player_without_item`](crate::NowPlayingState::player_without_item).
///
/// iOS also sets `request_id` to a new UUID in upper case; the caller sets it.
#[must_use]
pub fn playback_queue_item() -> PlaybackQueueRequestMessage {
    PlaybackQueueRequestMessage {
        location: Some(0),
        length: Some(1),
        include_metadata: Some(true),
        return_content_item_assets_in_user_completion: Some(true),
        ..Default::default()
    }
}

/// Requests the current item and up to `length - 1` next items, with
/// language options, chapters and description. No artwork.
///
/// iOS also sets `request_id` to a new UUID in upper case; the caller sets it.
#[must_use]
pub fn playback_queue_details(length: i32) -> PlaybackQueueRequestMessage {
    PlaybackQueueRequestMessage {
        location: Some(0),
        length: Some(length),
        include_metadata: Some(true),
        include_sections: Some(true),
        include_info: Some(true),
        include_language_options: Some(true),
        return_content_item_assets_in_user_completion: Some(true),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connect_messages() {
        let info = device_info(&ClientInfo {
            unique_identifier: "id",
            name: "ratv",
            system_build_version: "18M60",
        });
        // Each field that is set. Field 6 (bundle version) and field 15
        // (extended motion) are not.
        let expected = DeviceInfoMessage {
            unique_identifier: Some("id".into()),
            name: "ratv".into(),
            localized_model_name: Some("iPhone".into()),
            system_build_version: Some("18M60".into()),
            application_bundle_identifier: Some("com.apple.mediaremoted".into()),
            protocol_version: Some(1),
            last_supported_message_type: Some(139),
            supports_system_pairing: Some(true),
            allows_pairing: Some(true),
            system_media_application: Some("com.apple.Music".into()),
            supports_acl: Some(true),
            supports_shared_queue: Some(true),
            shared_queue_version: Some(3),
            device_class: Some(1),
            logical_device_count: Some(1),
            system_podcast_application: Some("com.apple.podcasts".into()),
            system_books_application: Some("com.apple.iBooks".into()),
            ..Default::default()
        };
        assert_eq!(info, expected);
        assert_eq!(info.application_bundle_version, None);
        assert_eq!(info.supports_extended_motion, None);
        assert_eq!(connected().state, Some(2));
        assert_eq!(disconnected(), SetConnectionStateMessage { state: Some(3) });
        assert_eq!(
            client_updates_config(),
            ClientUpdatesConfigMessage {
                now_playing_updates: Some(true),
                artwork_updates: Some(false),
                volume_updates: Some(true),
                keyboard_updates: Some(false),
                output_device_updates: Some(true),
                system_endpoint_updates: Some(false),
                subscribed_player_paths: Vec::new(),
            }
        );
    }

    #[test]
    fn queue_requests() {
        let q = playback_queue_item();
        assert_eq!((q.length, q.include_metadata), (Some(1), Some(true)));
        assert_eq!(q.artwork_width, None);
        // Field 13 is set. The builders set no request id, player path,
        // caching policy, label or legacy flag.
        for q in [
            playback_queue_item(),
            playback_queue_details(10),
            playback_queue_request(400.0, 400.0),
        ] {
            assert_eq!(q.return_content_item_assets_in_user_completion, Some(true));
            assert_eq!(q.request_id, None);
            assert_eq!(q.player_path, None);
            assert_eq!(q.caching_policy, None);
            assert_eq!(q.label, None);
            assert_eq!(q.is_legacy_now_playing_info_request, None);
        }
    }

    #[test]
    fn builders() {
        assert_eq!(command(Command::Play).command, Some(1));

        let r = playback_rate(1.5);
        assert_eq!(r.command, Some(Command::ChangePlaybackRate as i32));
        assert_eq!(r.options.unwrap().playback_rate, Some(1.5));
        let r = rate_track(4.0);
        assert_eq!(r.command, Some(Command::RateTrack as i32));
        assert_eq!(r.options.unwrap().rating, Some(4.0));
        assert_eq!(like_track(true).options, None);
        let l = like_track(false);
        assert_eq!(l.command, Some(Command::LikeTrack as i32));
        assert_eq!(l.options.unwrap().negative, Some(true));
        assert_eq!(
            dislike_track(false).command,
            Some(Command::DislikeTrack as i32)
        );
        let s = seek(12.5);
        assert_eq!(s.command, Some(45));
        assert_eq!(s.options.unwrap().playback_position, Some(12.5));

        let s = skip(-10.0);
        assert_eq!(s.command, Some(19));
        assert_eq!(s.options.unwrap().skip_interval, Some(10.0));
        assert_eq!(skip(5.0).command, Some(18));

        assert_eq!(
            shuffle(proto::shuffle_mode::Enum::Songs)
                .options
                .unwrap()
                .shuffle_mode,
            Some(3)
        );
        assert_eq!(
            repeat(proto::repeat_mode::Enum::All)
                .options
                .unwrap()
                .repeat_mode,
            Some(3)
        );
        assert_eq!(set_volume(1.5, "uid").volume, Some(1.0));
        assert!(set_volume(-0.0, "uid").volume.unwrap().is_sign_positive());
        assert_eq!(get_volume("uid").output_device_uid.as_deref(), Some("uid"));
        assert_eq!(
            get_volume_muted("uid").output_device_uid.as_deref(),
            Some("uid")
        );
        assert_eq!(set_volume_muted(true, "uid").is_muted, Some(true));
        let add = add_output_devices(&["a", "b"]);
        assert_eq!(add.adding_devices, ["a", "b"]);
        assert_eq!(add.cluster_aware_adding_devices, ["a", "b"]);
        assert_eq!(add.r#type, Some(1));
        assert_eq!(remove_output_devices(&["a"]).removing_devices, ["a"]);
        assert_eq!(
            set_output_devices(&["a"]).cluster_aware_setting_devices,
            ["a"]
        );
        assert_eq!(
            text_input("hi", proto::action_type::Enum::Set).action_type,
            Some(2)
        );
        assert_eq!(playback_queue_request(400.0, 400.0).length, Some(1));
        let details = playback_queue_details(10);
        assert_eq!(details.length, Some(10));
        assert_eq!(details.include_language_options, Some(true));
        assert_eq!(details.artwork_width, None);

        let option = LanguageOption {
            language_tag: Some("sv".into()),
            ..Default::default()
        };
        let enable = enable_language(&option);
        assert_eq!(enable.command, Some(Command::EnableLanguageOption as i32));
        let bytes = enable.options.unwrap().language_option.unwrap();
        let archive = ratv_codec::bplist::decode(&bytes).unwrap();
        let objects = archive.get("$objects").unwrap().as_array().unwrap();
        let data = objects[2].get("NS.data").unwrap().as_bytes().unwrap();
        assert_eq!(LanguageOption::decode(data).unwrap(), option);
        let class = objects[4].get("$classname").unwrap().as_str();
        assert_eq!(class, Some("_MRLanguageOptionProtobuf"));
        assert_eq!(
            disable_language(&option).command,
            Some(Command::DisableLanguageOption as i32)
        );
        let off = disable_subtitles();
        let bytes = off.options.unwrap().language_option.unwrap();
        let archive = ratv_codec::bplist::decode(&bytes).unwrap();
        let objects = archive.get("$objects").unwrap().as_array().unwrap();
        let data = objects[2].get("NS.data").unwrap().as_bytes().unwrap();
        assert_eq!(LanguageOption::decode(data).unwrap().r#type, Some(1));
        let play = play_queue_offset(2);
        assert_eq!(play.command, Some(Command::PlayItemInPlaybackQueue as i32));
        assert_eq!(play.options.unwrap().playback_queue_offset, Some(2));
    }

    #[test]
    fn resolve_command_adds_the_options() {
        const ID: &str = "01234567-89AB-CDEF-FEDC-BA9876543210";
        // Field 17 of the options with the value 0: key 0x88 0x01, value 0.
        const SEND_OPTIONS_ZERO: [u8; 3] = [0x88, 0x01, 0x00];

        let mut play = command(Command::Play);
        assert_eq!(play.options, None);
        resolve_command(&mut play, ID);
        assert_eq!(
            play.options,
            Some(CommandOptions {
                command_id: Some(ID.into()),
                send_options: Some(0),
                ..Default::default()
            })
        );
        assert_eq!(play.command, Some(Command::Play as i32));
        assert_eq!(play.player_path, None);
        // The value 0 is written as a field.
        let options = play.options.as_ref().unwrap().encode_to_vec();
        assert!(
            options
                .windows(SEND_OPTIONS_ZERO.len())
                .any(|w| w == SEND_OPTIONS_ZERO)
        );
        let decoded = CommandOptions::decode(&options[..]).unwrap();
        assert_eq!(decoded.send_options, Some(0));

        let mut seek = seek(30.0);
        resolve_command(&mut seek, ID);
        let options = seek.options.unwrap();
        assert_eq!(options.playback_position, Some(30.0));
        assert_eq!(options.command_id.as_deref(), Some(ID));
        assert_eq!(options.send_options, Some(0));
        assert_eq!(options.sender_id, None);

        let mut own = command_with(
            Command::Pause,
            Some(CommandOptions {
                command_id: Some("mine".into()),
                send_options: Some(1),
                ..Default::default()
            }),
        );
        let before = own.clone();
        resolve_command(&mut own, ID);
        assert_eq!(own, before);
    }

    /// The player path of a command for the Music app.
    fn music_path() -> PlayerPath {
        PlayerPath {
            client: Some(NowPlayingClient {
                bundle_identifier: Some("com.apple.TVMusic".into()),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[test]
    fn music_queue_commands() {
        assert_eq!(
            prepare_for_set_queue(),
            SendCommandMessage {
                command: Some(58),
                options: Some(CommandOptions {
                    send_options: Some(1),
                    ..Default::default()
                }),
                player_path: Some(music_path()),
            }
        );

        for (songs, album, play) in [
            (&[11][..], None, true),
            (&[11, 12][..], Some(10), false),
            // An empty list is built.
            (&[][..], None, true),
        ] {
            let queue = set_music_queue(songs, album, play);
            assert_eq!(queue.command, Some(48));
            assert_eq!(queue.player_path, Some(music_path()));
            let options = queue.options.unwrap();
            let data = options.system_app_playback_queue_data.clone().unwrap();
            assert_eq!(data, music_queue::queue_data(songs, album, play));
            // No other option, and no `commandID`.
            assert_eq!(
                options,
                CommandOptions {
                    send_options: Some(1),
                    system_app_playback_queue_data: Some(data.clone()),
                    ..Default::default()
                }
            );
            let plist = ratv_codec::bplist::decode(&data).unwrap();
            assert_eq!(plist.get("PQip").unwrap().as_bool(), Some(play));
            // Each song entry starts with field 3 of the section and
            // `1: 1`. No other field of the track list starts like this.
            let list = plist.get("PQcd").unwrap().as_bytes().unwrap();
            let entries = list
                .windows(4)
                .filter(|w| w[0] == 0x1A && w[2..] == [0x08, 1]);
            assert_eq!(entries.count(), songs.len());
        }
    }

    #[test]
    fn for_music_replaces_the_player_path() {
        let mut play = command(Command::Play);
        play.player_path = Some(PlayerPath {
            origin: Some(proto::Origin::default()),
            client: Some(NowPlayingClient {
                bundle_identifier: Some("com.example.Video".into()),
                process_identifier: Some(77),
                ..Default::default()
            }),
            player: Some(proto::NowPlayingPlayer::default()),
        });
        let play = for_music(play);
        assert_eq!(play.player_path, Some(music_path()));
        assert_eq!(play.command, Some(Command::Play as i32));
        assert_eq!(play.options, None);

        // Options are kept.
        let moved = for_music(play_queue_offset(5));
        assert_eq!(moved.player_path, Some(music_path()));
        assert_eq!(moved.options.unwrap().playback_queue_offset, Some(5));
    }

    #[test]
    fn voice() {
        let reg = register_voice_input();
        let format = reg.device_descriptor.unwrap().default_format.unwrap();
        let plist = format.format_settings_plist_data.unwrap();
        let plist = ratv_codec::bplist::decode(&plist).unwrap();
        assert_eq!(
            plist.get("AVFormatIDKey").unwrap().as_i64(),
            Some(0x6f70_7573)
        );
        let voice = voice_input(Bytes::from_static(b"opus"), 640);
        let block = voice.data_block.unwrap();
        assert_eq!(block.time.unwrap().timestamp, Some(640.0));
        let buffer = block.buffer.unwrap();
        assert_eq!(buffer.contents.as_deref(), Some(&b"opus"[..]));
        assert_eq!(buffer.packet_descriptions[0].data_byte_size, Some(4));
    }

    /// Fields 59-61 as tvOS 27.3 writes them: a dictionary, an int64 and
    /// repeated strings.
    #[test]
    fn device_info_decodes_fields_59_to_61() {
        let bytes = [
            0xDA, 0x03, 9, 0x0A, 7, 0x0A, 1, b'k', 0x12, 2, 0x10, 7, // 59
            0xE0, 0x03, 42, // 60
            0xEA, 0x03, 1, b'a', 0xEA, 0x03, 1, b'b', // 61
        ];
        let info = DeviceInfoMessage::decode(&bytes[..]).unwrap();
        let pair = &info.air_play_server_connection_info.unwrap().pair[0];
        assert_eq!((pair.key.as_str(), pair.value.int64_value), ("k", Some(7)));
        assert_eq!(info.air_play_bidirectional_audio_session_id, Some(42));
        assert_eq!(info.home_kit_user_identifiers, ["a", "b"]);
    }
}
