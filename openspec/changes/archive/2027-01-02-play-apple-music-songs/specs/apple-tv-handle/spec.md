# Spec Delta

## ADDED Requirements

### Requirement: play_apple_music_songs uses MRP only
`AppleTv::play_apple_music_songs` SHALL use MRP only. The argument checks of the call SHALL come
before the check for an MRP client. The behavior of the call is in `playback-control`.

#### Scenario: Handle without MRP
- **WHEN** a handle has only Companion and `play_apple_music_songs` is called with one song and `start` 0
- **THEN** the call fails with `Error::NotConnected(Protocol::Mrp)`

#### Scenario: Empty list on a handle without MRP
- **WHEN** a handle has only Companion and `play_apple_music_songs` is called with no songs
- **THEN** the call fails with `Error::InvalidArgument(Argument::Songs)`
