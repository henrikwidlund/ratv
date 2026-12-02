//! Keyed archives in Companion events: now playing and Siri status.
#![no_main]

use libfuzzer_sys::fuzz_target;
use ratv_codec::opack::Encoder;
use ratv_companion::message::{Event, Message};
use ratv_companion::now_playing::NowPlaying;

fn event(id: &str, key: &str, data: &[u8], list: bool) -> Vec<u8> {
    let mut out = Vec::new();
    Encoder::new(&mut out).dict(3, |e| {
        e.str("_i").str(id);
        // Event.
        e.str("_t").int(1);
        e.str("_c").dict(1, |e| {
            e.str(key);
            if list {
                e.array(1, |e| {
                    e.data(data);
                });
            } else {
                e.data(data);
            }
        });
    });
    out
}

fuzz_target!(|data: &[u8]| {
    let raw = event("NowPlayingInfo", "NowPlayingInfoKey", data, false);
    if let Ok(msg) = Message::decode(&raw) {
        let mut np = NowPlaying::default();
        let first = np.apply(&msg);
        // An event that cannot be read changes nothing.
        if first.is_err() {
            assert_eq!(np, NowPlaying::default());
        }
        // A position that is not finite is `None`, also for extreme times.
        // Also not below 0 or above a duration greater than 0.
        let max = np.duration.filter(|d| *d > 0.0).unwrap_or(f64::MAX);
        for now in [0.0, 1e308, -1e308, f64::NAN] {
            assert!(
                np.position(now)
                    .is_none_or(|p| p.is_finite() && (0.0..=max).contains(&p))
            );
        }
        // A time before the timestamp does not move the position back.
        if let Some(ts) = np.elapsed_timestamp {
            assert_eq!(np.position(ts - 1.0), np.position(ts));
        }
        // The Companion copy gives the same result as the MRP function.
        let ts = np.elapsed_timestamp.unwrap_or(0.0);
        for now in [0.0, 1e308, -1e308, f64::NAN, ts, ts - 1.0] {
            assert_eq!(
                np.position(now),
                ratv_mrp::position(np.elapsed, np.elapsed_timestamp, np.rate, np.duration, now)
            );
        }
        // Numbers that are not finite are dropped, so the same event again
        // is no change.
        assert!(np.rate.is_none_or(f32::is_finite));
        for v in [np.duration, np.elapsed, np.elapsed_timestamp] {
            assert!(v.is_none_or(f64::is_finite));
        }
        assert_eq!(np.apply(&msg), first.map(|_| false));
    }
    // Any field values, also the NaN and infinite values that `apply` drops,
    // and subnormal values. The first byte says which fields are set.
    if let Some((&set, rest)) = data.split_first()
        && let Some(bytes) = rest.first_chunk::<36>()
    {
        let f64_at = |i: usize| f64::from_le_bytes(bytes[i..i + 8].try_into().unwrap());
        let some = |bit: u8, v: f64| (set & bit != 0).then_some(v);
        let mut np = NowPlaying::default();
        np.elapsed = some(1, f64_at(0));
        np.elapsed_timestamp = some(2, f64_at(8));
        np.duration = some(4, f64_at(16));
        np.rate = (set & 8 != 0).then(|| f32::from_le_bytes(bytes[24..28].try_into().unwrap()));
        let now = f64_at(28);
        // The Companion copy gives the same result as the MRP function. The
        // results are never `Some(NaN)`.
        let position = np.position(now);
        assert_eq!(
            position,
            ratv_mrp::position(np.elapsed, np.elapsed_timestamp, np.rate, np.duration, now)
        );
        // `None` without a finite `elapsed` or a finite `now`. Else finite, not
        // below 0 and not above a duration greater than 0.
        if !now.is_finite() || !np.elapsed.is_some_and(f64::is_finite) {
            assert_eq!(position, None);
        }
        let max = np
            .duration
            .filter(|d| d.is_finite() && *d > 0.0)
            .unwrap_or(f64::INFINITY);
        assert!(position.is_none_or(|p| p.is_finite() && (0.0..=max).contains(&p)));
        // A time before the timestamp does not move the position back.
        if let Some(ts) = np.elapsed_timestamp.filter(|ts| ts.is_finite()) {
            assert_eq!(np.position(ts - 1.0), np.position(ts));
            if now.is_finite() && now < ts {
                assert_eq!(position, np.position(ts));
            }
        }
        // Without a finite timestamp and rate, the result is `elapsed`.
        if !np.elapsed_timestamp.is_some_and(f64::is_finite) || !np.rate.is_some_and(f32::is_finite)
        {
            assert_eq!(
                position,
                ratv_mrp::position(np.elapsed, None, None, np.duration, now)
            );
        }
        // A duration that is not finite, or not greater than 0, is no limit.
        // A duration of +inf gives the same result as no limit.
        if !np.duration.is_some_and(|d| d.is_finite() && d > 0.0) {
            assert_eq!(
                position,
                ratv_mrp::position(np.elapsed, np.elapsed_timestamp, np.rate, None, now)
            );
        }
    }
    let raw = event("SiriStatus", "deviceCapabilitiesV2", data, true);
    if let Ok(msg) = Message::decode(&raw) {
        let _ = Event::parse(&msg);
    }
});
