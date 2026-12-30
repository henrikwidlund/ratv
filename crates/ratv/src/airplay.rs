//! AirPlay 2 remote control connections: control, events and data stream.

use std::net::SocketAddr;
use std::time::Duration;

use ratv_airplay::Channel;
use ratv_airplay::datastream::DataStream;
use ratv_airplay::http::Message;
use ratv_airplay::keys::{self, Side};
use ratv_airplay::rtsp::{self, Challenge, ClientInfo, DataStreamSetup, Session};
use ratv_hap::{Credentials, ExposeSecret, SecretString, SharedSecret, pair_verify};
use tokio::io::AsyncReadExt;
use tokio::net::TcpStream;
use tokio::time::Instant;

use crate::tcp::READ_CHUNK;
use crate::{Error, link, rng, tcp};

/// Time for [`teardown`]: send TEARDOWN, then close the connections cleanly.
/// Also the time for [`close`].
const TEARDOWN_TIMEOUT: Duration = link::CLOSE_LIMIT;

/// `addr` with another port. Keeps the IPv6 zone, unlike `SocketAddr::new`.
const fn with_port(mut addr: SocketAddr, port: u16) -> SocketAddr {
    addr.set_port(port);
    addr
}

/// Identity sent in the events SETUP.
pub(crate) struct Identity<'a> {
    pub(crate) name: &'a str,
    pub(crate) model: &'a str,
    pub(crate) os_version: &'a str,
    pub(crate) os_build: &'a str,
    pub(crate) device_id: &'a str,
}

/// Open AirPlay connections after setup.
pub(crate) struct Connections {
    pub(crate) control: TcpStream,
    pub(crate) channel: Channel,
    pub(crate) session: Session,
    pub(crate) events: TcpStream,
    pub(crate) event_channel: Channel,
    pub(crate) data: TcpStream,
    pub(crate) stream: DataStream,
    /// Time a write can wait for the device to read.
    pub(crate) write_timeout: Duration,
}

/// `PasswordRejected` for status 401 and `PasswordLocked` for status 453, if
/// `answered`: the request carried the answer to a password challenge. Every
/// other error stays as it is.
const fn password_error(err: ratv_airplay::Error, answered: bool) -> ratv_airplay::Error {
    match err {
        ratv_airplay::Error::Status(401) if answered => ratv_airplay::Error::PasswordRejected,
        ratv_airplay::Error::Status(453) if answered => ratv_airplay::Error::PasswordLocked,
        err => err,
    }
}

/// Connects, runs pair-verify and sets up the event and data connections.
/// If a step after pair-verify fails, sends TEARDOWN and closes the
/// connections with [`teardown`]; for pair-verify, see [`verify`]. After a
/// stall ([`Error::is_stall`]), the connections are dropped at once.
///
/// When the device answers pair-verify M1 with status 200 and an empty body,
/// the connect fails with `AccessDenied`. An Apple TV 4K (AppleTV18,1,
/// tvOS 27.3.1) answers so when "Allow Access" in its AirPlay settings is
/// "Only People Sharing This Home".
///
/// When the device answers the first SETUP with a password challenge
/// ([`Challenge::parse`]), the SETUP is sent once more with the answer for
/// `password`, and every later request carries an answer too. Without a
/// password, the connect fails with `PasswordRequired`. Status 401 for a
/// request with an answer fails it with `PasswordRejected`, and status 453
/// with `PasswordLocked`.
pub(crate) async fn connect(
    addr: SocketAddr,
    credentials: &Credentials,
    identity: &Identity<'_>,
    password: Option<&SecretString>,
    timeout: Duration,
    write_timeout: Duration,
) -> Result<Connections, Error> {
    let mut control = tcp::connect(addr, timeout).await?;
    let mut channel = Channel::new();
    let limits = (timeout, write_timeout);
    let (mut session, secret) = verify(&mut control, &mut channel, credentials, limits).await?;
    channel.enable_encryption(keys::control(&secret, Side::Client));
    tracing::debug!("pair-verify done");

    // Borrows end with the block, so TEARDOWN can be sent if a step fails.
    // The events connection is kept outside, so it can be closed then too.
    let mut events_slot = None;
    let streams = async {
        let session_uuid = rng::uuid();
        let info = ClientInfo {
            name: identity.name,
            model: identity.model,
            os_name: "iPhone OS",
            os_version: identity.os_version,
            os_build_version: identity.os_build,
            source_version: "550.10",
            device_id: identity.device_id,
            mac_address: identity.device_id,
            session_uuid: &session_uuid,
        };
        let (resp, answered) = {
            let (control, channel) = (&mut control, &mut channel);
            setup_events(control, channel, &mut session, &info, password, limits).await?
        };
        let rejected = |err| password_error(err, answered);
        let event_port = rtsp::event_port(&resp).map_err(rejected)?;
        tracing::debug!(event_port, "event SETUP done");

        let events = events_slot.insert(tcp::connect(with_port(addr, event_port), timeout).await?);
        let mut event_channel = Channel::new();
        event_channel.enable_encryption(keys::events(&secret, Side::Client));

        // RECORD and the data SETUP are sent together. Responses come in request order.
        // The device may send event requests before it answers RECORD.
        session.record(&mut channel);
        let seed = rng::u64();
        let (channel_id, client_uuid) = (rng::uuid(), rng::uuid());
        session.setup_data_stream(
            &mut channel,
            &DataStreamSetup {
                channel_id: &channel_id,
                client_uuid: &client_uuid,
                seed,
            },
        );
        let (record, resp) = tokio::time::timeout(timeout, async {
            let mut next = async || {
                let (control, channel) = (&mut control, &mut channel);
                exchange_with_events(control, channel, events, &mut event_channel, write_timeout)
                    .await
            };
            Ok::<_, Error>((next().await?, next().await?))
        })
        .await??;
        rtsp::check(&record).map_err(rejected)?;
        let (data_port, _) = rtsp::data_stream_port(&resp).map_err(rejected)?;
        tracing::debug!(data_port, "RECORD and data stream SETUP done");

        let data = tcp::connect(with_port(addr, data_port), timeout).await?;
        let stream = DataStream::new(
            keys::data_stream(&secret, seed, Side::Client),
            0x1_0000_0000 | u64::from(rng::u32()),
        );
        Ok::<_, Error>((event_channel, data, stream))
    }
    .await;
    let (event_channel, data, stream) = match streams {
        Ok(s) => s,
        Err(err) => {
            tracing::debug!(%err, "setup failed");
            // A device that does not answer would only delay the new try.
            if !err.is_stall() {
                teardown(
                    &mut control,
                    &mut channel,
                    &mut session,
                    events_slot.as_mut(),
                    None,
                )
                .await;
            }
            return Err(err);
        }
    };
    let events = events_slot.expect("set when the setup worked");
    Ok(Connections {
        control,
        channel,
        session,
        events,
        event_channel,
        data,
        stream,
        write_timeout,
    })
}

/// Sends the events SETUP and returns its answer. On a password challenge
/// ([`Challenge::parse`]), sends the SETUP once more as a new request with
/// the answer for `password`, or fails with `PasswordRequired` without one.
/// The flag is true if the requests of `session` carry the answer.
/// `limits` has the time for each step and the time for each write.
async fn setup_events(
    control: &mut TcpStream,
    channel: &mut Channel,
    session: &mut Session,
    info: &ClientInfo<'_>,
    password: Option<&SecretString>,
    (timeout, write_timeout): (Duration, Duration),
) -> Result<(Message, bool), Error> {
    session.setup_events(channel, info);
    let resp = tokio::time::timeout(timeout, exchange(control, channel, write_timeout)).await??;
    let Some(challenge) = Challenge::parse(&resp) else {
        return Ok((resp, false));
    };
    tracing::debug!("password challenge");
    let password = password.ok_or(ratv_airplay::Error::PasswordRequired)?;
    session.set_password(&challenge, password.expose_secret());
    session.setup_events(channel, info);
    let resp = tokio::time::timeout(timeout, exchange(control, channel, write_timeout)).await??;
    Ok((resp, true))
}

/// Runs pair-verify on `control`. Returns the session and the shared secret.
/// `limits` has the time for each step and the time for each write.
/// An answer to M1 with status 200 and an empty body fails with
/// `AccessDenied`, and M3 is not sent.
/// On an error that is not a stall ([`Error::is_stall`]), closes `control`
/// with [`close`].
async fn verify(
    control: &mut TcpStream,
    channel: &mut Channel,
    credentials: &Credentials,
    (timeout, write_timeout): (Duration, Duration),
) -> Result<(Session, SharedSecret), Error> {
    let result: Result<_, Error> = async {
        let mut session = Session::new(
            control.local_addr()?.ip(),
            rng::u32(),
            rng::u64(),
            rng::u32(),
        );
        let mut rng = rng::os();
        let (m1, state) = pair_verify::start(credentials, &mut rng);
        session.pair_verify(channel, &m1);
        let m2 =
            ok(tokio::time::timeout(timeout, exchange(control, channel, write_timeout)).await??)?;
        let m2 = m2.body();
        if m2.is_empty() {
            return Err(ratv_airplay::Error::AccessDenied.into());
        }
        let (m3, state) = state.handle_m2(&m2)?;
        session.pair_verify(channel, &m3);
        let m4 =
            ok(tokio::time::timeout(timeout, exchange(control, channel, write_timeout)).await??)?;
        let secret = state.handle_m4(&m4.body())?;
        Ok((session, secret))
    }
    .await;
    if let Err(err) = &result {
        tracing::debug!(%err, "pair-verify failed");
        // A device that does not answer would only delay the new try.
        if !err.is_stall() {
            close(control, None, None).await;
        }
    }
    result
}

impl Connections {
    /// [`teardown`] with the events and data connections.
    pub(crate) async fn teardown(&mut self) {
        teardown(
            &mut self.control,
            &mut self.channel,
            &mut self.session,
            Some(&mut self.events),
            Some(&mut self.data),
        )
        .await;
    }

    /// [`close`] with all connections, without TEARDOWN.
    pub(crate) async fn close(&mut self) {
        close(
            &mut self.control,
            Some(&mut self.events),
            Some(&mut self.data),
        )
        .await;
    }
}

fn ok(resp: Message) -> Result<Message, Error> {
    rtsp::check(&resp)?;
    Ok(resp)
}

/// Sends TEARDOWN so the device ends the session, then closes `control`, and
/// `events` and `data` if given, with [`tcp::close_gracefully`], so the
/// device reads all sent data. The response is read and dropped. All of it
/// takes at most [`TEARDOWN_TIMEOUT`]. Errors are ignored.
async fn teardown(
    control: &mut TcpStream,
    channel: &mut Channel,
    session: &mut Session,
    events: Option<&mut TcpStream>,
    data: Option<&mut TcpStream>,
) {
    tracing::debug!("TEARDOWN");
    session.teardown(channel);
    let deadline = Instant::now() + TEARDOWN_TIMEOUT;
    // The reads of `close_all` below also stop on an error.
    let _ = flush(control, channel, TEARDOWN_TIMEOUT).await;
    // After the flush, so the other connections close after TEARDOWN is sent.
    let left = deadline.saturating_duration_since(Instant::now());
    close_all(control, events, data, left).await;
}

/// Closes `control`, and `events` and `data` if given, with
/// [`tcp::close_gracefully`], without TEARDOWN, so the device reads all sent
/// data. Takes at most [`TEARDOWN_TIMEOUT`].
async fn close(
    control: &mut TcpStream,
    events: Option<&mut TcpStream>,
    data: Option<&mut TcpStream>,
) {
    close_all(control, events, data, TEARDOWN_TIMEOUT).await;
}

/// Closes `control`, and `events` and `data` if given, at the same time with
/// [`tcp::close_gracefully`], in at most `limit`.
async fn close_all(
    control: &mut TcpStream,
    events: Option<&mut TcpStream>,
    data: Option<&mut TcpStream>,
    limit: Duration,
) {
    tokio::join!(
        tcp::close_gracefully(control, limit),
        close_if_open(events, limit),
        close_if_open(data, limit)
    );
}

/// [`tcp::close_gracefully`] for a connection that may not be open.
async fn close_if_open(stream: Option<&mut TcpStream>, limit: Duration) {
    if let Some(stream) = stream {
        tcp::close_gracefully(stream, limit).await;
    }
}

/// Writes all queued bytes of a channel. The write can take at most `limit`.
pub(crate) async fn flush(
    stream: &mut TcpStream,
    channel: &mut Channel,
    limit: Duration,
) -> Result<(), Error> {
    if channel.has_transmit() {
        tcp::write_all(stream, &channel.take_transmit(), limit).await?;
    }
    Ok(())
}

/// Sends queued requests and waits for the next message. The write can take
/// at most `write_timeout`.
pub(crate) async fn exchange(
    stream: &mut TcpStream,
    channel: &mut Channel,
    write_timeout: Duration,
) -> Result<Message, Error> {
    flush(stream, channel, write_timeout).await?;
    loop {
        if let Some(m) = channel.poll_message()? {
            return Ok(m);
        }
        if stream.read_buf(channel.receive_buffer(READ_CHUNK)).await? == 0 {
            return Err(Error::Disconnected);
        }
    }
}

/// Like [`exchange`], and answers event requests while waiting.
async fn exchange_with_events(
    stream: &mut TcpStream,
    channel: &mut Channel,
    events: &mut TcpStream,
    event_channel: &mut Channel,
    write_timeout: Duration,
) -> Result<Message, Error> {
    flush(stream, channel, write_timeout).await?;
    loop {
        if let Some(m) = channel.poll_message()? {
            return Ok(m);
        }
        tokio::select! {
            n = stream.read_buf(channel.receive_buffer(READ_CHUNK)) => {
                if n? == 0 {
                    return Err(Error::Disconnected);
                }
            }
            n = events.read_buf(event_channel.receive_buffer(READ_CHUNK)) => {
                if n? == 0 {
                    return Err(Error::Disconnected);
                }
                acknowledge_events(events, event_channel, write_timeout).await?;
            }
        }
    }
}

/// Answers all complete event requests with 200. The write can take at most
/// `write_timeout`.
pub(crate) async fn acknowledge_events(
    events: &mut TcpStream,
    event_channel: &mut Channel,
    write_timeout: Duration,
) -> Result<(), Error> {
    while let Some(req) = event_channel.poll_message()? {
        tracing::trace!(method = ?req.method(), uri = ?req.uri(), "event request");
        event_channel.acknowledge(&req);
    }
    flush(events, event_channel, write_timeout).await
}

#[cfg(test)]
mod tests {
    use std::net::{Ipv6Addr, SocketAddrV6};

    use super::*;

    #[test]
    fn with_port_keeps_zone() {
        let addr = SocketAddr::V6(SocketAddrV6::new(
            Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0, 1),
            7000,
            0,
            4,
        ));
        let SocketAddr::V6(v6) = with_port(addr, 51234) else {
            panic!("not IPv6");
        };
        assert_eq!((v6.port(), v6.scope_id()), (51234, 4));
        let v4 = SocketAddr::from(([10, 0, 0, 1], 7000));
        assert_eq!(
            with_port(v4, 51234),
            SocketAddr::from(([10, 0, 0, 1], 51234))
        );
    }
}
