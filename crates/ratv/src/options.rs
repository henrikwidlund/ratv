//! Options for connecting and pairing, shared by all protocols.

use std::time::Duration;

use crate::{Argument, Credentials, Error, MacAddress, SecretString, rng};

/// Options for connecting to a device.
///
/// Start from `ClientOptions::default()` and change the fields you need.
/// Connect calls fail with [`Error::InvalidArgument`] if `timeout`,
/// `connect_timeout`, `stall_timeout` or `write_timeout` is zero, or if
/// `airplay_password` is an empty text.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct ClientOptions {
    /// Name we report to the device.
    pub name: String,
    /// Model we report, for example `iPhone14,3`.
    pub model: String,
    /// iOS version we report. Used by MRP.
    pub os_version: String,
    /// iOS build we report. Used by MRP.
    pub os_build: String,
    /// Device id, a MAC address. If `None`, it is made from the
    /// credentials, so it is the same on each connect.
    pub device_id: Option<MacAddress>,
    /// Unique id for `DEVICE_INFO`, usually a UUID. If `None`, it is made
    /// from the credentials, so it is the same on each connect. Used by MRP.
    pub unique_identifier: Option<String>,
    /// Time to wait for each response after connect. A request that is still
    /// in the outbox after this time fails with [`Error::SendTimeout`] and is
    /// not sent. A request that is still being written gives
    /// [`Error::NoAnswer`]. Also the
    /// connect limit if `connect_timeout` is `None`. Must not be zero.
    pub timeout: Duration,
    /// Time to wait for each connect step: the TCP connect, pair-verify and
    /// each setup step. A required step that does not finish in this time
    /// fails the connect; optional ones are skipped. If `stall_timeout` is
    /// set, a stalled connect first starts again once. `None` uses `timeout`.
    /// Must not be zero. Pairing uses [`PairOptions::timeout`].
    pub connect_timeout: Option<Duration>,
    /// If set, a connect step that gets no answer within this time cancels
    /// the connect of that protocol and starts it once more, with
    /// `connect_timeout` (or `timeout`) per step. Helps when packets are
    /// lost, for example right after the network is ready. With `None`,
    /// connect never starts again by itself. Not used unless it is below
    /// `connect_timeout` (or `timeout`). Optional Companion steps that get no
    /// answer within this time are skipped, not started again. Must not be
    /// zero.
    pub stall_timeout: Option<Duration>,
    /// Time a write can wait for the device to read. A write that takes
    /// longer fails with [`Error::Timeout`] and the connection closes. A
    /// write during connect ends at this limit or at the limit of the
    /// connect step, whichever is shorter, and connect then fails with
    /// [`Error::Timeout`]. In Companion pair-verify, [`Error::Timeout`] is
    /// the cause of an `Error::PairingStep`; check with
    /// [`Error::is_timeout`]. Pairing uses [`PairOptions::timeout`]. The
    /// default is 10 s. Must not be zero.
    pub write_timeout: Duration,
    /// Number of requests in sequence that get no answer while the device
    /// sends nothing. Companion then closes the connection. A request that was not sent
    /// in time ([`Error::SendTimeout`]) does not count. Requests during connect
    /// and the close requests of `close` do not count either. A request that
    /// started before another counted timeout does not count. `0` never closes it.
    /// After this close, `closed` returns [`Error::NoAnswer`].
    pub max_silent_timeouts: u32,
    #[cfg_attr(
        all(feature = "companion", feature = "mrp"),
        doc = "Used by [`AppleTv`](crate::AppleTv): right after connect, playback calls"
    )]
    #[cfg_attr(
        not(all(feature = "companion", feature = "mrp")),
        doc = "Used by `AppleTv`: right after connect, playback calls"
    )]
    /// wait until the app's command list arrives, at most until this time
    /// after the MRP connection was set up. Apps may ignore commands sent
    /// before it. Volume calls wait for the volume state in the same way.
    /// `AppleTv::wait_for_state` waits for the command list in the same way.
    /// The list usually comes with the first now playing value, which can
    /// come up to about 0.5 s after connect, so a shorter time can end
    /// before it.
    /// `Duration::ZERO` never waits. The default is 1 s.
    pub state_wait: Duration,
    #[cfg_attr(
        all(feature = "companion", feature = "mrp"),
        doc = "Used by [`AppleTv`](crate::AppleTv): bundle ids of apps that list fast"
    )]
    #[cfg_attr(
        not(all(feature = "companion", feature = "mrp")),
        doc = "Used by `AppleTv`: bundle ids of apps that list fast"
    )]
    /// forward and rewind but do not handle them well. For these apps,
    /// `begin_fast_forward` and `begin_rewind` skip instead when the app
    /// lists skip. The default has Disney+, which does not stop when asked:
    /// it continues, or goes back to the start position. For these apps,
    /// `skip` while paused acts as while playing, see `seek_skips_while_paused`.
    pub skip_only_apps: Vec<String>,
    #[cfg_attr(
        all(feature = "companion", feature = "mrp"),
        doc = "Used by [`AppleTv::skip`](crate::AppleTv::skip): while the item is"
    )]
    #[cfg_attr(
        not(all(feature = "companion", feature = "mrp")),
        doc = "Used by `AppleTv::skip`: while the item is"
    )]
    /// paused, it seeks instead of sending a skip. The rules are in its
    /// docs. The default is true.
    pub seek_skips_while_paused: bool,
    #[cfg_attr(
        all(feature = "companion", feature = "mrp"),
        doc = "Used by [`AppleTv::play_pause`](crate::AppleTv::play_pause): when"
    )]
    #[cfg_attr(
        not(all(feature = "companion", feature = "mrp")),
        doc = "Used by `AppleTv::play_pause`: when"
    )]
    /// nothing plays, it presses the `PlayPause` key, which goes to the app
    /// on the screen. The rules are in its docs. The default is false.
    pub play_pause_key_when_nothing_plays: bool,
    /// AirPlay password of the device ("Require Password" in its AirPlay
    /// settings). Used by the MRP connect. `None` by default.
    ///
    /// When the device asks for the password and this is `None`, the MRP
    /// connect fails with an error for which `Error::is_password_required`
    /// is true. When the device does not accept the password,
    /// `Error::is_password_rejected` is true. When the device has locked the
    /// check after wrong passwords, `Error::is_password_locked` is true.
    /// Every text that is not empty is used as it is. With an empty text,
    /// every connect call fails with
    /// `Error::InvalidArgument(Argument::Password)` and sends nothing.
    pub airplay_password: Option<SecretString>,
}

impl ClientOptions {
    /// Fails with [`Error::InvalidArgument`] if a time limit is zero or the
    /// AirPlay password is empty.
    pub(crate) fn check(&self) -> Result<(), Error> {
        let invalid = |argument| Err(Error::InvalidArgument(argument));
        if self.timeout.is_zero() {
            return invalid(Argument::Timeout);
        }
        if self.connect_timeout.is_some_and(|t| t.is_zero()) {
            return invalid(Argument::ConnectTimeout);
        }
        if self.stall_timeout.is_some_and(|t| t.is_zero()) {
            return invalid(Argument::StallTimeout);
        }
        if self.write_timeout.is_zero() {
            return invalid(Argument::WriteTimeout);
        }
        if let Some(password) = &self.airplay_password {
            crate::check_password(password)?;
        }
        Ok(())
    }

    /// `device_id`, or the id made from the credentials.
    pub(crate) fn device_id_for(&self, credentials: &Credentials) -> MacAddress {
        self.device_id
            .unwrap_or_else(|| rng::stable_device_id(credentials.client_id()))
    }

    /// Time to wait for each connect step.
    pub(crate) fn connect_step(&self) -> Duration {
        self.connect_timeout.unwrap_or(self.timeout)
    }

    /// Runs `connect` with `stall_timeout` per step. If a step got no answer,
    /// runs it once more with `connect_timeout` (or `timeout`) per step.
    pub(crate) async fn connect_with_retry<T, F, Fut>(&self, mut connect: F) -> Result<T, Error>
    where
        F: FnMut(Duration) -> Fut,
        Fut: Future<Output = Result<T, Error>>,
    {
        let step = self.connect_step();
        if let Some(stall) = self.stall_timeout.filter(|s| *s < step) {
            match connect(stall).await {
                Err(err) if err.is_stall() => {
                    tracing::debug!(%err, "connect stalled, starting again");
                }
                result => return result,
            }
        }
        connect(step).await
    }
}

impl Default for ClientOptions {
    fn default() -> Self {
        Self {
            name: "ratv".into(),
            model: "iPhone14,3".into(),
            os_version: "17.0".into(),
            os_build: "21A329".into(),
            device_id: None,
            unique_identifier: None,
            timeout: Duration::from_secs(5),
            connect_timeout: None,
            stall_timeout: None,
            write_timeout: Duration::from_secs(10),
            max_silent_timeouts: 2,
            state_wait: Duration::from_secs(1),
            skip_only_apps: vec!["com.disney.disneyplus".into()],
            seek_skips_while_paused: true,
            play_pause_key_when_nothing_plays: false,
            airplay_password: None,
        }
    }
}

/// Options for pairing.
///
/// Start from `PairOptions::default()` and change the fields you need.
/// Pairing fails with [`Error::InvalidArgument`] if `timeout` is zero or
/// `name` has a control character.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct PairOptions {
    /// Name shown in the device settings. Over AirPlay, it is also shown with
    /// the PIN; Companion sends it only after the PIN. Pairing fails
    /// with [`Error::InvalidArgument`] if it has a control character, for
    /// example a line break.
    pub name: String,
    /// Model we report, for example `iPhone14,3`. Used by Companion.
    pub model: String,
    /// Pairing identifier. A random UUID is used when `None`.
    pub client_id: Option<String>,
    /// Time to wait for the connection and each response, and for each
    /// write. Pairing fails with [`Error::InvalidArgument`] if it is zero.
    pub timeout: Duration,
}

impl PairOptions {
    /// Fails with [`Error::InvalidArgument`] if `timeout` is zero or `name`
    /// has a control character. AirPlay sends the name in a header line.
    pub(crate) fn check(&self) -> Result<(), Error> {
        if self.timeout.is_zero() {
            return Err(Error::InvalidArgument(Argument::Timeout));
        }
        if self.name.chars().any(char::is_control) {
            return Err(Error::InvalidArgument(Argument::Name));
        }
        Ok(())
    }
}

impl Default for PairOptions {
    fn default() -> Self {
        Self {
            name: "ratv".into(),
            model: "iPhone14,3".into(),
            client_id: None,
            timeout: Duration::from_secs(5),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults() {
        let c = ClientOptions::default();
        let p = PairOptions::default();
        assert_eq!(
            (c.timeout, p.timeout),
            (Duration::from_secs(5), Duration::from_secs(5))
        );
        assert_eq!(c.model, p.model);
        assert_eq!(c.stall_timeout, None);
        assert_eq!(c.write_timeout, Duration::from_secs(10));
        assert_eq!(c.connect_timeout, None);
        assert_eq!(c.connect_step(), c.timeout);
        assert_eq!(c.max_silent_timeouts, 2);
        assert_eq!(c.state_wait, Duration::from_secs(1));
        assert_eq!(c.skip_only_apps, ["com.disney.disneyplus"]);
        assert!(c.seek_skips_while_paused);
        assert!(!c.play_pause_key_when_nothing_plays);
        assert!(c.airplay_password.is_none());
    }

    #[test]
    fn debug_hides_the_airplay_password() {
        let c = ClientOptions {
            airplay_password: Some(SecretString::from("hunter2-airplay")),
            ..ClientOptions::default()
        };
        // The copy holds the password too.
        let text = format!("{c:?} {:?}", c.clone());
        assert!(text.contains("airplay_password: Some("), "{text}");
        assert!(!text.contains("hunter2"), "{text}");
    }

    #[test]
    fn check_refuses_zero_times() {
        let zero = Duration::ZERO;
        let invalid = |options: ClientOptions| match options.check() {
            Err(Error::InvalidArgument(argument)) => argument,
            other => panic!("{other:?}"),
        };
        let base = ClientOptions::default;
        assert!(base().check().is_ok());
        let c = ClientOptions {
            timeout: zero,
            ..base()
        };
        assert_eq!(invalid(c), Argument::Timeout);
        // `timeout` is still checked when `connect_timeout` is set.
        let c = ClientOptions {
            timeout: zero,
            connect_timeout: Some(Duration::from_secs(1)),
            ..base()
        };
        assert_eq!(invalid(c), Argument::Timeout);
        let c = ClientOptions {
            connect_timeout: Some(zero),
            ..base()
        };
        assert_eq!(invalid(c), Argument::ConnectTimeout);
        let c = ClientOptions {
            stall_timeout: Some(zero),
            ..base()
        };
        assert_eq!(invalid(c), Argument::StallTimeout);
        let c = ClientOptions {
            write_timeout: zero,
            ..base()
        };
        assert_eq!(invalid(c), Argument::WriteTimeout);

        // Values that have a meaning are accepted.
        let c = ClientOptions {
            timeout: Duration::from_nanos(1),
            connect_timeout: Some(Duration::MAX),
            stall_timeout: Some(Duration::MAX),
            write_timeout: Duration::from_nanos(1),
            max_silent_timeouts: 0,
            state_wait: zero,
            skip_only_apps: Vec::new(),
            ..base()
        };
        assert!(c.check().is_ok());
        let c = ClientOptions {
            timeout: Duration::MAX,
            ..base()
        };
        assert!(c.check().is_ok());

        assert!(PairOptions::default().check().is_ok());
        let p = PairOptions {
            timeout: zero,
            ..PairOptions::default()
        };
        assert!(matches!(
            p.check(),
            Err(Error::InvalidArgument(Argument::Timeout))
        ));
        let p = PairOptions {
            timeout: Duration::from_nanos(1),
            ..PairOptions::default()
        };
        assert!(p.check().is_ok());
    }

    #[test]
    fn check_refuses_an_empty_airplay_password() {
        let with = |password: &str| ClientOptions {
            airplay_password: Some(SecretString::from(password)),
            ..ClientOptions::default()
        };
        assert!(matches!(
            with("").check(),
            Err(Error::InvalidArgument(Argument::Password))
        ));
        assert!(with(" ").check().is_ok());
    }

    #[test]
    fn check_refuses_control_characters_in_the_name() {
        for name in [
            "a\r\nX-Other: 1",
            "a\nb",
            "a\rb",
            "a\tb",
            "a\0b",
            "a\u{7f}b",
            "a\u{85}b",
        ] {
            let p = PairOptions {
                name: name.into(),
                ..PairOptions::default()
            };
            assert!(
                matches!(p.check(), Err(Error::InvalidArgument(Argument::Name))),
                "{name:?}"
            );
        }
        for name in ["", "Living Room", "Wohnzimmer \u{fc}", "\u{1f4fa} TV"] {
            let p = PairOptions {
                name: name.into(),
                ..PairOptions::default()
            };
            assert!(p.check().is_ok(), "{name:?}");
        }
    }

    #[tokio::test]
    async fn retry_uses_connect_step() {
        let mut c = ClientOptions {
            connect_timeout: Some(Duration::from_secs(2)),
            stall_timeout: Some(Duration::from_secs(1)),
            ..ClientOptions::default()
        };
        assert_eq!(c.connect_step(), Duration::from_secs(2));
        let mut steps = Vec::new();
        let result: Result<(), Error> = c
            .connect_with_retry(|step| {
                steps.push(step);
                async { Err(Error::Timeout) }
            })
            .await;
        assert!(matches!(result, Err(Error::Timeout)));
        assert_eq!(steps, [Duration::from_secs(1), Duration::from_secs(2)]);

        // No retry when the stall limit is not below the connect limit.
        c.stall_timeout = Some(Duration::from_secs(3));
        steps.clear();
        let _ = c
            .connect_with_retry(|step| {
                steps.push(step);
                async { Err::<(), _>(Error::Timeout) }
            })
            .await;
        assert_eq!(steps, [Duration::from_secs(2)]);
    }
}
