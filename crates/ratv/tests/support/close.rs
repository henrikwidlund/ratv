// Clean close of a fake device's connection, and checks of how the client
// closes. Included with `include!` by the fake devices, which import
// `Duration`, `Arc`, `AsyncReadExt` and `AsyncWriteExt`, include `watched.rs`
// and define `Log` with a `closes` field.

/// How long [`close_gracefully`] waits for the client to close.
const DRAIN_WAIT: Duration = Duration::from_secs(1);

/// Closes like a real device: the client reads all sent data, then the end of
/// the stream. A socket that is dropped with unread data sends a reset
/// instead, and the client can lose data that it has not read yet. So this
/// shuts down the write side, then reads and drops what the client still
/// sends, until the client closes or [`DRAIN_WAIT`] passes.
///
/// Use it each time the fake device closes first. After the client has
/// closed, use [`count_close`].
async fn close_gracefully<S>(mut s: S)
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    let mut buf = [0_u8; 1024];
    // Own limit: a limit of the fake.
    let _ = tokio::time::timeout(DRAIN_WAIT, async {
        // An error is ignored: the reads below also stop on an error.
        let _ = s.shutdown().await;
        while s.read(&mut buf).await.is_ok_and(|n| n > 0) {}
    })
    .await;
}

/// True if the client keeps reading after the end of its stream, as a
/// graceful close does. Call it when a read gives the end of the stream.
/// The fake writes three times, 50 ms apart. A TCP socket that the client
/// has closed answers the next write with a reset, so a later write fails. A
/// write to a dropped in-memory stream fails at once. A close in the last
/// 50 ms is not seen. The bytes are not valid data; a client in its close
/// drops them.
async fn client_waits_for_close<S: tokio::io::AsyncWrite + Unpin>(s: &mut S) -> bool {
    for _ in 0..2 {
        if s.write_all(b"\r\n").await.is_err() {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    s.write_all(b"\r\n").await.is_ok()
}

/// Counts the close of the client in the `closes` field of `log`. Call it
/// when a read of `s` ends: `eof` is true at the end of the stream, and
/// false after a read error such as a reset. Only a close at the end of the
/// stream can be graceful, see [`client_waits_for_close`].
async fn count_close<S: tokio::io::AsyncWrite + Unpin>(s: &mut S, eof: bool, log: &Watched<Log>) {
    let graceful = eof && client_waits_for_close(s).await;
    log.lock().unwrap().closes.add(graceful);
}

/// How the client closed its connections, and if the test checked it. A
/// [`Fake`] panics when it is dropped after a close that was not graceful,
/// unless the test allows it. It also panics when a client session started
/// on the fake device and the test did not check the closes.
/// Only counts that a test waits for are reliable: the fake counts a close
/// after a short probe, see [`client_waits_for_close`]. Closes that end after
/// the drop are not checked. [`Fake::assert_closes`] waits for them.
#[derive(Default, Debug, Clone, Copy)]
struct ClientCloses {
    graceful: usize,
    plain: usize,
    plain_allowed: bool,
    /// Set by the fake device when a client session starts: after
    /// pair-verify on the MRP control connection or the Companion
    /// connection.
    started: bool,
    /// Set by [`Fake::assert_closes`], [`Fake::allow_plain_close`] and
    /// [`Fake::no_close_check`].
    checked: bool,
}

impl ClientCloses {
    /// Counts a close by the client, see [`client_waits_for_close`].
    const fn add(&mut self, graceful: bool) {
        if graceful {
            self.graceful += 1;
        } else {
            self.plain += 1;
        }
    }

    /// Panics if a close was not graceful and the test does not allow it.
    fn check(&self) {
        let allowed = self.plain_allowed || std::thread::panicking();
        assert!(
            self.plain == 0 || allowed,
            "the client closed {} connection(s) without a graceful close",
            self.plain
        );
    }
}

/// The log of a fake device, as a test holds it. Checks the closes of the
/// client when dropped, see [`ClientCloses`]. `clone` gives the shared log
/// for the fake device, which does not check.
///
/// Each test in which a client session starts on the fake device must check
/// the closes with [`assert_closes`](Self::assert_closes) or
/// [`allow_plain_close`](Self::allow_plain_close), or turn the check off
/// with [`no_close_check`](Self::no_close_check).
#[derive(Default)]
struct Fake(Arc<Watched<Log>>);

#[allow(dead_code, reason = "each test file uses only some of these")]
impl Fake {
    fn new(log: Log) -> Self {
        Self(Arc::new(Watched::from(log)))
    }

    /// How many connections the client closed gracefully.
    fn graceful(&self) -> usize {
        self.0.lock().unwrap().closes.graceful
    }

    /// Lets the client close connections without a graceful close. The test
    /// gives the reason in a comment. This counts as a check of the closes.
    fn allow_plain_close(&self) {
        let mut log = self.0.lock().unwrap();
        log.closes.plain_allowed = true;
        log.closes.checked = true;
    }

    /// Turns off the check that the test checks the closes. `reason` says
    /// why a check does not make sense in the test.
    fn no_close_check(&self, reason: &str) {
        assert!(!reason.is_empty(), "give a reason");
        self.0.lock().unwrap().closes.checked = true;
    }

    /// Waits until the client closed at least `graceful` connections, then
    /// panics if it closed one without a graceful close, unless the test
    /// allows it, or if the number of graceful closes is not `graceful`.
    /// Fails after [`WAIT_LIMIT`]. Use it in each test that closes or drops
    /// a client. With a paused clock, use it only with in-memory streams,
    /// see [`Watched::wait`].
    async fn assert_closes(&self, graceful: usize) {
        self.0.lock().unwrap().closes.checked = true;
        self.0
            .wait(|l| l.closes.graceful + l.closes.plain >= graceful)
            .await;
        let closes = self.0.lock().unwrap().closes;
        closes.check();
        assert_eq!(closes.graceful, graceful, "graceful closes");
    }
}

impl std::ops::Deref for Fake {
    type Target = Arc<Watched<Log>>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        // Copied, so that the checks do not panic while they hold the lock.
        // That would poison the lock for the fake device.
        let closes = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .closes;
        if std::thread::panicking() {
            return;
        }
        assert!(
            !closes.started || closes.checked,
            "a client session started on the fake device, but the test did \
             not check the closes: use `assert_closes`, `allow_plain_close` \
             or `no_close_check`"
        );
        closes.check();
    }
}
