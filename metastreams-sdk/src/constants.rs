//! Where the API lives, how long one request may take, and how the stream socket keeps time.

use std::time::Duration;

/// The production API origin.
pub const BASE_URL: &str = "https://api.metastreams.io";

/// The header that names an order on `POST /v1/orders`, and a strategy on `POST /v1/strategies`.
pub(crate) const IDEMPOTENCY_KEY_HEADER: &str = "X-Idempotency-Key";

/// Deadline for one REST request: connect, transfer and body read.
pub(crate) const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// Deadline for the TCP and TLS connect, and for the stream socket's whole handshake.
pub(crate) const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// Deadline for the direct stream socket's handshake, after which it opens on the base URL.
pub(crate) const DIRECT_CONNECT_TIMEOUT: Duration = Duration::from_secs(3);

/// How often an idle stream socket sends `ping`; the server never pings first.
pub(crate) const PING_INTERVAL: Duration = Duration::from_secs(15);

/// How long a stream socket may stay silent before it counts as lost.
pub(crate) const IDLE_TIMEOUT: Duration = Duration::from_secs(45);

/// How long the closing handshake may take before the SDK drops the socket.
pub(crate) const CLOSE_GRACE: Duration = Duration::from_secs(5);

/// Subscribes and unsubscribes one stream socket may hold unsent.
pub(crate) const COMMAND_BUFFER: usize = 256;

/// Sign requests and refusals one signer socket may hold unread before the SDK closes it.
pub(crate) const SIGNER_BUFFER: usize = 256;

/// Updates and exits one subscription may hold unread before the SDK closes it.
pub(crate) const SUBSCRIPTION_BUFFER: usize = 1024;
