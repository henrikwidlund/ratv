use std::net::SocketAddr;

use ratv_companion::Connection;
use ratv_companion::pairing::ClientInfo;
use ratv_hap::Credentials;
use ratv_hap::pair_setup::{self, ClientIdentity, NeedPin};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tracing::{Instrument, Span};

use super::io::{Step, pairing_step};
use crate::{Error, PairOptions, SecretString, log, rng, tcp};

/// The device shows a PIN. Call [`PinPrompt::finish`] with it.
/// A device that requires an AirPlay password shows no PIN. Call
/// [`PinPrompt::finish_with_password`] with the password then.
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
///
/// A device that requires an AirPlay password shows no PIN: finish with
/// [`PinPrompt::finish_with_password`] then.
///
/// Fails, with nothing shown on the device, when "Allow Access" in its
/// AirPlay settings is "Only People Sharing This Home".
/// [`Error::is_access_denied`] is true for the error.
///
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
    ///
    /// A device that requires an AirPlay password shows no PIN: use
    /// [`finish_with_password`](Self::finish_with_password) then.
    pub async fn finish(self, pin: &str) -> Result<Credentials, Error> {
        let span = self.span.clone();
        async {
            crate::check_pin(pin)?;
            self.finish_inner(pin, "PIN accepted").await
        }
        .instrument(span)
        .await
    }

    /// Completes pairing with the AirPlay password of the device as the
    /// secret. Use it when the device requires an AirPlay password ("Require
    /// Password" in its AirPlay settings): it shows no PIN then.
    /// `Device::airplay_password_required` of a scan tells it.
    ///
    /// Fails with [`Error::InvalidArgument`] and sends nothing if `password`
    /// is empty. The prompt is used up then, so pairing must start again.
    /// Every other text is used as it is. A wrong password fails with the
    /// error of the device, as a wrong PIN does. Whether such a try counts
    /// toward the lock of `Error::is_password_locked` is not known.
    pub async fn finish_with_password(self, password: &SecretString) -> Result<Credentials, Error> {
        let span = self.span.clone();
        async {
            let password = crate::check_password(password)?;
            self.finish_inner(password, "password accepted").await
        }
        .instrument(span)
        .await
    }

    /// Runs pair-setup M3 to M6 with `secret`, the PIN or the password.
    /// Logs `accepted` when the device took it.
    async fn finish_inner(
        mut self,
        secret: &str,
        accepted: &'static str,
    ) -> Result<Credentials, Error> {
        let mut rng = rng::os();
        let mut buf = Vec::with_capacity(1024);
        let (m3, state) = self.state.submit_pin(secret, &mut rng)?;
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
        tracing::debug!("{accepted}");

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
