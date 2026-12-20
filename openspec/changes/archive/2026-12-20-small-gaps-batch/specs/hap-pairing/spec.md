# Spec Delta

## MODIFIED Requirements

### Requirement: Pairing messages are encrypted with a fixed label
The encrypted parts of pair-setup M5 and M6 and of pair-verify M2 and M3 SHALL use ChaCha20-Poly1305
with a nonce of 4 zero bytes and an 8-byte label (`PS-Msg05`, `PS-Msg06`, `PV-Msg02`, `PV-Msg03`),
with the 16-byte tag after the encrypted data. Keys SHALL be derived with HKDF-SHA512 and the HAP
salt and info labels. Data shorter than the tag, or with a tag that does not match, SHALL fail with
the decrypt error. A request to derive more than 255 times 64 bytes SHALL NOT compile.

#### Scenario: A message shorter than the tag
- **WHEN** an encrypted pairing item has 10 bytes
- **THEN** opening it fails with the decrypt error

#### Scenario: A key that is too long
- **WHEN** a caller derives a key of 255 times 64 plus 1 bytes with `ratv_hap::kdf::hkdf_sha512`
- **THEN** the code does not compile

## ADDED Requirements

### Requirement: Session frames are encrypted in place without allocation
`SessionCipher` SHALL seal and open a frame in the buffer of the caller, with the tag kept apart,
and SHALL NOT allocate for it. A test counts these allocations.

#### Scenario: Seal and open a frame
- **WHEN** a caller seals a 1024-byte frame and the other side opens it
- **THEN** neither call allocates, and the opened buffer holds the plain text again
