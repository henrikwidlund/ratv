//! Skips while paused, sent as seeks, see
//! [`ClientOptions::seek_skips_while_paused`](crate::ClientOptions::seek_skips_while_paused).
//!
//! In the Apple TV app on tvOS 27.2.1, the first skip after a pause is
//! dropped: the device answers, but the position does not move. Skips that
//! follow less than about 4 s apart show no new position while paused; at
//! play, the video jumps by all of them. A seek always moves. The device
//! reports a seek up to about 1 s later, so fast skips build on the last seek
//! target.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use tokio::time::Instant;

use crate::mrp::NowPlaying;

/// Time after the last seek in which a skip builds on its target.
const CHAIN_TIME: Duration = Duration::from_secs(3);

/// Seconds by which a reported position can be outside the range of a chain
/// and still count as a position of it.
const REPORT_TOLERANCE: f64 = 0.5;

/// The values of now playing that decide how a skip is sent.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct View {
    /// The position in seconds.
    pub(crate) position: f64,
    /// The length in seconds, if known and above 0.
    pub(crate) duration: Option<f64>,
    /// Hash of the app, content id and title.
    pub(crate) item: u64,
}

impl View {
    /// The values of `np` at `now` (MRP time). `None` if the position is
    /// not known.
    pub(crate) fn of(np: &NowPlaying, now: f64) -> Option<Self> {
        let position = np.position(now)?;
        let mut h = DefaultHasher::new();
        (&np.app, &np.content_identifier, &np.title).hash(&mut h);
        Some(Self {
            position,
            duration: np.known_duration(),
            item: h.finish(),
        })
    }
}

/// Seeks sent for skips or a seek while paused, one after the other.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Chain {
    /// Target of the last seek.
    target: f64,
    /// Lowest of the start position and all targets. While the device has not
    /// reported the last seek yet, it can report a position from `low` to
    /// `high`: the start or an earlier target.
    low: f64,
    /// Highest of the start position and all targets, see `low`.
    high: f64,
    /// Time of the last seek.
    at: Instant,
    /// [`View::item`] of the start.
    item: u64,
}

/// The chain of seeks of a handle. Its clones share it.
#[derive(Debug, Default)]
pub(crate) struct PausedSkips(Mutex<Option<Chain>>);

impl PausedSkips {
    fn chain(&self) -> std::sync::MutexGuard<'_, Option<Chain>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Target of a seek for a skip of `seconds` while paused, see
    /// [`add`](Self::add).
    pub(crate) fn skip(&self, view: View, seconds: f64, now: Instant) -> f64 {
        self.add(view, now, |base| base + seconds)
    }

    /// Adds a seek to `to` while paused, so that a skip right after it
    /// builds on `to` and not on the old report, see [`add`](Self::add).
    pub(crate) fn seek(&self, view: View, to: f64, now: Instant) {
        self.add(view, now, |_| to);
    }

    /// Adds a seek to the chain and returns its target. `target` gets the
    /// base: the last target within [`CHAIN_TIME`] of the last seek, for the
    /// same item, and while the report is in the range of the chain; else
    /// the report, and a new chain starts. The target is at least 0 and at
    /// most the known length.
    fn add(&self, view: View, now: Instant, target: impl FnOnce(f64) -> f64) -> f64 {
        let mut chain = self.chain();
        let pos = view.position;
        let last = chain.filter(|c| {
            c.item == view.item
                && now.saturating_duration_since(c.at) < CHAIN_TIME
                && pos >= c.low - REPORT_TOLERANCE
                && pos <= c.high + REPORT_TOLERANCE
        });
        let (base, low, high) = last.map_or((pos, pos, pos), |c| (c.target, c.low, c.high));
        let target = target(base).max(0.0);
        let target = view.duration.map_or(target, |d| target.min(d));
        *chain = Some(Chain {
            target,
            low: low.min(target),
            high: high.max(target),
            at: now,
            item: view.item,
        });
        target
    }

    /// Ends the chain, so the next skip starts from the report.
    pub(crate) fn end(&self) {
        *self.chain() = None;
    }

    /// A guard that ends the chain when it is dropped, unless
    /// [`EndGuard::keep`] is called.
    pub(crate) const fn end_guard(&self) -> EndGuard<'_> {
        EndGuard(Some(self))
    }
}

/// Ends the chain of [`PausedSkips`] when dropped, unless kept. A seek that
/// failed or was canceled may not have been sent.
#[must_use]
pub(crate) struct EndGuard<'a>(Option<&'a PausedSkips>);

impl EndGuard<'_> {
    /// Keeps the chain.
    pub(crate) fn keep(mut self) {
        self.0 = None;
    }
}

impl Drop for EndGuard<'_> {
    fn drop(&mut self) {
        if let Some(p) = self.0 {
            p.end();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(position: f64) -> View {
        View {
            position,
            duration: Some(240.0),
            item: 1,
        }
    }

    #[test]
    fn skip_builds_on_the_last_target() {
        let s = PausedSkips::default();
        let now = Instant::now();
        // The report stays at 100 s while the device has not reported the seeks.
        assert_eq!(s.skip(view(100.0), 10.0, now), 110.0);
        assert_eq!(s.skip(view(100.0), 10.0, now), 120.0);
        // The first seek is reported.
        assert_eq!(s.skip(view(110.0), 10.0, now), 130.0);
        assert_eq!(s.skip(view(130.0), -10.0, now), 120.0);
    }

    #[test]
    fn skip_is_clamped() {
        let s = PausedSkips::default();
        let now = Instant::now();
        assert_eq!(s.skip(view(5.0), -10.0, now), 0.0);
        s.end();
        assert_eq!(s.skip(view(235.0), 10.0, now), 240.0);
        s.end();
        let unknown = View {
            duration: None,
            ..view(235.0)
        };
        assert_eq!(s.skip(unknown, 10.0, now), 245.0);
    }

    #[test]
    fn skip_starts_from_the_report() {
        let s = PausedSkips::default();
        let now = Instant::now();
        assert_eq!(s.skip(view(100.0), 10.0, now), 110.0);
        // Out of the range 100 s to 110 s, with the tolerance.
        assert_eq!(s.skip(view(110.75), 10.0, now), 120.75);
        // Out of the range 110.75 s to 120.75 s.
        assert_eq!(s.skip(view(110.0), 10.0, now), 120.0);
        assert_eq!(s.skip(view(109.25), 10.0, now), 119.25);
        // At the low edge of the range 109.25 s to 119.25 s, the chain is kept.
        assert_eq!(s.skip(view(108.75), 10.0, now), 129.25);
        // After the time limit.
        let later = now + CHAIN_TIME;
        assert_eq!(s.skip(view(110.0), 10.0, later), 120.0);
        // Another item.
        let other = View {
            item: 2,
            ..view(120.0)
        };
        assert_eq!(s.skip(other, 10.0, later), 130.0);
        // After an end.
        s.end();
        assert_eq!(s.skip(other, 10.0, later), 130.0);
    }

    #[test]
    fn end_guard_ends_unless_kept() {
        let s = PausedSkips::default();
        let now = Instant::now();
        s.skip(view(100.0), 10.0, now);
        s.end_guard().keep();
        assert_eq!(s.skip(view(100.0), 10.0, now), 120.0);
        drop(s.end_guard());
        assert_eq!(s.skip(view(100.0), 10.0, now), 110.0);
    }

    #[test]
    fn seek_starts_a_chain() {
        let s = PausedSkips::default();
        let now = Instant::now();
        s.seek(view(100.0), 50.0, now);
        // The report is still the old position, inside the range.
        assert_eq!(s.skip(view(100.0), 10.0, now), 60.0);
        assert_eq!(s.skip(view(50.0), 10.0, now), 70.0);
        // A seek keeps the range of the chain: the device can still report
        // an earlier target.
        s.end();
        s.skip(view(100.0), 10.0, now);
        s.seek(view(100.0), 50.0, now);
        assert_eq!(s.skip(view(110.0), -10.0, now), 40.0);
        // A target past the length or below 0 is clamped.
        s.end();
        s.seek(view(100.0), 1000.0, now);
        assert_eq!(s.skip(view(100.0), -10.0, now), 230.0);
        s.end();
        s.seek(view(100.0), -5.0, now);
        assert_eq!(s.skip(view(100.0), 10.0, now), 10.0);
    }
}
