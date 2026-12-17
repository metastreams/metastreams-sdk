//! What the stream socket and the signer socket share: why a socket ends, its keepalive, and its
//! close.

use std::fmt;
use std::pin::Pin;

use futures::{SinkExt, StreamExt};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::watch;
use tokio::time::{Instant, Interval, Sleep, interval_at, sleep_until, timeout};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::{self, Message, Utf8Bytes};

use metastreams_types::error::{ErrorCode, ErrorDetail};

use crate::constants::{CLOSE_GRACE, IDLE_TIMEOUT, PING_INTERVAL};
use crate::error::MetastreamsError;

/// Why a socket or a subscription ends. Each reason is transient except [`KeyRevoked`](Self::KeyRevoked),
/// [`CreditsExhausted`](Self::CreditsExhausted) and [`PlanExcluded`](Self::PlanExcluded).
/// [`Failed`](Self::Failed) is transient only for a fault of the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CloseReason {
    /// The server closes the socket with `4008` because the socket reads too slowly.
    SlowConsumer,
    /// The reader left a buffer full. The SDK closes that subscription, or the whole signer
    /// socket.
    Lagged,
    /// The server closes the socket with `1001` to drain for a restart.
    ServerRestarting,
    /// The server closes the socket with `1008` because the key is revoked. On a signer socket, the
    /// key can also have lost its right to trade.
    KeyRevoked,
    /// The server closes the socket with `4402` because the organization's credits this billing
    /// period reach its plan's limit.
    CreditsExhausted,
    /// The server closes the socket with `4403` because the organization's plan sells no streams.
    PlanExcluded,
    /// The server closes the socket with a code this build does not name.
    Other {
        /// The close code.
        code: u16,
        /// The close reason text.
        reason: String,
    },
    /// The socket ends without a close the server names.
    Lost(LostCause),
    /// The server ends this subscription only, with an `error` frame that names it.
    Failed(Box<ErrorDetail>),
    /// This side closes the socket with [`StreamConnection::close`](crate::StreamConnection::close)
    /// or [`SignerConnection::close`](crate::SignerConnection::close), or by dropping the
    /// connection.
    Client,
}

impl CloseReason {
    /// Whether a new socket can carry the subscription again.
    #[must_use]
    pub fn is_transient(&self) -> bool {
        match self {
            Self::KeyRevoked | Self::CreditsExhausted | Self::PlanExcluded => false,
            // A channel the organization lost does not come back on a new socket.
            Self::Failed(error) => {
                matches!(error.code, ErrorCode::InternalError | ErrorCode::ServiceUnavailable)
            }
            Self::SlowConsumer
            | Self::Lagged
            | Self::ServerRestarting
            | Self::Other { .. }
            | Self::Lost(_)
            | Self::Client => true,
        }
    }

    /// The reason for a task that ends without publishing one, such as by a panic.
    pub(crate) fn task_ended() -> Self {
        Self::Lost(LostCause::TaskEnded)
    }

    fn from_frame(frame: Option<CloseFrame>) -> Self {
        let Some(frame) = frame else {
            return Self::Lost(LostCause::NoCloseCode);
        };
        match u16::from(frame.code) {
            1001 => Self::ServerRestarting,
            1008 => Self::KeyRevoked,
            4008 => Self::SlowConsumer,
            4402 => Self::CreditsExhausted,
            4403 => Self::PlanExcluded,
            code => Self::Other { code, reason: frame.reason.as_str().to_owned() },
        }
    }
}

impl fmt::Display for CloseReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SlowConsumer => f.write_str("slow consumer (4008)"),
            Self::Lagged => f.write_str("a reader left its buffer unread"),
            Self::ServerRestarting => f.write_str("server restarting (1001)"),
            Self::KeyRevoked => f.write_str("key revoked (1008)"),
            Self::CreditsExhausted => f.write_str("credits exhausted (4402)"),
            Self::PlanExcluded => f.write_str("plan excludes streams (4403)"),
            Self::Other { code, reason } => write!(f, "{reason} ({code})"),
            Self::Lost(cause) => write!(f, "connection lost: {cause}"),
            Self::Failed(error) => {
                write!(f, "the server ended it with {:?}: {}", error.code, error.message)
            }
            Self::Client => f.write_str("closed by the client"),
        }
    }
}

/// Why a socket ends without a close the server names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LostCause {
    /// The server sends a close frame without a code.
    NoCloseCode,
    /// The connection ends without a close frame.
    Ended,
    /// The server sends no frame within the idle timeout, not even a `pong`.
    IdleTimeout,
    /// A read or write on the socket fails.
    Transport(String),
    /// The SDK's socket task ends without a reason, such as by a panic.
    TaskEnded,
}

impl fmt::Display for LostCause {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoCloseCode => f.write_str("the server closed without a code"),
            Self::Ended => f.write_str("the socket ended"),
            Self::IdleTimeout => f.write_str("no frame within the idle timeout"),
            Self::Transport(error) => f.write_str(error),
            Self::TaskEnded => f.write_str("the stream task ended"),
        }
    }
}

/// The ping and idle deadlines of one socket. The server never pings first.
pub(crate) struct Keepalive {
    ping: Interval,
    last_heard: Instant,
    /// Moves to the new deadline only when it fires, so a frame moves only `last_heard`.
    idle: Pin<Box<Sleep>>,
}

impl Keepalive {
    pub(crate) fn new() -> Self {
        let now = Instant::now();
        Self {
            ping: interval_at(now + PING_INTERVAL, PING_INTERVAL),
            last_heard: now,
            idle: Box::pin(sleep_until(now + IDLE_TIMEOUT)),
        }
    }

    /// Records a frame from the server.
    pub(crate) fn heard(&mut self) {
        self.last_heard = Instant::now();
    }

    /// Waits until a ping is due. Fails as `IdleTimeout` when the server stays silent too long.
    pub(crate) async fn due(&mut self) -> Result<(), CloseReason> {
        loop {
            tokio::select! {
                _ = self.ping.tick() => return Ok(()),
                () = &mut self.idle => {
                    let deadline = self.last_heard + IDLE_TIMEOUT;
                    if deadline <= Instant::now() {
                        return Err(CloseReason::Lost(LostCause::IdleTimeout));
                    }
                    self.idle.as_mut().reset(deadline);
                }
            }
        }
    }
}

/// What one read of `socket` holds: a text frame, nothing to act on, or the socket's end.
pub(crate) async fn read_frame<T: AsyncRead + AsyncWrite + Unpin>(
    socket: &mut WebSocketStream<T>,
    frame: Option<tungstenite::Result<Message>>,
) -> Result<Option<Utf8Bytes>, CloseReason> {
    match frame {
        Some(Ok(Message::Text(text))) => Ok(Some(text)),
        Some(Ok(Message::Close(frame))) => {
            // tungstenite queues the reply to a close, and only a flush sends it.
            if let Err(error) = timeout(CLOSE_GRACE, socket.flush()).await {
                tracing::warn!(?error, "socket.flush failed");
            }
            Err(CloseReason::from_frame(frame))
        }
        Some(Ok(_)) => Ok(None),
        Some(Err(error)) => Err(CloseReason::Lost(LostCause::Transport(error.to_string()))),
        None => Err(CloseReason::Lost(LostCause::Ended)),
    }
}

/// Sends a normal close on `socket`, then reads until the server's echo.
pub(crate) async fn close_socket<T: AsyncRead + AsyncWrite + Unpin>(
    socket: &mut WebSocketStream<T>,
) {
    let normal = CloseFrame { code: CloseCode::Normal, reason: "".into() };
    // A peer that does not echo the close within the grace gets dropped.
    if timeout(CLOSE_GRACE, async {
        // A socket dropped before the echo can reset the server's read of the close.
        if socket.close(Some(normal)).await.is_ok() {
            while let Some(Ok(_)) = socket.next().await {}
        }
    })
    .await
    .is_err()
    {
        tracing::debug!("the peer did not echo the close in time");
    }
}

/// Waits for the reason the socket's task publishes as it ends.
pub(crate) async fn wait_closed(mut closed: watch::Receiver<Option<CloseReason>>) -> CloseReason {
    match closed.wait_for(Option::is_some).await {
        Ok(reason) => reason.clone().unwrap_or_else(CloseReason::task_ended),
        Err(_) => CloseReason::task_ended(),
    }
}

/// The `Closed` error of a socket whose task published `closed`.
pub(crate) fn closed_error(closed: &watch::Receiver<Option<CloseReason>>) -> MetastreamsError {
    let reason = closed.borrow().clone();
    MetastreamsError::Closed(reason.unwrap_or_else(CloseReason::task_ended))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_close_code_maps_to_its_reason_and_transience() {
        let failed = |code| {
            let message = "Gone.".to_owned();
            CloseReason::Failed(Box::new(ErrorDetail { code, message, details: None }))
        };
        let frame = |code: u16| Some(CloseFrame { code: CloseCode::from(code), reason: "".into() });
        let cases = [
            (CloseReason::from_frame(frame(4008)), CloseReason::SlowConsumer, true),
            (CloseReason::from_frame(frame(1008)), CloseReason::KeyRevoked, false),
            (CloseReason::from_frame(frame(4402)), CloseReason::CreditsExhausted, false),
            (CloseReason::from_frame(frame(4403)), CloseReason::PlanExcluded, false),
            (failed(ErrorCode::ServiceUnavailable), failed(ErrorCode::ServiceUnavailable), true),
            (failed(ErrorCode::NotFound), failed(ErrorCode::NotFound), false),
        ];
        for (reason, expected, transient) in cases {
            assert_eq!(reason, expected);
            assert_eq!(reason.is_transient(), transient, "{reason:?}");
        }
    }
}
