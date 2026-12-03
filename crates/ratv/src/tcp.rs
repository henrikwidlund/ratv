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

/// Time a write can wait for the device to read.
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);

/// Writes and flushes all of `buf`. Fails with [`Error::Timeout`] if the
/// device does not read it in time.
pub(crate) async fn write_all<W: AsyncWrite + Unpin>(w: &mut W, buf: &[u8]) -> Result<(), Error> {
    tokio::time::timeout(WRITE_TIMEOUT, async {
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
/// closes or a read fails. A socket that is closed with unread data sends a
/// reset, and the device can lose data that it has not read yet. The caller
/// limits the time.
pub(crate) async fn close_gracefully<S: AsyncRead + AsyncWrite + Unpin>(stream: &mut S) {
    let mut buf = [0_u8; 1024];
    // An error is ignored: the reads below also stop on an error.
    let _ = stream.shutdown().await;
    while stream.read(&mut buf).await.is_ok_and(|n| n > 0) {}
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

    #[tokio::test(start_paused = true)]
    async fn write_all_times_out_when_the_device_does_not_read() {
        let (mut client, _device) = tokio::io::duplex(4);
        let start = tokio::time::Instant::now();
        // Own limit: stops the test if `write_all` has no time limit.
        let error = tokio::time::timeout(WRITE_TIMEOUT * 2, write_all(&mut client, b"hello world"))
            .await
            .unwrap()
            .unwrap_err();
        assert!(matches!(error, Error::Timeout), "{error:?}");
        assert_eq!(start.elapsed(), WRITE_TIMEOUT);
    }

    #[tokio::test]
    async fn write_all_writes_all_bytes() {
        let (mut client, mut device) = tokio::io::duplex(4);
        let read = tokio::spawn(async move {
            let mut bytes = Vec::new();
            device.read_to_end(&mut bytes).await.unwrap();
            bytes
        });
        write_all(&mut client, b"hello world").await.unwrap();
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
        tokio::time::timeout(crate::WAIT_LIMIT, close_gracefully(&mut client))
            .await
            .unwrap();
        tokio::time::timeout(crate::WAIT_LIMIT, device)
            .await
            .unwrap()
            .unwrap();
    }

    /// `close_gracefully` has no time limit of its own.
    #[tokio::test(start_paused = true)]
    async fn close_waits_until_the_caller_stops_it() {
        let (mut client, mut device) = tokio::io::duplex(64);
        let start = tokio::time::Instant::now();
        let limit = Duration::from_secs(1);
        // Own limit: a close that must not end, and the time that the test checks.
        let result = tokio::time::timeout(limit, close_gracefully(&mut client)).await;
        assert!(result.is_err(), "close ended before the device closed");
        assert_eq!(start.elapsed(), limit);
        // The write side is shut down.
        let read = tokio::time::timeout(crate::WAIT_LIMIT, device.read(&mut [0; 8])).await;
        assert_eq!(read.unwrap().unwrap(), 0);
    }
}
