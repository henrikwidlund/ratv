//! Apple time: seconds since 2001-01-01 UTC, negative before.
//!
//! OPACK and plist dates and the times of MRP messages use it.
//! The MRP and Companion docs call it MRP time.

use std::time::{Duration, SystemTime};

/// Time from 1970-01-01 to 2001-01-01.
const COCOA_EPOCH: Duration = Duration::from_hours(271_752);

/// Converts a time to Apple time (seconds since 2001-01-01).
#[must_use]
pub fn cocoa_time(t: SystemTime) -> f64 {
    match t.duration_since(SystemTime::UNIX_EPOCH + COCOA_EPOCH) {
        Ok(d) => d.as_secs_f64(),
        Err(e) => -e.duration().as_secs_f64(),
    }
}

/// Converts Apple time (seconds since 2001-01-01) to a time.
///
/// `None` if `cocoa` is not finite or the time is outside the range of
/// [`SystemTime`].
///
/// ```
/// use std::time::{Duration, SystemTime};
///
/// use ratv_codec::time::{cocoa_time, system_time};
///
/// // 2001-01-01 is 978307200 s after the Unix epoch.
/// let start = SystemTime::UNIX_EPOCH + Duration::from_secs(978_307_200);
/// assert_eq!(system_time(0.0), Some(start));
/// assert_eq!(system_time(1.5), Some(start + Duration::from_millis(1500)));
/// assert_eq!(system_time(f64::NAN), None);
/// assert_eq!(system_time(cocoa_time(start)), Some(start));
/// ```
#[must_use]
pub fn system_time(cocoa: f64) -> Option<SystemTime> {
    let epoch = SystemTime::UNIX_EPOCH + COCOA_EPOCH;
    // NaN takes the second branch and fails there.
    if cocoa >= 0.0 {
        epoch.checked_add(Duration::try_from_secs_f64(cocoa).ok()?)
    } else {
        epoch.checked_sub(Duration::try_from_secs_f64(-cocoa).ok()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cocoa_epoch() {
        assert!(cocoa_time(SystemTime::UNIX_EPOCH + COCOA_EPOCH).abs() < f64::EPSILON);
        assert!((cocoa_time(SystemTime::UNIX_EPOCH) + 978_307_200.0).abs() < 1e-6);
    }

    #[test]
    fn system_time_is_the_inverse() {
        let epoch = SystemTime::UNIX_EPOCH + COCOA_EPOCH;
        assert_eq!(system_time(0.0), Some(epoch));
        assert_eq!(system_time(-0.0), Some(epoch));
        assert_eq!(
            system_time(105.25),
            Some(epoch + Duration::from_millis(105_250))
        );
        // A negative value is a time before 2001.
        assert_eq!(system_time(-5.5), Some(epoch - Duration::from_millis(5500)));
        assert_eq!(system_time(-978_307_200.0), Some(SystemTime::UNIX_EPOCH));
        for secs in [0_u64, 1, 978_307_200, 4_000_000_000] {
            let t = SystemTime::UNIX_EPOCH + Duration::from_secs(secs);
            assert_eq!(system_time(cocoa_time(t)), Some(t), "{secs}");
        }
    }

    #[test]
    fn system_time_out_of_range() {
        for cocoa in [
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::MAX,
            f64::MIN,
            // A `Duration` can hold these, a `SystemTime` cannot.
            1e19,
            -1e19,
        ] {
            assert_eq!(system_time(cocoa), None, "{cocoa}");
        }
    }
}
