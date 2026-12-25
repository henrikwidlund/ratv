//! Swipe timing, touch clock and coordinates for Companion touch events.

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use ratv_companion::message::TouchPhase;

use crate::Error;

/// Time between touch events of a swipe.
pub(crate) const STEP: Duration = Duration::from_millis(16);

/// Width and height of the touch area, in units.
const AREA: u16 = 1000;

/// Units from the start point of a [`swipe_direction`] stroke to the edge.
const STROKE: u32 = 800;

/// Longest distance of [`swipe_direction`], in touch areas.
const MAX_DISTANCE: f64 = 8.0;

/// Start of the touch clock of the process.
static CLOCK: OnceLock<Instant> = OnceLock::new();

/// Starts the touch clock at the first call.
pub(crate) fn start_clock() {
    CLOCK.get_or_init(Instant::now);
}

/// Time since the start of the touch clock, in nanoseconds. It never goes
/// back, and it does not start again with a new connection.
pub(crate) fn clock_ns() -> u64 {
    u64::try_from(CLOCK.get_or_init(Instant::now).elapsed().as_nanos()).unwrap_or(u64::MAX)
}

/// Coordinate in units of the touch area. `v` is limited to 0.0 to 1.0 and
/// the result is cut toward zero. NaN gives 0.
// Limited to the area, so the cast only cuts the fraction.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub(crate) fn units(v: f64) -> u16 {
    (v.clamp(0.0, 1.0) * f64::from(AREA)) as u16
}

/// Direction of a swipe with
/// [`swipe_direction`](crate::companion::Client::swipe_direction). Each
/// stroke starts at the start point of its direction and moves toward the
/// edge. A `match` needs a wildcard arm: new directions can be added.
///
/// ```no_run
/// # async fn run(client: ratv::companion::Client) -> Result<(), ratv::Error> {
/// use std::time::Duration;
///
/// use ratv::SwipeDirection;
///
/// // Two strokes down: 0.8 and 0.2 of the touch area.
/// client
///     .swipe_direction(SwipeDirection::Down, 1.0, Duration::from_millis(160))
///     .await?;
/// # Ok(())
/// # }
/// ```
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SwipeDirection {
    /// Toward the top edge. Starts at (0.5, 0.8).
    Up,
    /// Toward the bottom edge. Starts at (0.5, 0.2).
    Down,
    /// Toward the left edge. Starts at (0.8, 0.5).
    Left,
    /// Toward the right edge. Starts at (0.2, 0.5).
    Right,
}

impl SwipeDirection {
    /// Point `offset` units from the start point of a stroke, toward the edge.
    const fn point(self, offset: u16) -> (u16, u16) {
        match self {
            Self::Up => (500, 800 - offset),
            Self::Down => (500, 200 + offset),
            Self::Left => (800 - offset, 500),
            Self::Right => (200 + offset, 500),
        }
    }
}

/// Checks that code outside the crate cannot match [`SwipeDirection`]
/// without a wildcard arm.
///
/// ```compile_fail
/// fn name(d: ratv::SwipeDirection) -> &'static str {
///     match d {
///         ratv::SwipeDirection::Up => "up",
///         ratv::SwipeDirection::Down => "down",
///         ratv::SwipeDirection::Left => "left",
///         ratv::SwipeDirection::Right => "right",
///     }
/// }
/// ```
///
/// The same match with a wildcard arm compiles.
///
/// ```
/// fn name(d: ratv::SwipeDirection) -> &'static str {
///     match d {
///         ratv::SwipeDirection::Up => "up",
///         ratv::SwipeDirection::Down => "down",
///         ratv::SwipeDirection::Left => "left",
///         ratv::SwipeDirection::Right => "right",
///         _ => "other",
///     }
/// }
/// ```
#[cfg(doctest)]
struct SwipeDirectionMatch;

/// Finger of one swipe call. Lifts the finger when dropped while a stroke
/// is open.
struct Finger<L: FnMut(u16, u16)> {
    /// Last point of the open stroke.
    at: Option<(u16, u16)>,
    lift: L,
}

impl<L: FnMut(u16, u16)> Finger<L> {
    /// Sends one event at `at`. An event that fails changes no state.
    async fn send<F, Fut>(
        &mut self,
        send: &mut F,
        at: (u16, u16),
        phase: TouchPhase,
    ) -> Result<(), Error>
    where
        F: FnMut(u16, u16, TouchPhase) -> Fut,
        Fut: Future<Output = Result<(), Error>>,
    {
        send(at.0, at.1, phase).await?;
        self.at = match phase {
            TouchPhase::Ended | TouchPhase::Canceled => None,
            TouchPhase::Began | TouchPhase::Moved | TouchPhase::Stationary => Some(at),
        };
        Ok(())
    }
}

impl<L: FnMut(u16, u16)> Drop for Finger<L> {
    fn drop(&mut self) {
        // No lift without a press.
        if let Some((x, y)) = self.at {
            (self.lift)(x, y);
        }
    }
}

/// Positions after `from` up to and with `to`, one per [`STEP`].
fn path(from: (f64, f64), to: (f64, f64), duration: Duration) -> impl Iterator<Item = (f64, f64)> {
    let steps = u32::try_from(duration.as_millis() / STEP.as_millis())
        .unwrap_or(u32::MAX)
        .max(1);
    (1..=steps).map(move |i| {
        if i == steps {
            return to;
        }
        let t = f64::from(i) / f64::from(steps);
        (from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t)
    })
}

/// Sends a swipe from `from` to `to` that takes about `duration`.
///
/// Waits one step before the first move, so the device sees the press first.
/// The last move is at `to`, so the finger is still when it is lifted.
///
/// `send` queues one event at a point in units. When the swipe fails or its
/// future is dropped after the press, `lift` is called one time, at the last
/// point that was sent.
pub(crate) async fn swipe<F, Fut, L>(
    from: (f64, f64),
    to: (f64, f64),
    duration: Duration,
    mut send: F,
    lift: L,
) -> Result<(), Error>
where
    F: FnMut(u16, u16, TouchPhase) -> Fut,
    Fut: Future<Output = Result<(), Error>>,
    L: FnMut(u16, u16),
{
    let mut finger = Finger { at: None, lift };
    let end = (units(to.0), units(to.1));
    finger
        .send(&mut send, (units(from.0), units(from.1)), TouchPhase::Began)
        .await?;
    for (x, y) in path(from, to, duration) {
        tokio::time::sleep(STEP).await;
        finger
            .send(&mut send, (units(x), units(y)), TouchPhase::Moved)
            .await?;
    }
    tokio::time::sleep(STEP).await;
    finger.send(&mut send, end, TouchPhase::Ended).await
}

/// Sends a swipe of `distance` touch areas toward `direction`, in strokes
/// that each start at the start point of the direction.
///
/// `distance` is limited to 0.0 to [`MAX_DISTANCE`], and NaN counts as 0.0.
/// A distance below one unit sends nothing. The swipe has one move per
/// [`STEP`] of `duration`, and at least one move per stroke. The release of
/// a stroke and the press of the next stroke follow the last move with no
/// wait.
///
/// `send` queues one event at a point in units. When the swipe fails or its
/// future is dropped while a stroke is open, `lift` is called one time, at
/// the last point that was sent.
pub(crate) async fn swipe_direction<F, Fut, L>(
    direction: SwipeDirection,
    distance: f64,
    duration: Duration,
    mut send: F,
    lift: L,
) -> Result<(), Error>
where
    F: FnMut(u16, u16, TouchPhase) -> Fut,
    Fut: Future<Output = Result<(), Error>>,
    L: FnMut(u16, u16),
{
    // Limited, so the cast only cuts the fraction. NaN gives 0.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let total = (distance.clamp(0.0, MAX_DISTANCE) * f64::from(AREA)) as u32;
    let moves = u32::try_from(duration.as_millis() / STEP.as_millis())
        .unwrap_or(u32::MAX)
        .max(total.div_ceil(STROKE));
    let mut finger = Finger { at: None, lift };
    // Units covered and moves done up to the end of the stroke.
    let (mut covered, mut done) = (0, 0);
    while covered < total {
        let len = (total - covered).min(STROKE);
        covered += len;
        // At most `moves`, so it fits.
        #[allow(clippy::cast_possible_truncation)]
        let end = (u64::from(moves) * u64::from(covered) / u64::from(total)) as u32;
        let count = end - done;
        done = end;
        let mut at = direction.point(0);
        finger.send(&mut send, at, TouchPhase::Began).await?;
        for i in 1..=count {
            tokio::time::sleep(STEP).await;
            // At most `len`, so it fits.
            #[allow(clippy::cast_possible_truncation)]
            let offset = (u64::from(len) * u64::from(i) / u64::from(count)) as u16;
            at = direction.point(offset);
            finger.send(&mut send, at, TouchPhase::Moved).await?;
        }
        finger.send(&mut send, at, TouchPhase::Ended).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use ratv_companion::message::TouchStart;

    use super::*;
    use SwipeDirection::{Down, Left, Right, Up};

    const BEGAN: TouchPhase = TouchPhase::Began;
    const MOVED: TouchPhase = TouchPhase::Moved;
    const ENDED: TouchPhase = TouchPhase::Ended;

    /// x, y, phase and the time since the call in ms.
    type Sent = (u16, u16, TouchPhase, u128);

    /// Result of one `swipe_direction` call.
    struct Run {
        /// Events that `send` queued.
        events: Vec<Sent>,
        /// Points of the `lift` calls.
        lifts: Vec<(u16, u16)>,
        /// `None` when the future was dropped.
        result: Option<Result<(), Error>>,
        /// Time until the call ended, in ms.
        took: u128,
    }

    const fn ms(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    /// Runs `swipe_direction`. Send call number `fail_at` (from 1) fails with
    /// `Error::QueueFull`. With `cut`, the future is dropped after that time.
    async fn run(
        direction: SwipeDirection,
        distance: f64,
        duration: Duration,
        fail_at: Option<usize>,
        cut: Option<Duration>,
    ) -> Run {
        let start = tokio::time::Instant::now();
        let events = Mutex::new(Vec::<Sent>::new());
        let lifts = Mutex::new(Vec::new());
        let mut calls = 0;
        let send = |x: u16, y: u16, phase: TouchPhase| {
            calls += 1;
            let result = if fail_at == Some(calls) {
                Err(Error::QueueFull)
            } else {
                let at = start.elapsed().as_millis();
                events.lock().unwrap().push((x, y, phase, at));
                Ok(())
            };
            async move { result }
        };
        let lift = |x: u16, y: u16| lifts.lock().unwrap().push((x, y));
        let swipe = swipe_direction(direction, distance, duration, send, lift);
        let result = match cut {
            // Own limit: the test drops the swipe at this time.
            Some(cut) => tokio::time::timeout(cut, swipe).await.ok(),
            None => Some(swipe.await),
        };
        let took = start.elapsed().as_millis();
        let events = events.into_inner().unwrap();
        assert!(
            events.iter().all(|e| matches!(e.2, BEGAN | MOVED | ENDED)),
            "{events:?}"
        );
        Run {
            events,
            lifts: lifts.into_inner().unwrap(),
            result,
            took,
        }
    }

    /// Runs a `swipe_direction` call that must work. Gives its events and
    /// the time it took in ms.
    async fn sent(
        direction: SwipeDirection,
        distance: f64,
        duration: Duration,
    ) -> (Vec<Sent>, u128) {
        let run = run(direction, distance, duration, None, None).await;
        assert!(matches!(run.result, Some(Ok(()))));
        assert_eq!(run.lifts, []);
        (run.events, run.took)
    }

    /// The events of `count` strokes to the right with one move at the edge
    /// each, one stroke every 16 ms.
    fn full_strokes(count: u128) -> Vec<Sent> {
        (0..count)
            .flat_map(|i| {
                [
                    (200, 500, BEGAN, i * 16),
                    (1000, 500, MOVED, (i + 1) * 16),
                    (1000, 500, ENDED, (i + 1) * 16),
                ]
            })
            .collect()
    }

    #[test]
    fn units_are_cut() {
        assert_eq!(units(0.9999), 999);
        assert_eq!(units(0.0006), 0);
        assert_eq!(units(f64::NAN), 0);
        assert_eq!(units(1.5), 1000);
        assert_eq!(units(-0.5), 0);
        for k in 0..=1000_u16 {
            assert_eq!(units(f64::from(k) / 1000.0), k);
        }
    }

    #[test]
    fn area_is_the_touch_start_area() {
        let area = TouchStart::default();
        assert!((area.width - f64::from(AREA)).abs() < f64::EPSILON);
        assert!((area.height - f64::from(AREA)).abs() < f64::EPSILON);
    }

    #[test]
    fn clock_does_not_go_back() {
        start_clock();
        let first = clock_ns();
        let second = clock_ns();
        assert!(second >= first);
    }

    #[test]
    fn path_stays_between_ends() {
        let points: Vec<_> = path((0.8, 0.5), (0.2, 0.5), Duration::from_millis(160)).collect();
        assert_eq!(points.len(), 10);
        assert!((points[9].0 - 0.2).abs() < 1e-9);
        assert!(
            points
                .iter()
                .all(|p| (0.2..=0.8).contains(&p.0) && (p.1 - 0.5).abs() < 1e-9)
        );
        assert!(points.windows(2).all(|w| w[1].0 < w[0].0));
        assert_eq!(path((0.0, 0.0), (1.0, 1.0), Duration::ZERO).count(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn swipe_events() {
        let events = Mutex::new(Vec::new());
        let lifts = Mutex::new(Vec::new());
        swipe(
            (0.0, 0.0),
            (1.0, 0.0),
            Duration::from_millis(48),
            |x, _, p| {
                events
                    .lock()
                    .unwrap()
                    .push((x, p, tokio::time::Instant::now()));
                async { Ok(()) }
            },
            |x, y| lifts.lock().unwrap().push((x, y)),
        )
        .await
        .unwrap();
        let events = events.into_inner().unwrap();
        let phases: Vec<_> = events.iter().map(|e| e.1).collect();
        assert_eq!(phases, [BEGAN, MOVED, MOVED, MOVED, ENDED]);
        // The finger stops at the end before it is lifted.
        assert_eq!(events[3].0, 1000);
        assert_eq!(events[4].0, 1000);
        // One step between all events, also before the first move.
        assert!(events.windows(2).all(|w| w[1].2 - w[0].2 == STEP));
        assert_eq!(lifts.into_inner().unwrap(), []);
    }

    #[tokio::test(start_paused = true)]
    async fn swipe_lifts_at_last_point_when_a_move_fails() {
        let lifts = Mutex::new(Vec::new());
        let mut calls = 0;
        let result = swipe(
            (0.0, 0.5),
            (1.0, 0.5),
            Duration::from_millis(64),
            |_, _, _| {
                calls += 1;
                // The press and the first move are queued.
                let result = if calls == 3 {
                    Err(Error::QueueFull)
                } else {
                    Ok(())
                };
                async move { result }
            },
            |x, y| lifts.lock().unwrap().push((x, y)),
        )
        .await;
        assert!(matches!(result, Err(Error::QueueFull)));
        assert_eq!(lifts.into_inner().unwrap(), [(250, 500)]);
    }

    #[tokio::test(start_paused = true)]
    async fn swipe_does_not_lift_when_the_press_fails() {
        let lifts = Mutex::new(Vec::new());
        let result = swipe(
            (0.0, 0.5),
            (1.0, 0.5),
            Duration::from_millis(64),
            |_, _, _| async { Err(Error::QueueFull) },
            |x, y| lifts.lock().unwrap().push((x, y)),
        )
        .await;
        assert!(matches!(result, Err(Error::QueueFull)));
        assert_eq!(lifts.into_inner().unwrap(), []);
    }

    #[tokio::test(start_paused = true)]
    async fn direction_start_points() {
        let (left, took) = sent(Left, 0.6, ms(48)).await;
        assert_eq!(
            left,
            [
                (800, 500, BEGAN, 0),
                (600, 500, MOVED, 16),
                (400, 500, MOVED, 32),
                (200, 500, MOVED, 48),
                (200, 500, ENDED, 48),
            ]
        );
        assert_eq!(took, 48);
        let (right, _) = sent(Right, 0.6, ms(48)).await;
        assert_eq!(
            right,
            [
                (200, 500, BEGAN, 0),
                (400, 500, MOVED, 16),
                (600, 500, MOVED, 32),
                (800, 500, MOVED, 48),
                (800, 500, ENDED, 48),
            ]
        );
        let (up, _) = sent(Up, 0.6, ms(48)).await;
        assert_eq!(
            up,
            [
                (500, 800, BEGAN, 0),
                (500, 600, MOVED, 16),
                (500, 400, MOVED, 32),
                (500, 200, MOVED, 48),
                (500, 200, ENDED, 48),
            ]
        );
        let (down, _) = sent(Down, 0.6, ms(48)).await;
        assert_eq!(
            down,
            [
                (500, 200, BEGAN, 0),
                (500, 400, MOVED, 16),
                (500, 600, MOVED, 32),
                (500, 800, MOVED, 48),
                (500, 800, ENDED, 48),
            ]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn no_distance_sends_nothing() {
        for distance in [0.0, f64::NAN, -1.0, 0.0009] {
            let (events, took) = sent(Left, distance, ms(48)).await;
            assert_eq!(events, [], "{distance}");
            assert_eq!(took, 0, "{distance}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn distance_to_the_edge_is_one_stroke() {
        let (events, took) = sent(Right, 0.8, ms(32)).await;
        assert_eq!(
            events,
            [
                (200, 500, BEGAN, 0),
                (600, 500, MOVED, 16),
                (1000, 500, MOVED, 32),
                (1000, 500, ENDED, 32),
            ]
        );
        assert_eq!(took, 32);
    }

    /// Also the times inside a stroke: the first move one step after the
    /// press, the release with no wait after the last move, and the next
    /// press with no wait after the release.
    #[tokio::test(start_paused = true)]
    async fn two_strokes() {
        let (events, took) = sent(Right, 1.2, ms(96)).await;
        assert_eq!(
            events,
            [
                (200, 500, BEGAN, 0),
                (400, 500, MOVED, 16),
                (600, 500, MOVED, 32),
                (800, 500, MOVED, 48),
                (1000, 500, MOVED, 64),
                (1000, 500, ENDED, 64),
                (200, 500, BEGAN, 64),
                (400, 500, MOVED, 80),
                (600, 500, MOVED, 96),
                (600, 500, ENDED, 96),
            ]
        );
        assert_eq!(took, 96);
    }

    #[tokio::test(start_paused = true)]
    async fn two_full_strokes_have_no_third_press() {
        let (events, took) = sent(Right, 1.6, ms(64)).await;
        assert_eq!(
            events,
            [
                (200, 500, BEGAN, 0),
                (600, 500, MOVED, 16),
                (1000, 500, MOVED, 32),
                (1000, 500, ENDED, 32),
                (200, 500, BEGAN, 32),
                (600, 500, MOVED, 48),
                (1000, 500, MOVED, 64),
                (1000, 500, ENDED, 64),
            ]
        );
        assert_eq!(took, 64);
    }

    #[tokio::test(start_paused = true)]
    async fn distance_is_limited() {
        let (events, took) = sent(Right, 20.0, ms(160)).await;
        assert_eq!(events, full_strokes(10));
        assert_eq!(took, 160);
    }

    #[tokio::test(start_paused = true)]
    async fn each_stroke_has_a_move() {
        let (events, took) = sent(Right, 8.0, ms(16)).await;
        assert_eq!(events, full_strokes(10));
        assert_eq!(took, 160);
    }

    #[tokio::test(start_paused = true)]
    async fn no_duration_is_one_move() {
        let (events, took) = sent(Left, 0.6, Duration::ZERO).await;
        assert_eq!(
            events,
            [
                (800, 500, BEGAN, 0),
                (200, 500, MOVED, 16),
                (200, 500, ENDED, 16),
            ]
        );
        assert_eq!(took, 16);
    }

    #[tokio::test(start_paused = true)]
    async fn failed_first_press_is_not_lifted() {
        let run = run(Right, 1.2, ms(96), Some(1), None).await;
        assert!(matches!(run.result, Some(Err(Error::QueueFull))));
        assert_eq!(run.events, []);
        assert_eq!(run.lifts, []);
    }

    #[tokio::test(start_paused = true)]
    async fn failed_move_is_lifted_at_last_point() {
        // Send 3 is the second move of the first stroke.
        let run = run(Right, 1.2, ms(96), Some(3), None).await;
        assert!(matches!(run.result, Some(Err(Error::QueueFull))));
        assert_eq!(run.events, [(200, 500, BEGAN, 0), (400, 500, MOVED, 16)]);
        assert_eq!(run.lifts, [(400, 500)]);
        assert_eq!(run.took, 32);
    }

    #[tokio::test(start_paused = true)]
    async fn failed_release_is_lifted_at_last_point() {
        // Send 5 is the release of the stroke.
        let run = run(Left, 0.6, ms(48), Some(5), None).await;
        assert!(matches!(run.result, Some(Err(Error::QueueFull))));
        assert_eq!(run.events.len(), 4);
        assert_eq!(run.events[3], (200, 500, MOVED, 48));
        assert_eq!(run.lifts, [(200, 500)]);
        assert_eq!(run.took, 48);
    }

    #[tokio::test(start_paused = true)]
    async fn failed_press_of_second_stroke_is_not_lifted() {
        // Send 7 is the press of the second stroke.
        let run = run(Right, 1.2, ms(96), Some(7), None).await;
        assert!(matches!(run.result, Some(Err(Error::QueueFull))));
        assert_eq!(run.events.len(), 6);
        assert_eq!(run.events[5], (1000, 500, ENDED, 64));
        assert_eq!(run.lifts, []);
        assert_eq!(run.took, 64);
    }

    #[tokio::test(start_paused = true)]
    async fn drop_in_second_stroke_lifts_at_last_point() {
        // The first move of the second stroke is sent after 80 ms.
        let run = run(Right, 1.2, ms(96), None, Some(ms(88))).await;
        assert!(run.result.is_none());
        assert_eq!(run.events.len(), 8);
        assert_eq!(run.events[5], (1000, 500, ENDED, 64));
        assert_eq!(run.events[6], (200, 500, BEGAN, 64));
        assert_eq!(run.events[7], (400, 500, MOVED, 80));
        assert_eq!(run.lifts, [(400, 500)]);
    }

    #[tokio::test(start_paused = true)]
    async fn longest_duration_does_not_panic() {
        // The first move is sent after 16 ms.
        let run = run(Right, 0.6, Duration::MAX, None, Some(ms(24))).await;
        assert!(run.result.is_none());
        // The moves are less than one unit apart.
        assert_eq!(run.events, [(200, 500, BEGAN, 0), (200, 500, MOVED, 16)]);
        assert_eq!(run.lifts, [(200, 500)]);
    }
}
