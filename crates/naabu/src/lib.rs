//! Pure-Rust native TCP port scanning — a native `naabu`. [`scan`] runs a
//! bounded, concurrent TCP *connect* sweep (no raw sockets, no privileges) and
//! reports the open ports; [`parse_ports`] and [`top_ports`] build the port set
//! and are pure/offline (see [`ports`]).
//!
//! Authorization is the caller's responsibility: [`scan`] opens real TCP
//! connections and must only be invoked for a host the engagement scope guard
//! (`engine::domain::security::scope`) has already cleared.

mod ports;

pub use ports::{parse_ports, top_ports};

use futures::stream::StreamExt;
use serde::Serialize;
use std::time::Duration;

/// One open port, for serialized scan output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct PortResult {
    pub port: u16,
}

/// Scan `ports` on `host` with a bounded TCP connect sweep, returning the open
/// ports in completion order. At most `concurrency` connections are in flight
/// at once, and each attempt is abandoned after `timeout_ms` milliseconds.
///
/// Network I/O: authorize `host` through the scope guard before calling.
pub async fn scan(host: &str, ports: &[u16], concurrency: usize, timeout_ms: u64) -> Vec<u16> {
    // A zero budget would stall the stream; keep at least one connection moving.
    let concurrency = concurrency.max(1);
    let timeout = Duration::from_millis(timeout_ms);
    futures::stream::iter(ports.iter().copied())
        .map(|port| async move {
            match tokio::time::timeout(timeout, tokio::net::TcpStream::connect((host, port))).await
            {
                Ok(Ok(_stream)) => Some(port),
                _ => None,
            }
        })
        .buffer_unordered(concurrency)
        .filter_map(|open| async move { open })
        .collect()
        .await
}
