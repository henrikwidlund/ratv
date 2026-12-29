## ADDED Requirements

### Requirement: Connect answers a password challenge
When the device answers the first SETUP of a connect try with status 401 and a `WWW-Authenticate`
header with the scheme `Digest`, a realm, a nonce, no `qop`, no `opaque` and no algorithm other
than `MD5`, and `ClientOptions::airplay_password` is set, the library SHALL send that SETUP once
more, with the next CSeq, the same body and an `Authorization` header, at most once per connect
try. Such an answer of the device is a password challenge.

#### Scenario: Password set and accepted
- **WHEN** the device asks for a password, the option holds the right password and the caller calls `connect`
- **THEN** the library sends the first SETUP twice, the second time with `Authorization`, and the connect ends with open control, event and data connections

#### Scenario: No challenge
- **WHEN** the option is set and the device answers the first SETUP with status 200
- **THEN** no request of the connection has an `Authorization` header

#### Scenario: AppleTv connects MRP later
- **WHEN** a handle has Companion only because the device asked for a password, and the caller calls `connect_missing` with the right password in the options
- **THEN** MRP connects

### Requirement: Requests after an answered challenge carry the Digest answer
After the library answered a password challenge, every later request on the control connection
SHALL carry the header
`Authorization: Digest username="AirPlay", realm="<realm>", nonce="<nonce>", uri="<uri>", response="<hex>"`,
with the realm and the nonce of the challenge and the URI of the request. The response SHALL be
`MD5(MD5(user:realm:password):nonce:MD5(method:uri))`, with each MD5 as 32 lower-case hex
characters.

#### Scenario: Later requests
- **WHEN** the connect answered a challenge and the library sends RECORD, the data stream SETUP, a feedback request or TEARDOWN
- **THEN** each of these requests has an `Authorization` header with a response for its own method and URI

#### Scenario: Known values
- **WHEN** the realm is `airplay`, the nonce is `abc123`, the password is `secret` and the library sends a feedback request
- **THEN** the header is `Authorization: Digest username="AirPlay", realm="airplay", nonce="abc123", uri="/feedback", response="1f7606b1c14627a67991ec0ceb336c71"`

### Requirement: A password challenge without a usable password fails the connect
When the device answers the first SETUP with a password challenge and the option is not set, the
connect SHALL fail with `Error::Airplay(PasswordRequired)`. When the device answers a request of
the connect that carried an `Authorization` header with status 401, the connect SHALL fail with
`Error::Airplay(PasswordRejected)`. In both cases the library SHALL send TEARDOWN and close the
connections as for every failed step after pair-verify.

#### Scenario: No password set
- **WHEN** the device asks for a password and the option is `None`
- **THEN** `connect` fails with `Error::Airplay(PasswordRequired)`, no SETUP is sent a second time, and TEARDOWN is sent without an `Authorization` header

#### Scenario: Wrong password
- **WHEN** the device asks for a password, the option holds a wrong password and the device answers the second SETUP with status 401
- **THEN** `connect` fails with `Error::Airplay(PasswordRejected)`, no third SETUP is sent, and TEARDOWN is sent

#### Scenario: RECORD is refused after the answer
- **WHEN** the device accepts the second SETUP and answers RECORD with status 401
- **THEN** `connect` fails with `Error::Airplay(PasswordRejected)` and TEARDOWN is sent

#### Scenario: AppleTv with Companion
- **WHEN** `AppleTv::connect` runs with both protocols, the device asks for a password and the option is `None`
- **THEN** the handle is connected with Companion only, and `connect_error` for MRP gives `Error::Airplay(PasswordRequired)`

## MODIFIED Requirements

### Requirement: Connect checks each control answer
During connect, a pair-verify, SETUP or RECORD answer with a status other than 200 SHALL fail the
connect with `Error::Airplay(Status)` with that status, unless the rules for a password challenge
apply. A status 401 that is not a password challenge, for a request without an `Authorization` header,
SHALL fail the connect with `Error::Airplay(Status(401))`, with or without a password set. A SETUP answer without the port SHALL fail it with
`Error::Airplay(MissingField)`.

#### Scenario: RECORD is refused
- **WHEN** the device answers RECORD with status 500
- **THEN** `connect` fails with `Error::Airplay(Status(500))`

#### Scenario: Challenge with another scheme
- **WHEN** the device answers the first SETUP with status 401 and `WWW-Authenticate: Basic realm="airplay"`
- **THEN** `connect` fails with `Error::Airplay(Status(401))`

#### Scenario: Digest challenge with qop
- **WHEN** the device answers the first SETUP with status 401 and a Digest challenge that has `qop="auth"`
- **THEN** `connect` fails with `Error::Airplay(Status(401))`
