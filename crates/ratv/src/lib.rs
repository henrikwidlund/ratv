//! Control Apple TV devices on the local network.
#![doc = ""]
#![cfg_attr(
    all(feature = "companion", feature = "mrp"),
    doc = "- [`AppleTv`]: one handle that uses Companion and MRP together."
)]
#![cfg_attr(
    feature = "companion",
    doc = "- [`companion`]: pairing, buttons, touch, text input, Siri, apps, power and volume."
)]
#![cfg_attr(
    feature = "mrp",
    doc = "- [`mrp`]: now playing, playback commands and buttons over AirPlay 2."
)]
#![cfg_attr(
    feature = "discovery",
    doc = "- [`discovery`]: find devices with mDNS."
)]
//!
//! The protocol crates (`ratv-codec`, `ratv-hap`, `ratv-companion`,
//! `ratv-airplay`, `ratv-mrp`, `ratv-discovery`) are sans-IO. This crate runs
//! them with tokio.
//!
//! ```no_run
//! # #[cfg(feature = "companion")]
//! # async fn run() -> Result<(), ratv::Error> {
//! use ratv::companion::{self, ClientOptions, HidCommand};
//!
//! let addr = "192.168.1.20:49153".parse().unwrap();
//!
//! // First time: pair with the PIN shown on the TV and store the credentials.
//! let prompt = companion::pair(addr, &companion::PairOptions::default()).await?;
//! let credentials = prompt.finish("1234").await?;
//! let stored = credentials.to_secret_string();
//!
//! // Later: connect with the stored credentials.
//! use ratv::ExposeSecret;
//! let credentials = stored.expose_secret().parse().unwrap();
//! let client = companion::Client::connect(addr, &credentials, &ClientOptions::default()).await?;
//! client.press(HidCommand::Select).await?;
//! client.set_volume(0.3).await?;
//! client.launch_app("com.netflix.Netflix").await?;
//! # Ok(())
//! # }
//! ```

#![cfg_attr(docsrs, feature(doc_cfg))]

#[cfg(feature = "mrp")]
mod airplay;
#[cfg(all(feature = "companion", feature = "mrp"))]
mod apple_tv;
#[cfg(feature = "companion")]
pub mod companion;
#[cfg(feature = "discovery")]
pub mod discovery;
mod error;
#[cfg(any(feature = "companion", feature = "mrp"))]
mod link;
#[cfg(any(feature = "companion", feature = "mrp"))]
mod log;
#[cfg(any(feature = "companion", feature = "mrp"))]
mod mac;
#[cfg(feature = "mrp")]
pub mod mrp;
#[cfg(all(feature = "companion", feature = "mrp"))]
mod now_playing;
#[cfg(any(feature = "companion", feature = "mrp"))]
mod options;
#[cfg(all(feature = "companion", feature = "mrp"))]
mod paused_skips;
#[cfg(any(feature = "companion", feature = "mrp"))]
mod rng;
#[cfg(all(feature = "companion", feature = "mrp"))]
mod siri;
#[cfg(any(feature = "companion", feature = "mrp"))]
mod tcp;
#[cfg(feature = "companion")]
mod touch;

#[cfg(all(feature = "companion", feature = "mrp"))]
pub use apple_tv::{AppleTv, Endpoints, Key, KeyHold, PinPrompt, Protocol, pair};
#[cfg(feature = "companion")]
pub use companion::{Account, App, AppDetails, AttentionState, MediaControlFlags, TextField};
pub use error::{Argument, Error};
#[cfg(any(feature = "companion", feature = "mrp"))]
pub use mac::MacAddress;
#[cfg(any(feature = "companion", feature = "mrp"))]
pub use options::{ClientOptions, PairOptions};
#[cfg(all(feature = "companion", feature = "mrp"))]
pub use siri::Siri;
#[cfg(feature = "companion")]
pub use touch::SwipeDirection;

/// Time after which a unit test that waits for something that must come
/// fails. Long, so that slow machines pass too. A wait that works ends when
/// the thing comes. The same as `WAIT_LIMIT` of the integration tests, see
/// `tests/support/watched.rs`. The test `tests/wait_limit.rs` checks this.
#[cfg(test)]
#[allow(dead_code, reason = "the tests of some features do not wait")]
const WAIT_LIMIT: std::time::Duration = std::time::Duration::from_secs(15);

/// Checks a volume and limits it to 0.0 to 1.0. -0.0 becomes 0.0.
#[cfg(any(feature = "companion", feature = "mrp"))]
const fn volume_level(volume: f32) -> Result<f32, Error> {
    if volume.is_nan() {
        return Err(Error::InvalidArgument(Argument::Volume));
    }
    // `+ 0.0` turns -0.0 into 0.0.
    Ok(volume.clamp(0.0, 1.0) + 0.0)
}

/// A receiver for `sender`. When the task that sends has ended, the
/// receiver is closed.
#[cfg(any(feature = "companion", feature = "mrp"))]
fn subscribe<T: Clone>(
    sender: &tokio::sync::broadcast::WeakSender<T>,
) -> tokio::sync::broadcast::Receiver<T> {
    sender
        .upgrade()
        .map_or_else(|| tokio::sync::broadcast::channel(1).1, |tx| tx.subscribe())
}

/// True if `pin` can be a pairing PIN: not empty and only the digits 0 to 9.
///
/// `PinPrompt::finish` fails for any other PIN and uses up the prompt, so
/// pairing must start again. Check the input of the user with this first.
///
/// A device that requires an AirPlay password shows no PIN. The rule does not
/// apply to the password: give it to `PinPrompt::finish_with_password`.
///
/// ```
/// assert!(ratv::is_valid_pin("1234"));
/// assert!(!ratv::is_valid_pin("12a4"));
/// assert!(!ratv::is_valid_pin(""));
/// ```
#[cfg(any(feature = "companion", feature = "mrp"))]
#[must_use]
pub fn is_valid_pin(pin: &str) -> bool {
    !pin.is_empty() && pin.bytes().all(|b| b.is_ascii_digit())
}

/// Checks a pairing PIN, see [`is_valid_pin`].
#[cfg(any(feature = "companion", feature = "mrp"))]
fn check_pin(pin: &str) -> Result<(), Error> {
    if is_valid_pin(pin) {
        Ok(())
    } else {
        Err(Error::InvalidArgument(Argument::Pin))
    }
}

/// Gives the text of a pairing password. Fails if it is empty.
#[cfg(any(feature = "companion", feature = "mrp"))]
fn check_password(password: &SecretString) -> Result<&str, Error> {
    match password.expose_secret() {
        "" => Err(Error::InvalidArgument(Argument::Password)),
        text => Ok(text),
    }
}

/// Checks that a number is finite.
#[cfg(any(feature = "companion", feature = "mrp"))]
const fn finite(value: f64, argument: Argument) -> Result<f64, Error> {
    if !value.is_finite() {
        return Err(Error::InvalidArgument(argument));
    }
    Ok(value)
}

#[cfg(all(doctest, feature = "companion", feature = "mrp", feature = "discovery"))]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;
pub use ratv_hap::{Credentials, ExposeSecret, SecretString};

#[cfg(all(test, any(feature = "companion", feature = "mrp")))]
mod tests {
    use super::*;

    #[test]
    fn volume_level_limits() {
        assert!(volume_level(f32::NAN).is_err());
        assert_eq!(volume_level(2.0).unwrap(), 1.0);
        assert_eq!(volume_level(f32::NEG_INFINITY).unwrap(), 0.0);
        assert!(volume_level(-0.0).unwrap().is_sign_positive());
    }

    #[test]
    fn pin_rule() {
        for pin in ["0", "1234", "00000000"] {
            assert!(is_valid_pin(pin), "{pin:?}");
            assert!(check_pin(pin).is_ok(), "{pin:?}");
        }
        // Arabic-Indic digits are not ASCII digits.
        for pin in ["", "12a4", "12 34", "1234\n", "-123", "١٢٣٤"] {
            assert!(!is_valid_pin(pin), "{pin:?}");
            assert!(
                matches!(check_pin(pin), Err(Error::InvalidArgument(Argument::Pin))),
                "{pin:?}"
            );
        }
    }

    #[test]
    fn password_rule() {
        for text in ["0", "1234", "hunter2-airplay", " ", "\n"] {
            let password = SecretString::from(text);
            assert_eq!(check_password(&password).unwrap(), text);
        }
        assert!(matches!(
            check_password(&SecretString::from("")),
            Err(Error::InvalidArgument(Argument::Password))
        ));
    }
}
