//! TCP connections.

use std::net::SocketAddr;
use std::time::Duration;

use socket2::{SockRef, TcpKeepalive};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::Error;

/// Idle time before the first keepalive probe.
const KEEPALIVE_TIME: Duration = Duration::from_secs(10);
/// Time that sent data can stay without acknowledgement before the connection
/// fails. Keepalive does not run while sent data waits for acknowledgement.
#[cfg(any(target_os = "linux", target_os = "android"))]
const USER_TIMEOUT: Duration = Duration::from_secs(25);

/// Space to keep free in a receive buffer before each read.
pub(crate) const READ_CHUNK: usize = 4096;

/// Writes and flushes all of `buf`. Fails with [`Error::Timeout`] if the
/// device does not read it within `limit`.
pub(crate) async fn write_all<W: AsyncWrite + Unpin>(
    w: &mut W,
    buf: &[u8],
    limit: Duration,
) -> Result<(), Error> {
    tokio::time::timeout(limit, async {
        #[expect(
            clippy::disallowed_methods,
            reason = "this is the wrapper with a time limit"
        )]
        w.write_all(buf).await?;
        w.flush().await
    })
    .await??;
    Ok(())
}

/// Shuts down the write side, then reads and drops data until the device
/// closes, a read fails or `limit` passes. A socket that is closed with
/// unread data sends a reset, and the device can lose data that it has not
/// read yet.
pub(crate) async fn close_gracefully<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut S,
    limit: Duration,
) {
    let mut buf = [0_u8; 1024];
    let _ = tokio::time::timeout(limit, async {
        // An error is ignored: the reads below also stop on an error.
        #[expect(
            clippy::disallowed_methods,
            reason = "this is the wrapper with a time limit"
        )]
        let _ = stream.shutdown().await;
        while stream.read(&mut buf).await.is_ok_and(|n| n > 0) {}
    })
    .await;
}

/// Connects with a timeout, turns off Nagle's algorithm and turns on keepalive.
///
/// On most systems, keepalive finds a device that is gone without closing the
/// connection, for example after a power loss, in about 25 s. While sent data
/// waits for an acknowledgement, keepalive may not run. On Linux and Android,
/// a send time limit then finds the device in about 25 s. Options that the
/// system refuses are skipped.
pub(crate) async fn connect(addr: SocketAddr, timeout: Duration) -> Result<TcpStream, Error> {
    #[expect(
        clippy::disallowed_methods,
        reason = "this is the wrapper with a time limit"
    )]
    let stream = tokio::time::timeout(timeout, TcpStream::connect(addr)).await??;
    let _ = stream.set_nodelay(true);
    let socket = SockRef::from(&stream);
    let _ = socket.set_tcp_keepalive(&with_probes(TcpKeepalive::new().with_time(KEEPALIVE_TIME)));
    #[cfg(any(target_os = "linux", target_os = "android"))]
    let _ = socket.set_tcp_user_timeout(Some(USER_TIMEOUT));
    Ok(stream)
}

/// Sends a probe every 5 s after the idle time, and fails after 3 probes
/// without an answer.
#[cfg(any(
    target_os = "android",
    target_os = "dragonfly",
    target_os = "freebsd",
    target_os = "fuchsia",
    target_os = "illumos",
    target_os = "ios",
    target_os = "linux",
    target_os = "macos",
    target_os = "netbsd",
    target_os = "tvos",
    target_os = "visionos",
    target_os = "watchos",
    target_os = "windows",
))]
const fn with_probes(keepalive: TcpKeepalive) -> TcpKeepalive {
    keepalive
        .with_interval(Duration::from_secs(5))
        .with_retries(3)
}

/// Keeps the probe values of the system.
#[cfg(not(any(
    target_os = "android",
    target_os = "dragonfly",
    target_os = "freebsd",
    target_os = "fuchsia",
    target_os = "illumos",
    target_os = "ios",
    target_os = "linux",
    target_os = "macos",
    target_os = "netbsd",
    target_os = "tvos",
    target_os = "visionos",
    target_os = "watchos",
    target_os = "windows",
)))]
const fn with_probes(keepalive: TcpKeepalive) -> TcpKeepalive {
    keepalive
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn sets_keepalive() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let stream = connect(addr, crate::WAIT_LIMIT).await.unwrap();
        let socket = SockRef::from(&stream);
        assert!(socket.keepalive().unwrap());
        assert!(stream.nodelay().unwrap());
        #[cfg(any(target_os = "linux", target_os = "android", target_os = "macos"))]
        {
            assert_eq!(socket.tcp_keepalive_time().unwrap(), KEEPALIVE_TIME);
            assert_eq!(
                socket.tcp_keepalive_interval().unwrap(),
                Duration::from_secs(5)
            );
            assert_eq!(socket.tcp_keepalive_retries().unwrap(), 3);
        }
        #[cfg(any(target_os = "linux", target_os = "android"))]
        assert_eq!(socket.tcp_user_timeout().unwrap(), Some(USER_TIMEOUT));
    }

    #[tokio::test]
    async fn connect_to_a_closed_port_gives_an_io_error() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        drop(listener);
        // Windows tries a refused connect again for about 2 s. This limit is
        // longer.
        let error = connect(addr, crate::WAIT_LIMIT).await.unwrap_err();
        assert!(matches!(error, Error::Io(_)), "{error:?}");
        assert!(error.is_refused(), "{error:?}");
        assert!(!error.is_stall(), "{error:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn write_all_times_out_when_the_device_does_not_read() {
        let (mut client, _device) = tokio::io::duplex(4);
        let start = tokio::time::Instant::now();
        // Not the default of `ClientOptions`, so the test shows that `limit` is used.
        let limit = Duration::from_secs(3);
        // Own limit: stops the test if `write_all` has no time limit.
        let error = tokio::time::timeout(limit * 2, write_all(&mut client, b"hello world", limit))
            .await
            .unwrap()
            .unwrap_err();
        assert!(matches!(error, Error::Timeout), "{error:?}");
        assert_eq!(start.elapsed(), limit);
    }

    #[tokio::test]
    async fn write_all_writes_all_bytes() {
        let (mut client, mut device) = tokio::io::duplex(4);
        let read = tokio::spawn(async move {
            let mut bytes = Vec::new();
            device.read_to_end(&mut bytes).await.unwrap();
            bytes
        });
        write_all(&mut client, b"hello world", crate::WAIT_LIMIT)
            .await
            .unwrap();
        drop(client);
        assert_eq!(read.await.unwrap(), b"hello world");
    }

    #[tokio::test]
    async fn close_reads_until_the_device_closes() {
        let (mut client, mut device) = tokio::io::duplex(64);
        let device = tokio::spawn(async move {
            // More data than the buffer holds: the write ends only if the
            // client reads.
            #[expect(clippy::disallowed_methods, reason = "fake device")]
            device.write_all(&[b'x'; 200]).await.unwrap();
            let mut bytes = Vec::new();
            // Ends when the client shuts down its write side.
            device.read_to_end(&mut bytes).await.unwrap();
        });
        let start = tokio::time::Instant::now();
        close_gracefully(&mut client, crate::WAIT_LIMIT).await;
        assert!(
            start.elapsed() < crate::WAIT_LIMIT,
            "close stopped at the limit"
        );
        tokio::time::timeout(crate::WAIT_LIMIT, device)
            .await
            .unwrap()
            .unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn close_stops_at_the_limit() {
        let (mut client, mut device) = tokio::io::duplex(64);
        let start = tokio::time::Instant::now();
        // Not CLOSE_LIMIT, so the test shows that `limit` is used.
        let limit = Duration::from_secs(3);
        // Own limit: stops the test if `close_gracefully` has no limit.
        let result = tokio::time::timeout(limit * 2, close_gracefully(&mut client, limit)).await;
        assert!(result.is_ok(), "close did not stop at its limit");
        assert_eq!(start.elapsed(), limit);
        // The write side is shut down.
        let read = tokio::time::timeout(crate::WAIT_LIMIT, device.read(&mut [0; 8])).await;
        assert_eq!(read.unwrap().unwrap(), 0);
    }
}
