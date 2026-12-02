//! AirPlay 2 remote control connections: control, events and data stream.

use std::net::SocketAddr;
use std::time::Duration;

use ratv_airplay::Channel;
use ratv_airplay::datastream::DataStream;
use ratv_airplay::http::Message;
use ratv_airplay::keys::{self, Side};
use ratv_airplay::rtsp::{self, ClientInfo, DataStreamSetup, Session};
use ratv_hap::{Credentials, pair_verify};
use tokio::io::AsyncReadExt;
use tokio::net::TcpStream;

use crate::{Error, rng, tcp};

pub(crate) const READ_CHUNK: usize = 4096;
/// Time for [`teardown`]: send TEARDOWN, then close the connections cleanly.
const TEARDOWN_TIMEOUT: Duration = Duration::from_secs(1);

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
}

/// Connects, runs pair-verify and sets up the event and data connections.
pub(crate) async fn connect(
    addr: SocketAddr,
    credentials: &Credentials,
    identity: &Identity<'_>,
    timeout: Duration,
) -> Result<Connections, Error> {
    let mut control = tcp::connect(addr, timeout).await?;
    let mut channel = Channel::new();
    let mut session = Session::new(
        control.local_addr()?.ip(),
        rng::u32(),
        rng::u64(),
        rng::u32(),
    );

    let mut rng = rng::os();
    let (m1, state) = pair_verify::start(credentials, &mut rng);
    session.pair_verify(&mut channel, &m1);
    let m2 = ok(tokio::time::timeout(timeout, exchange(&mut control, &mut channel)).await??)?;
    let (m3, state) = state.handle_m2(&m2.body())?;
    session.pair_verify(&mut channel, &m3);
    let m4 = ok(tokio::time::timeout(timeout, exchange(&mut control, &mut channel)).await??)?;
    let secret = state.handle_m4(&m4.body())?;
    channel.enable_encryption(keys::control(&secret, Side::Client));
    tracing::debug!("pair-verify done");

    // Borrows end with the block, so TEARDOWN can be sent if a step fails.
    let streams = async {
        let session_uuid = rng::uuid();
        session.setup_events(
            &mut channel,
            &ClientInfo {
                name: identity.name,
                model: identity.model,
                os_name: "iPhone OS",
                os_version: identity.os_version,
                os_build_version: identity.os_build,
                source_version: "550.10",
                device_id: identity.device_id,
                mac_address: identity.device_id,
                session_uuid: &session_uuid,
            },
        );
        let resp = tokio::time::timeout(timeout, exchange(&mut control, &mut channel)).await??;
        let event_port = rtsp::event_port(&resp)?;
        tracing::debug!(event_port, "event SETUP done");

        let mut events = tcp::connect(with_port(addr, event_port), timeout).await?;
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
            let record =
                exchange_with_events(&mut control, &mut channel, &mut events, &mut event_channel)
                    .await?;
            let setup =
                exchange_with_events(&mut control, &mut channel, &mut events, &mut event_channel)
                    .await?;
            Ok::<_, Error>((record, setup))
        })
        .await??;
        rtsp::check(&record)?;
        let (data_port, _) = rtsp::data_stream_port(&resp)?;
        tracing::debug!(data_port, "RECORD and data stream SETUP done");

        let data = tcp::connect(with_port(addr, data_port), timeout).await?;
        let stream = DataStream::new(
            keys::data_stream(&secret, seed, Side::Client),
            0x1_0000_0000 | u64::from(rng::u32()),
        );
        Ok::<_, Error>((events, event_channel, data, stream))
    }
    .await;
    let (events, event_channel, data, stream) = match streams {
        Ok(s) => s,
        Err(err) => {
            tracing::debug!(%err, "setup failed");
            teardown(&mut control, &mut channel, &mut session, None).await;
            return Err(err);
        }
    };
    Ok(Connections {
        control,
        channel,
        session,
        events,
        event_channel,
        data,
        stream,
    })
}

fn ok(resp: Message) -> Result<Message, Error> {
    rtsp::check(&resp)?;
    Ok(resp)
}

/// Sends TEARDOWN so the device ends the session, then closes `control`, and
/// `data` if given, with [`tcp::close_gracefully`], so the device reads all
/// sent data. The response is read and dropped. All of it takes at most
/// [`TEARDOWN_TIMEOUT`]. Errors are ignored.
pub(crate) async fn teardown(
    control: &mut TcpStream,
    channel: &mut Channel,
    session: &mut Session,
    data: Option<&mut TcpStream>,
) {
    tracing::debug!("TEARDOWN");
    session.teardown(channel);
    let _ = tokio::time::timeout(TEARDOWN_TIMEOUT, async {
        // The reads below also stop on an error.
        let _ = flush(control, channel).await;
        // After the flush, so the data stream closes after TEARDOWN is sent.
        match data {
            Some(data) => {
                tokio::join!(tcp::close_gracefully(control), tcp::close_gracefully(data));
            }
            None => tcp::close_gracefully(control).await,
        }
    })
    .await;
}

/// Writes all queued bytes of a channel.
pub(crate) async fn flush(stream: &mut TcpStream, channel: &mut Channel) -> Result<(), Error> {
    if channel.has_transmit() {
        tcp::write_all(stream, &channel.take_transmit()).await?;
    }
    Ok(())
}

/// Sends queued requests and waits for the next message.
pub(crate) async fn exchange(
    stream: &mut TcpStream,
    channel: &mut Channel,
) -> Result<Message, Error> {
    flush(stream, channel).await?;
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
) -> Result<Message, Error> {
    flush(stream, channel).await?;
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
                acknowledge_events(events, event_channel).await?;
            }
        }
    }
}

/// Answers all complete event requests with 200.
pub(crate) async fn acknowledge_events(
    events: &mut TcpStream,
    event_channel: &mut Channel,
) -> Result<(), Error> {
    while let Some(req) = event_channel.poll_message()? {
        tracing::trace!(method = ?req.method(), uri = ?req.uri(), "event request");
        event_channel.acknowledge(&req);
    }
    flush(events, event_channel).await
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
