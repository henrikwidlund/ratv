## MODIFIED Requirements

### Requirement: Fuzz targets for the parsers
The fuzz crate SHALL have the thirteen targets `opack`, `tlv8`, `bplist`, `http`, `companion`,
`mrp`, `dns`, `txt`, `credentials`, `archive`, `datastream`, `challenge` and `hap`. A change to a
parser SHALL come with a fuzz target that calls the changed code. The targets `companion`,
`datastream` and `http` SHALL also feed the input in chunks of changing size and compare the
result with a decode in one piece.

#### Scenario: New parser
- **WHEN** a pull request adds a parser for a new message type
- **THEN** it adds a fuzz target and its entry in the fuzz manifest
