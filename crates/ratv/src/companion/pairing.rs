use std::net::SocketAddr;

use ratv_companion::Connection;
use ratv_companion::pairing::ClientInfo;
use ratv_hap::Credentials;
use ratv_hap::pair_setup::{self, ClientIdentity, NeedPin};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tracing::{Instrument, Span};

use super::io::{Step, pairing_step};
use crate::{Error, PairOptions, log, rng, tcp};

/// The device shows a PIN. Call [`PinPrompt::finish`] with it.
pub struct PinPrompt<S> {
    span: Span,
    stream: S,
    conn: Connection,
    state: NeedPin,
    options: PairOptions,
    client_id: String,
}

impl<S> core::fmt::Debug for PinPrompt<S> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("PinPrompt")
            .field("client_id", &self.client_id)
            .finish_non_exhaustive()
    }
}

/// Connects to `addr` and starts pairing. The device shows a PIN when this returns.
/// Fails with [`Error::InvalidArgument`] if `options.timeout` is zero or
/// `options.name` has a control character.
pub async fn pair(addr: SocketAddr, options: &PairOptions) -> Result<PinPrompt<TcpStream>, Error> {
    options.check()?;
    let span = log::session("companion pairing", Some(addr));
    async {
        let stream = tcp::connect(addr, options.timeout).await?;
        start(stream, options, Span::current()).await
    }
    .instrument(span)
    .await
}

/// Starts pairing on an existing stream. Fails with [`Error::InvalidArgument`]
/// if `options.timeout` is zero or `options.name` has a control character.
pub async fn pair_stream<S>(stream: S, options: &PairOptions) -> Result<PinPrompt<S>, Error>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    options.check()?;
    let span = log::session("companion pairing", None);
    start(stream, options, span.clone()).instrument(span).await
}

async fn start<S>(mut stream: S, options: &PairOptions, span: Span) -> Result<PinPrompt<S>, Error>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let mut conn = Connection::new();
    let mut buf = Vec::with_capacity(512);
    let (m1, state) = pair_setup::start(false);
    let m2 = pairing_step(
        &mut stream,
        &mut conn,
        Step::SetupM1,
        &m1,
        &mut buf,
        (options.timeout, options.timeout),
    )
    .await?;
    let state = state.handle_m2(&m2)?;
    tracing::debug!("waiting for PIN");
    Ok(PinPrompt {
        span,
        stream,
        conn,
        state,
        client_id: options.client_id.clone().unwrap_or_else(rng::uuid),
        options: options.clone(),
    })
}

impl<S: AsyncRead + AsyncWrite + Unpin> PinPrompt<S> {
    /// Completes pairing with the PIN shown on the device.
    /// Fails with [`Error::InvalidArgument`] and sends nothing if `pin` is
    /// empty or has a character that is not a digit from 0 to 9. The prompt
    /// is used up then, so pairing must start again.
    /// Check the PIN with [`is_valid_pin`](crate::is_valid_pin) first.
    pub async fn finish(self, pin: &str) -> Result<Credentials, Error> {
        let span = self.span.clone();
        self.finish_inner(pin).instrument(span).await
    }

    async fn finish_inner(mut self, pin: &str) -> Result<Credentials, Error> {
        crate::check_pin(pin)?;
        let mut rng = rng::os();
        let mut buf = Vec::with_capacity(1024);
        let (m3, state) = self.state.submit_pin(pin, &mut rng)?;
        let m4 = pairing_step(
            &mut self.stream,
            &mut self.conn,
            Step::SetupM3,
            &m3,
            &mut buf,
            (self.options.timeout, self.options.timeout),
        )
        .await?;
        let verified = state.handle_m4(&m4)?;
        tracing::debug!("PIN accepted");

        let metadata = ClientInfo {
            account_id: &self.client_id,
            name: &self.options.name,
            model: &self.options.model,
            mac: rng::bytes(),
            alt_irk: rng::bytes(),
        }
        .encode();
        let identity = ClientIdentity {
            id: self.client_id.as_bytes(),
            metadata: Some(&metadata),
        };
        let (m5, state) = verified.exchange(identity, &mut rng);
        let m6 = pairing_step(
            &mut self.stream,
            &mut self.conn,
            Step::SetupM5,
            &m5,
            &mut buf,
            (self.options.timeout, self.options.timeout),
        )
        .await?;
        let credentials = state.handle_m6(&m6)?;
        tracing::debug!("paired");
        Ok(credentials)
    }
}
