//! Queue data of the Music app for `SetPlaybackQueue`.
//!
//! The form is not documented. It follows a public capture of iOS 27 that
//! sends to tvOS 27 (pull request 227 of `unfoldedcircle/integration-appletv`).
//! The track list has no `.proto` type, so it is written field by field.
//! The meaning of the fields with fixed values is not known.

use std::borrow::Cow;

use prost::encoding::{WireType, double, encode_key, encode_varint, encoded_len_varint, uint64};
use ratv_codec::bplist::Value;

/// `PQci`: the kind of the queue data.
const QUEUE_IDENTIFIER: &str = "com.apple.music.playbackqueue.tracklist";
/// `PQfn`, and field 4 of the section.
const FEATURE_NAME: &str = "library";

/// Length of a varint field with a key of one byte.
const fn int_len(value: u64) -> usize {
    1 + encoded_len_varint(value)
}

/// Length of a length-delimited field with a key of one byte.
const fn message_len(len: usize) -> usize {
    1 + encoded_len_varint(len as u64) + len
}

/// Length of the id message of a song: the fields 1, 3, 4, 5 and 6.
const fn ids_len(song: u64) -> usize {
    2 + 2 * int_len(song) + 2 + 2
}

/// Length of the entry of a song without its key and length: the fields 1,
/// 2 and 3.
const fn entry_len(song: u64) -> usize {
    2 + message_len(ids_len(song)) + 2
}

/// Length of the album message: the fields 1 and 2.
const fn album_len(album: u64) -> usize {
    2 + int_len(album)
}

/// Writes the key and the length of a length-delimited field.
fn message_key(field: u32, len: usize, out: &mut Vec<u8>) {
    encode_key(field, WireType::LengthDelimited, out);
    encode_varint(len as u64, out);
}

/// The track list: the section with the album and one entry for each song,
/// then the fixed fields 4, 5, 6 and 7.
///
/// Field 1 of the capture (the account, the device id and a token of the
/// sender) is not written.
fn track_list(songs: &[u64], album: Option<u64>) -> Vec<u8> {
    /// The fields 4, 5 and 6 (two bytes each) and field 7 (a key and a
    /// double).
    const FIXED_LEN: usize = 3 * 2 + 1 + 8;

    let section_len = 2
        + album.map_or(0, |album| message_len(album_len(album)))
        + songs
            .iter()
            .map(|&song| message_len(entry_len(song)))
            .sum::<usize>()
        + message_len(FEATURE_NAME.len());

    let mut out = Vec::with_capacity(message_len(section_len) + FIXED_LEN);
    message_key(2, section_len, &mut out);
    uint64::encode(1, &1, &mut out);
    if let Some(album) = album {
        message_key(2, album_len(album), &mut out);
        uint64::encode(1, &1, &mut out);
        uint64::encode(2, &album, &mut out);
    }
    for &song in songs {
        message_key(3, entry_len(song), &mut out);
        uint64::encode(1, &1, &mut out);
        message_key(2, ids_len(song), &mut out);
        uint64::encode(1, &1, &mut out);
        uint64::encode(3, &song, &mut out);
        uint64::encode(4, &song, &mut out);
        uint64::encode(5, &0, &mut out);
        uint64::encode(6, &0, &mut out);
        uint64::encode(3, &0, &mut out);
    }
    message_key(4, FEATURE_NAME.len(), &mut out);
    out.extend_from_slice(FEATURE_NAME.as_bytes());

    uint64::encode(4, &0, &mut out);
    uint64::encode(5, &1, &mut out);
    uint64::encode(6, &1, &mut out);
    double::encode(7, &4.0, &mut out);
    out
}

/// The binary plist for `systemAppPlaybackQueueData`. `play` is the value
/// of `PQip`: true starts playback.
pub(crate) fn queue_data(songs: &[u64], album: Option<u64>, play: bool) -> Vec<u8> {
    Value::Dict(vec![
        (Cow::Borrowed("PQty"), Value::Int(7)),
        (
            Cow::Borrowed("PQci"),
            Value::String(Cow::Borrowed(QUEUE_IDENTIFIER)),
        ),
        (
            Cow::Borrowed("PQcd"),
            Value::Data(Cow::Owned(track_list(songs, album))),
        ),
        (
            Cow::Borrowed("PQfn"),
            Value::String(Cow::Borrowed(FEATURE_NAME)),
        ),
        (Cow::Borrowed("PQri"), Value::Int(0)),
        (Cow::Borrowed("PQip"), Value::Bool(play)),
    ])
    .encode()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The fixed fields after the section: `4: 0`, `5: 1`, `6: 1` and
    /// `7: 4.0`.
    const FIXED: [u8; 15] = [
        0x20, 0, 0x28, 1, 0x30, 1, 0x39, 0, 0, 0, 0, 0, 0, 0x10, 0x40,
    ];
    /// Field 4 of the section: `library`.
    const FEATURE: [u8; 9] = [0x22, 7, b'l', b'i', b'b', b'r', b'a', b'r', b'y'];

    /// The entry of a song with an id of one byte.
    fn entry(song: u8) -> [u8; 18] {
        [
            0x1A, 16, // Field 3, the entry.
            0x08, 1, // 1: 1
            0x12, 10, // Field 2, the ids.
            0x08, 1, 0x18, song, 0x20, song, 0x28, 0, 0x30, 0, // 1, 3, 4, 5, 6
            0x18, 0, // 3: 0
        ]
    }

    #[test]
    fn one_song_without_album() {
        let mut expected = vec![0x12, 29, 0x08, 1];
        expected.extend(entry(11));
        expected.extend(FEATURE);
        expected.extend(FIXED);
        assert_eq!(track_list(&[11], None), expected);
    }

    #[test]
    fn songs_with_album_in_order() {
        let mut expected = vec![0x12, 53, 0x08, 1];
        // Field 2, the album: `1: 1`, `2: 10`.
        expected.extend([0x12, 4, 0x08, 1, 0x10, 10]);
        expected.extend(entry(11));
        expected.extend(entry(12));
        expected.extend(FEATURE);
        expected.extend(FIXED);
        assert_eq!(track_list(&[11, 12], Some(10)), expected);

        let mut expected = vec![0x12, 65, 0x08, 1];
        for song in [12, 11, 13] {
            expected.extend(entry(song));
        }
        expected.extend(FEATURE);
        expected.extend(FIXED);
        assert_eq!(track_list(&[12, 11, 13], None), expected);
    }

    /// Ids of more than one byte, and a section length of two bytes.
    #[test]
    fn large_ids() {
        // 300 as a varint.
        const SONG: [u8; 2] = [0xAC, 0x02];
        // u64::MAX as a varint.
        const ALBUM: [u8; 10] = [0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x01];

        let mut song_entry = vec![0x1A, 18, 0x08, 1, 0x12, 12, 0x08, 1, 0x18];
        song_entry.extend(SONG);
        song_entry.push(0x20);
        song_entry.extend(SONG);
        song_entry.extend([0x28, 0, 0x30, 0, 0x18, 0]);

        // 2 + 15 (album) + 6 * 20 (songs) + 9 (feature) = 146.
        let mut expected = vec![0x12, 0x92, 0x01, 0x08, 1];
        expected.extend([0x12, 13, 0x08, 1, 0x10]);
        expected.extend(ALBUM);
        for _ in 0..6 {
            expected.extend(&song_entry);
        }
        expected.extend(FEATURE);
        expected.extend(FIXED);
        let list = track_list(&[300; 6], Some(u64::MAX));
        assert_eq!(list, expected);
        // The buffer has the exact size.
        assert_eq!(list.capacity(), list.len());
    }

    #[test]
    fn no_songs() {
        let mut expected = vec![0x12, 11, 0x08, 1];
        expected.extend(FEATURE);
        expected.extend(FIXED);
        assert_eq!(track_list(&[], None), expected);
    }

    #[test]
    fn plist() {
        for play in [true, false] {
            let data = queue_data(&[11, 12], Some(10), play);
            let plist = ratv_codec::bplist::decode(&data).unwrap();
            let keys: Vec<&str> = plist
                .as_dict()
                .unwrap()
                .iter()
                .map(|(key, _)| &**key)
                .collect();
            assert_eq!(keys, ["PQty", "PQci", "PQcd", "PQfn", "PQri", "PQip"]);
            assert_eq!(plist.get("PQty").unwrap().as_i64(), Some(7));
            assert_eq!(
                plist.get("PQci").unwrap().as_str(),
                Some("com.apple.music.playbackqueue.tracklist")
            );
            assert_eq!(
                plist.get("PQcd").unwrap().as_bytes(),
                Some(&track_list(&[11, 12], Some(10))[..])
            );
            assert_eq!(plist.get("PQfn").unwrap().as_str(), Some("library"));
            assert_eq!(plist.get("PQri").unwrap().as_i64(), Some(0));
            assert_eq!(plist.get("PQip").unwrap().as_bool(), Some(play));
        }
    }
}
