# Spec Delta

## ADDED Requirements

### Requirement: Fuzz targets reach the code behind a challenge, a pairing, media archives and the volume
The fuzz targets `challenge`, `hap`, `archive` and `mrp` SHALL have a way to read an input in
which the target adds the parts that a 60 s run with no stored corpus does not find: the scheme
and the parameters of a password challenge, the pairing messages of a device, the members of a
now playing archive and of an info dictionary, and the device info and volume messages of MRP.
Each target SHALL also keep the reads of an input that it had before.

#### Scenario: Password challenge
- **WHEN** the `challenge` target runs for 60 s with no stored corpus
- **THEN** the run reads challenges with a realm and a nonce, and the answer holds the realm and the nonce that the target put in

#### Scenario: Pairing
- **WHEN** the `hap` target runs for 60 s with no stored corpus
- **THEN** the run reads a pair-setup M6 and a pair-verify M2 of a device with a valid signature, and gets the credentials of that device

#### Scenario: Media archives
- **WHEN** the `archive` target runs for 60 s with no stored corpus
- **THEN** the run reads a now playing archive and an info dictionary with a season and an episode, and each value is the one that the target put in

#### Scenario: Volume
- **WHEN** the `mrp` target runs for 60 s with no stored corpus
- **THEN** the run checks the volume state of a device with output devices after volume messages

### Requirement: The mrp fuzz target checks that a repeat is no change
The `mrp` fuzz target SHALL check that the version of the active player stays the same when the
encoded path of the active player is the same before and after a message, and when a message for
the active app is applied a second time.

#### Scenario: Same message again
- **WHEN** the target applies a message for the active app with all fields of the app, also a color with a value that is not a number, and then applies the same message again
- **THEN** the version of the active player is the same after the second message

#### Scenario: Same path
- **WHEN** the encoded path of the active player is the same before and after a frame
- **THEN** the version of the active player is the same
