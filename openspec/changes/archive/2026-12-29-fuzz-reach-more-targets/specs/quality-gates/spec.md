# Spec Delta

## ADDED Requirements

### Requirement: More fuzz targets build what a short run does not find
The fuzz targets `companion`, `archive`, `datastream`, `dns` and `mrp` SHALL have a way to read an
input in which the target adds the parts that a 60 s run with no stored corpus does not find: the
keys of a Companion message, the members of a keyed archive, the plist of a data stream payload,
the records of the known services in an mDNS response, and an app with a player in the MRP state.
Each target SHALL also keep the reads of an input that it had before.

#### Scenario: Companion message
- **WHEN** the `companion` target runs for 60 s with no stored corpus
- **THEN** the run reads the answers with an app and with accounts, the error of a message and the events of the device

#### Scenario: Keyed archive
- **WHEN** the `archive` target runs for 60 s with no stored corpus
- **THEN** the run reads text field data with a document and traits, and reads the Siri setting, and each value is the one that the target put into the archive

#### Scenario: Data stream payload
- **WHEN** the `datastream` target runs for 60 s with no stored corpus
- **THEN** the run returns MRP data from a payload in the known layout and from a payload in another layout

#### Scenario: mDNS response
- **WHEN** the `dns` target runs for 60 s with no stored corpus
- **THEN** the run builds devices with services, addresses and TXT values, and builds follow-up queries

#### Scenario: MRP state
- **WHEN** the `mrp` target runs for 60 s with no stored corpus
- **THEN** the run checks a kept app message and a kept player message that were cut at the size limit, and checks frames while an app is active
