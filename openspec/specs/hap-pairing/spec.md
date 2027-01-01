# hap-pairing Specification

## Purpose

Pairs a client one time with the PIN that the Apple TV shows, gives credentials that the caller
stores, and verifies each new connection with them. It also encrypts the session frames, so that
only the paired client and the device can read them. The `accessory` feature of the pairing crate,
which gives the device side for fake devices in tests, is specified in
`build-features-and-platforms`.

## Requirements

### Requirement: Pairing picks the protocol from the endpoints
`pair` SHALL use Companion when the endpoints have a Companion address, else AirPlay. With neither
address it SHALL fail with `Error::NoEndpoints`. Credentials from Companion pairing SHALL be
usable for Companion and for MRP connections on the tested tvOS versions. `ratv::companion::pair`
and `ratv::mrp::pair` pair over one protocol, with the same input checks.
`build-features-and-platforms` gives the features that each of these needs.

#### Scenario: Both addresses
- **WHEN** `pair` gets endpoints with a Companion and an AirPlay address
- **THEN** it pairs over Companion

#### Scenario: AirPlay only
- **WHEN** `pair` gets endpoints with only an AirPlay address
- **THEN** it pairs over AirPlay

#### Scenario: No address
- **WHEN** `pair` gets endpoints with no address
- **THEN** it fails with `Error::NoEndpoints`

### Requirement: Pairing returns when the device shows the PIN
`pair` SHALL connect, start pair-setup and return a PIN prompt after the device answered the first
step, which is when the device shows the PIN. Over AirPlay it SHALL first ask the device to show a
PIN (`POST /pair-pin-start`) and send the pairing name in the client name header. tvOS 27 shows the
PIN only when this header is set.

#### Scenario: The device shows the PIN
- **WHEN** `pair` returns a prompt
- **THEN** the device has answered pair-setup M1 and shows a PIN

### Requirement: Pair options are checked before anything is sent
Pairing SHALL fail with `Error::InvalidArgument(Argument::Timeout)` when `PairOptions::timeout` is
zero, and with `Error::InvalidArgument(Argument::Name)` when `PairOptions::name` has a control
character, for example a line break. The check SHALL come before any connection is opened.
`ratv::companion::pair_stream` pairs over a stream that the caller opened, and SHALL make the same
check before it sends anything.

#### Scenario: A name with a line break
- **WHEN** `pair` is called with the name "Living\nRoom"
- **THEN** it fails with `Error::InvalidArgument(Argument::Name)` and opens no connection

#### Scenario: A zero timeout
- **WHEN** `pair` is called with a timeout of zero
- **THEN** it fails with `Error::InvalidArgument(Argument::Timeout)`

### Requirement: Pair option defaults
`PairOptions::default()` SHALL have the name `ratv`, the model `iPhone14,3`, no client id and a
timeout of 5 s. With no client id, pairing SHALL use a new random UUID as the pairing identifier.
The device shows the name in its list of paired remotes.

#### Scenario: Default options
- **WHEN** a caller pairs with `PairOptions::default()`
- **THEN** the device lists the pairing as `ratv`, and the credentials hold a random UUID as the client id

### Requirement: Each pairing step has a time limit
Pairing SHALL limit the TCP connect and each pairing step, including the write of its message, to
`PairOptions::timeout`. A step that does not finish in time SHALL fail the pairing with a timeout
error, as `error-model` defines it.

#### Scenario: The device does not answer
- **WHEN** the device does not answer pair-setup M1 within the timeout
- **THEN** pairing fails with a timeout error

### Requirement: The PIN is checked before it is used
`PinPrompt::finish` SHALL fail with `Error::InvalidArgument(Argument::Pin)` and send nothing when
the PIN is empty or has a character that is not an ASCII digit from 0 to 9. The prompt SHALL be
used up then, so pairing must start again. A wrong PIN costs a try on the device, which can refuse
new tries for a time.

#### Scenario: A PIN with a letter
- **WHEN** `finish` is called with "12a4"
- **THEN** it fails with `Error::InvalidArgument(Argument::Pin)` and pair-setup M3 is not sent

#### Scenario: Characters other than ASCII digits
- **WHEN** `finish` is called with Arabic-Indic digits, an empty PIN, or a PIN with a space or line break
- **THEN** it fails with `Error::InvalidArgument(Argument::Pin)`

### Requirement: A wrong PIN fails with the device error
When the device refuses the PIN, `finish` SHALL fail with `Error::Hap` holding the device error
`Authentication`. When the proof of the device does not match, it SHALL fail with the bad proof
pairing error. `error-model` defines which of these errors count as authentication errors.

#### Scenario: Wrong PIN
- **WHEN** `finish` is called with a PIN of only digits that is not the PIN on the screen
- **THEN** it fails with `Error::Hap` holding `DeviceError::Authentication`

### Requirement: Device error codes are typed
A pairing message with an error item SHALL fail with a device error:
code 1 unknown, 2 authentication, 3 backoff with the retry time in seconds if the device sent
it, 4 maximum peers, 5 maximum tries, 6 unavailable, 7 busy, and any other code as itself. The
backoff time SHALL be read as a little-endian number from the first two bytes of the backoff item.

#### Scenario: Backoff
- **WHEN** the device answers with error code 3 and a backoff of 30 seconds
- **THEN** pairing fails with the device error backoff of 30 seconds

### Requirement: Pairing replies are checked for an error before the state
A pairing reply SHALL be checked for an error item before its state number. A message with the
wrong state number, or with none, SHALL fail with an unexpected state error that names the
expected state and the received state, if any.

#### Scenario: No state item
- **WHEN** the reply to pair-setup M1 has no state item and no error item
- **THEN** pairing fails with the unexpected state error for the expected state 2 and no received state

### Requirement: Companion pairing errors name the step
A Companion pairing step that fails while it writes its message or waits for the reply SHALL fail
with `Error::PairingStep`. `error-model` specifies what this error holds and its text. A network
error stays `Error::Io` (see `error-model`).

#### Scenario: No reply in time
- **WHEN** the device does not answer pair-setup M1 within the timeout
- **THEN** pairing fails with `Error::PairingStep` for `pair-setup M2`, with a timeout as the cause

#### Scenario: The device closes after other frames
- **WHEN** the device sends a NO_OP frame and a frame of type 7 with 1 byte, then closes
- **THEN** pairing fails with `Error::PairingStep` for `pair-setup M2`, which holds the two skipped frames and the closed connection as the cause

### Requirement: Companion pairing skips frames of other types
While a Companion pairing step waits for its reply, it SHALL skip frames that are not pairing
replies, such as the NO_OP frames that the device sends to a client on another subnet, and SHALL
use the first pairing reply. A reply that is not a valid pairing payload SHALL fail the step with
`Error::PairingStep` whose cause is the pairing reply error (see `error-model`), or the device
error for a reply that holds one.

#### Scenario: NO_OP before the reply
- **WHEN** the device sends a NO_OP frame and then the pair-setup M2 reply
- **THEN** pairing reads M2 and returns the PIN prompt

### Requirement: A pairing message that is too long is not sent
A Companion pairing message longer than `MAX_MESSAGE_LEN`, the largest Companion message, SHALL NOT
be sent. The step SHALL fail with the Companion frame too large error, not with
`Error::PairingStep`.

#### Scenario: A very long name
- **WHEN** a `PairOptions` name, model or client id makes the message longer than the largest message and `finish` is called
- **THEN** it fails with the Companion frame too large error

### Requirement: The client identity is sent in pair-setup M5
Pair-setup M5 SHALL carry the pairing identifier, a new Ed25519 long-term public key and its
signature. Over Companion it SHALL also carry device information: the pairing identifier as
account id, the name, the model, and a random MAC address and identity key. Over AirPlay it
SHALL carry only the name.

#### Scenario: Companion device information
- **WHEN** Companion pairing sends M5
- **THEN** the device gets the name and model from `PairOptions` and random MAC and identity key bytes

### Requirement: Credentials come from a verified device key
`finish` SHALL return credentials only after it has checked the signature of the device in
pair-setup M6 with the device long-term key. A signature that does not match SHALL fail with the
bad signature pairing error, and a key that is not a valid curve point with the invalid public key
pairing error.

#### Scenario: A forged M6
- **WHEN** the device signature in M6 does not match its key
- **THEN** `finish` fails with the bad signature pairing error and returns no credentials

### Requirement: Credentials text format
`Credentials::to_secret_string` SHALL give `ltpk:ltsk:accessory_id:client_id`, each part in lower
case hex, the same format pyatv uses. Parsing SHALL accept upper and lower case hex and white space
around the text, such as spaces and line breaks, and SHALL fail with `ParseCredentialsError` unless
there are exactly four parts, each part is valid hex, and both keys are exactly 32 bytes. An empty
identifier SHALL be accepted.

#### Scenario: Round trip
- **WHEN** credentials are written as text and the text is parsed
- **THEN** the parsed credentials equal the first ones

#### Scenario: A fifth part
- **WHEN** the text has five parts separated by colons
- **THEN** parsing fails with `ParseCredentialsError`

#### Scenario: An identifier that is not hex
- **WHEN** the accessory id or the client id has a character that is not a hex digit
- **THEN** parsing fails with `ParseCredentialsError`

### Requirement: The device keeps a finished pairing
`finish` SHALL return credentials only after pair-setup M6. At that point the device has stored
the pairing, and it keeps it also when the caller drops the credentials. A caller should be ready
to store the credentials before it calls `finish`.

#### Scenario: Credentials that are not stored
- **WHEN** `finish` returns credentials and the caller drops them
- **THEN** the device still lists the pairing in its list of paired remotes

### Requirement: The pairing name is shown on the device
Pairing SHALL send `PairOptions::name` as the name of the pairing: over AirPlay with the PIN
request, over Companion in M5, after the PIN. The device lists the pairing under this name in
Settings > Remotes and Devices. When an entry is removed there, its credentials stop working:
pair-verify with them then fails. When several entries have the same name, removing one can remove
the others too, so a caller should give each app its own name.

#### Scenario: Entry removed on the device
- **WHEN** the entry of a pairing is removed in Settings > Remotes and Devices
- **THEN** pair-verify with its credentials fails

### Requirement: Credentials keep the secret key private
The text of credentials SHALL be returned as a secret string that is cleared from memory when it is
dropped. `Debug` of credentials SHALL show only the two identifiers. Two credentials SHALL compare
their secret keys in full and in constant time.

#### Scenario: Debug output
- **WHEN** credentials are formatted with `Debug`
- **THEN** the output holds the accessory id and the client id and no key

### Requirement: Pair-verify checks the device
Pair-verify SHALL agree on a new X25519 secret for each connection and SHALL check that the device
identifier equals the one in the credentials, and that the device signature matches the stored
device key. It SHALL fail with the unknown accessory error for another identifier, the bad
signature error for a wrong signature, and the invalid public key error for a key that gives no
shared secret.

#### Scenario: Another device at the address
- **WHEN** a client verifies with credentials of one device against another paired device
- **THEN** pair-verify fails with the unknown accessory error

#### Scenario: Stored credentials of this device
- **WHEN** a client verifies with credentials of this device
- **THEN** pair-verify returns a shared secret and the connection continues

### Requirement: Session frames are encrypted with one counter per direction
After pair-verify, frames SHALL be encrypted with ChaCha20-Poly1305, with a separate key and a
separate counter for each direction. Each counter SHALL start at 0 and grow by one per frame. The
counter SHALL be at the start of the nonce for Companion and at its end for AirPlay. A frame that
fails authentication SHALL give a decrypt error and SHALL NOT move the counter.

#### Scenario: Frames in order
- **WHEN** the client seals three frames and the device opens them in order with the same keys
- **THEN** each frame opens to its plain text

#### Scenario: A changed frame
- **WHEN** a frame or its additional data was changed
- **THEN** opening it fails with the decrypt error and the next frame still opens with the old counter

### Requirement: Transient pair-setup stays available
The pairing crate SHALL offer transient pair-setup as public API: it starts with the transient
flag, ends after the device proof is checked, and returns the SRP session key without long-term
credentials. The `ratv` clients SHALL NOT use it.

#### Scenario: Transient pairing
- **WHEN** pair-setup is started as transient and the device proof is checked
- **THEN** the SRP session key is returned and no credentials are made

### Requirement: Pairing secrets are cleared after use
Shared secrets, derived keys, the SRP session key and the long-term secret key SHALL be cleared
from memory when they are dropped. `Debug` of a shared secret and of the pairing states that hold
secrets SHALL show no secret bytes. A shared secret is 32 bytes from pair-verify or 64 bytes from
transient pair-setup, and SHALL derive 32-byte session keys with HKDF-SHA512.

#### Scenario: Debug of a shared secret
- **WHEN** a shared secret is formatted with `Debug`
- **THEN** the output is `SharedSecret(..)`

### Requirement: Companion wraps pairing messages in OPACK
Over Companion, the pairing TLV8 SHALL be sent as data in the `_pd` field of an OPACK dictionary.
Pair-setup messages SHALL also carry `_pwTy` with the value 1, and pair-verify messages `_auTy`
with the value 4. The first message of a flow SHALL go in a start frame and later messages in a
next frame.

#### Scenario: Pair-setup M1
- **WHEN** Companion pairing sends pair-setup M1
- **THEN** the frame is a pair-setup start frame with an OPACK dictionary of `_pd` and `_pwTy` 1

### Requirement: A Companion pairing reply without pairing data
For a reply that is valid OPACK but not a dictionary with `_pd` data, and that has no `_ec` and no
`_em`, `ratv_companion::pairing::decode` SHALL fail with an invalid field error for `_pd`. In
pairing, this error SHALL be the source of the pairing reply error.

#### Scenario: Reply without `_pd`
- **WHEN** the device answers a pairing message with an OPACK dictionary that has no `_pd`, no `_ec` and no `_em`
- **THEN** `decode` fails with an invalid field error for `_pd`

### Requirement: Pair-setup steps run in order
Pair-setup SHALL be a chain of states, where each step takes the state of the step before it:
start gives M1, M2 gives the PIN state, the PIN gives M3, M4 checks the device proof, and then
either the transient end or M5, and M6 gives the credentials. Pair-verify SHALL work the same
way: start gives M1, M2 gives M3, and M4 gives the shared secret. So a step cannot run out of
order or two times. Messages are plain TLV8; the protocol layer adds its own framing.

#### Scenario: A finished step
- **WHEN** a caller has handled M2
- **THEN** the state for M2 is used up, and only the PIN state can go on

### Requirement: Pair-setup uses SRP as Apple devices expect
Pair-setup SHALL use SRP-6a with the 3072-bit group of RFC 5054, SHA-512 and the user name
`Pair-Setup`. Values that go into a hash SHALL be padded to the group size of 384 bytes, except
`S` in `K = H(S)`, which is hashed without leading zero bytes, and `g` in `H(N) xor H(g)`, which
is hashed as one byte. The modular math SHALL run in constant time. The device proof SHALL be
checked before the session key is returned.

#### Scenario: A wrong device proof
- **WHEN** the proof in M4 does not match
- **THEN** pair-setup fails with the bad proof error and gives no session key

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

### Requirement: Credentials can be built from their parts
`Credentials::new` SHALL build credentials from the device key, the client secret key, the
accessory id and the client id, for example from another library. Accessors SHALL give the device
key and both identifiers; only the text form SHALL hold the secret key. A caller should store the
text so that only the owner can read it.

#### Scenario: Parts from another library
- **WHEN** credentials are built with `Credentials::new` and written as text
- **THEN** parsing the text gives equal credentials

### Requirement: Session frames are encrypted in place without allocation
`SessionCipher` SHALL seal and open a frame in the buffer of the caller, with the tag kept apart,
and SHALL NOT allocate for it. A test counts these allocations.

#### Scenario: Seal and open a frame
- **WHEN** a caller seals a 1024-byte frame and the other side opens it
- **THEN** neither call allocates, and the opened buffer holds the plain text again

### Requirement: The PIN rule can be checked before finish
`ratv::is_valid_pin` SHALL return true when the PIN is not empty and has only ASCII digits from 0
to 9, and false for every other text. It SHALL be the rule of "The PIN is checked before it is
used": `PinPrompt::finish` fails with `Error::InvalidArgument(Argument::Pin)` exactly for the PINs
for which it returns false. It SHALL need no prompt and send nothing.

#### Scenario: A PIN of digits
- **WHEN** `is_valid_pin` is called with "1234"
- **THEN** it returns true

#### Scenario: Characters other than ASCII digits
- **WHEN** `is_valid_pin` is called with "12a4", an empty PIN, Arabic-Indic digits, or a PIN with a space or line break
- **THEN** it returns false

### Requirement: Pairing can finish with the AirPlay password
`PinPrompt::finish_with_password` SHALL complete pair-setup with the given AirPlay password as the
secret, over Companion and over AirPlay. It SHALL send the same messages as `PinPrompt::finish`
and give the same credentials. Every password that is not empty SHALL be used as it is, also one
of digits only. It is for a device that requires an AirPlay password: such a device shows no PIN.

#### Scenario: Companion pairing with the password
- **WHEN** the device expects the password `hunter2-airplay` and `finish_with_password` is called with it over Companion
- **THEN** pair-setup M3 and M5 are sent and the call returns the credentials

#### Scenario: AirPlay pairing with the password
- **WHEN** the device expects the password `hunter2-airplay` and `finish_with_password` is called with it over AirPlay
- **THEN** the call returns the credentials, and each pair-setup request carries the pairing name

#### Scenario: Pairing picked from the endpoints
- **WHEN** `ratv::pair` picked AirPlay and `finish_with_password` is called with the right password
- **THEN** the call returns the credentials

#### Scenario: Wrong password
- **WHEN** `finish_with_password` is called with a password that the device does not expect
- **THEN** it fails with `Error::Hap` holding the device error, as a wrong PIN does

### Requirement: An empty pairing password is refused
`PinPrompt::finish_with_password` SHALL fail with `Error::InvalidArgument(Argument::Password)`
and send nothing when the password is empty. The prompt SHALL be used up then, so pairing must
start again.

#### Scenario: Empty password over Companion
- **WHEN** `finish_with_password` is called with an empty password over Companion
- **THEN** it fails with `Error::InvalidArgument(Argument::Password)` and pair-setup M3 is not sent

#### Scenario: Empty password over AirPlay
- **WHEN** `finish_with_password` is called with an empty password over AirPlay
- **THEN** it fails with `Error::InvalidArgument(Argument::Password)` and no request follows pair-setup M1

### Requirement: A Companion pairing reply with a device error
For a reply that is an OPACK dictionary without `_pd` data but with `_ec` or `_em`,
`ratv_companion::pairing::decode` SHALL fail with the device error: the code from `_ec` (0 when
missing or not an integer), the domain from `_ed` and the message from `_em` (empty when missing). In pairing, this
error SHALL be the source of the pairing step error as it is, with no pairing reply error around
it.

#### Scenario: Reply of a device that allows only its home
- **WHEN** the device answers pair-setup M1 with a dictionary of `_ec` 58760 and `_em` `Non-home access not allowed`
- **THEN** `pair` fails with a pairing step error for `pair-setup M2` whose source is the Companion device error with code 58760, an empty domain and that message

#### Scenario: Only a message
- **WHEN** a pairing reply is a dictionary with `_em` and no `_ec` and no `_pd`
- **THEN** `decode` fails with the device error with code 0 and that message

#### Scenario: Pairing data and an error code
- **WHEN** a pairing reply is a dictionary with `_pd` data and `_ec`
- **THEN** `decode` returns the pairing data

### Requirement: The AirPlay pairing start is refused with status 403
When the device answers a request of the AirPlay pairing start (`POST /pair-pin-start` or
pair-setup M1) with status 403, `ratv::mrp::pair` SHALL fail with `Error::Airplay(AccessDenied)`.
Every other error status SHALL stay `Status`. A status 403 for a later pairing step SHALL stay
`Status(403)`.

#### Scenario: Status 403 at the start
- **WHEN** the device answers the pairing start with status 403
- **THEN** `pair` fails with `Error::Airplay(AccessDenied)` and no pair-setup M3 is sent

#### Scenario: Other status at the start
- **WHEN** the device answers the pairing start with status 500
- **THEN** `pair` fails with `Error::Airplay(Status(500))`

#### Scenario: Status 403 after the PIN
- **WHEN** the device answers pair-setup M3 with status 403
- **THEN** the call fails with `Error::Airplay(Status(403))`

#### Scenario: Pairing through the handle function
- **WHEN** `ratv::pair` picks AirPlay and the device answers the pairing start with status 403
- **THEN** the call fails with an error for which `is_access_denied` is true
