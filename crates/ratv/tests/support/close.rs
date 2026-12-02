// Clean close of a fake device's TCP connection. Included with `include!` by
// the fake devices, which import `Duration`, `TcpStream`, `AsyncReadExt` and
// `AsyncWriteExt`.

/// How long [`close_gracefully`] waits for the client to close.
const DRAIN_WAIT: Duration = Duration::from_secs(1);

/// Closes like a real device: the client reads all sent data, then the end of
/// the stream. A socket that is dropped with unread data sends a reset
/// instead, and the client can lose data that it has not read yet. So this
/// shuts down the write side, then reads and drops what the client still
/// sends, until the client closes or [`DRAIN_WAIT`] passes.
///
/// Use it each time the fake device closes first. After the client has
/// closed, a plain drop is fine.
async fn close_gracefully(mut s: TcpStream) {
    let mut buf = [0_u8; 1024];
    let _ = tokio::time::timeout(DRAIN_WAIT, async {
        // An error is ignored: the reads below also stop on an error.
        let _ = s.shutdown().await;
        while s.read(&mut buf).await.is_ok_and(|n| n > 0) {}
    })
    .await;
}
