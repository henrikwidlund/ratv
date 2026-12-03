// A value that a fake device and a test share, with waits for changes.
// Included with `include!` by the fake devices, which import `Duration` and
// `Mutex`.

/// Time after which a wait for something that must come fails. Long, so
/// that slow machines pass too. A wait that works ends when the thing comes,
/// not at this time. Each wait for something that must come uses this limit.
/// Each other limit in a `timeout`, `timeout_at` or `wait_within` has a
/// `// Own limit: <reason>` comment on its line or in the comment lines right
/// above it.
/// A wait for something that must not come keeps a short limit. The test
/// `wait_limit.rs` checks this, and that `WAIT_LIMIT` in `src/lib.rs` is the
/// same.
const WAIT_LIMIT: Duration = Duration::from_secs(15);

/// A value that a fake device and a test share. A write through
/// [`lock`](Self::lock) wakes all tasks in [`until`](Self::until), so a test
/// waits for an event, not for a time.
#[derive(Default)]
struct Watched<T> {
    value: Mutex<T>,
    changed: tokio::sync::Notify,
}

impl<T> From<T> for Watched<T> {
    fn from(value: T) -> Self {
        Self {
            value: Mutex::new(value),
            changed: tokio::sync::Notify::new(),
        }
    }
}

/// Guard of [`Watched::lock`]. After a write through it, its drop wakes the
/// waiting tasks.
struct WatchedGuard<'a, T> {
    guard: std::sync::MutexGuard<'a, T>,
    changed: &'a tokio::sync::Notify,
    written: bool,
}

impl<T> std::ops::Deref for WatchedGuard<'_, T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.guard
    }
}

impl<T> std::ops::DerefMut for WatchedGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        self.written = true;
        &mut self.guard
    }
}

impl<T> Drop for WatchedGuard<'_, T> {
    fn drop(&mut self) {
        // The lock is still held here, so a waiter that checks after this
        // sees the change.
        if self.written {
            self.changed.notify_waiters();
        }
    }
}

impl<T> Watched<T> {
    /// Locks the value. A write through the guard wakes the waiting tasks.
    /// Do not hold the guard over an `.await`.
    fn lock(&self) -> std::sync::LockResult<WatchedGuard<'_, T>> {
        let wrap = |guard| WatchedGuard {
            guard,
            changed: &self.changed,
            written: false,
        };
        self.value
            .lock()
            .map(wrap)
            .map_err(|err| std::sync::PoisonError::new(wrap(err.into_inner())))
    }

    /// Waits until `done` is true for the value, without a time limit.
    async fn until(&self, done: impl Fn(&T) -> bool) {
        loop {
            let mut changed = std::pin::pin!(self.changed.notified());
            // Registered before the check, so a change after the check
            // still wakes this task.
            changed.as_mut().enable();
            if done(&self.value.lock().unwrap()) {
                return;
            }
            changed.await;
        }
    }
}

impl<T: std::fmt::Debug> Watched<T> {
    /// Waits until `done` is true for the value. Fails after [`WAIT_LIMIT`].
    /// With a paused clock, use it only when the change needs no real
    /// sockets.
    async fn wait(&self, done: impl Fn(&T) -> bool) {
        self.wait_within(WAIT_LIMIT, done).await;
    }

    /// Waits until `done` is true for the value. Fails after `limit`.
    async fn wait_within(&self, limit: Duration, done: impl Fn(&T) -> bool) {
        // Own limit: the limit of the caller.
        let result = tokio::time::timeout(limit, self.until(done)).await;
        assert!(
            result.is_ok(),
            "timed out: {:?}",
            self.value.lock().unwrap()
        );
    }
}
