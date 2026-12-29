# Spec Delta

## ADDED Requirements

### Requirement: Fuzz targets build what a short run does not find
The fuzz targets `bplist`, `http` and `credentials` SHALL have a second way to read an input, in
which the target adds the parts of the format that a 60 s run with no stored corpus does not find:
the header, the offset table and the trailer of a binary plist, the lines of an HTTP or RTSP
message, and the hex text of credentials. Each target SHALL also keep the read of an input as it
is.

#### Scenario: Binary plist
- **WHEN** the `bplist` target runs for 60 s with no stored corpus
- **THEN** the run decodes arrays and dictionaries

#### Scenario: HTTP message
- **WHEN** the `http` target runs for 60 s with no stored corpus
- **THEN** the run parses messages with header lines and a body, also a body that comes in a later chunk

#### Scenario: Credentials
- **WHEN** the `credentials` target runs for 60 s with no stored corpus
- **THEN** the run parses credentials and compares them with the bytes of the input

### Requirement: The reach of a new fuzz check is proved
A change that adds a fuzz target, or a check to a fuzz target, SHALL prove that a 60 s run with no
stored corpus reaches the new check: with a temporary panic at the check, the run fails in its
first 10 s. The rest of the 60 s is the margin for a slower computer. The panic SHALL NOT be
committed.

#### Scenario: Check that is reached
- **WHEN** a developer puts a panic at a new check of a fuzz target and runs the target for 60 s with no stored corpus
- **THEN** the run fails with that panic in its first 10 s

#### Scenario: Check that is not reached in time
- **WHEN** the run with the panic passes, or fails later than 10 s
- **THEN** the developer changes the target until the run fails in its first 10 s, and only then removes the panic
