//! Logging helpers.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicU32, Ordering};

use tracing::Span;

static NEXT_SESSION: AtomicU32 = AtomicU32::new(1);

/// Span for one connection, pairing or `AppleTv` connect. `id` is unique in this process.
/// The level is `error`, so the span is on at every log level except `off`. With a
/// filter at `info` or `warn`, lines keep its fields. The target is `ratv::log`, so a filter for
/// only another module of `ratv` turns the span off.
pub(crate) fn session(protocol: &'static str, addr: Option<SocketAddr>) -> Span {
    let id = NEXT_SESSION.fetch_add(1, Ordering::Relaxed);
    tracing::error_span!(
        "session",
        protocol,
        id,
        addr = addr.map(tracing::field::display)
    )
}
