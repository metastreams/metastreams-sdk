//! The `/v1/signer/stream` socket: one [`SignerConnection`] takes the organization's sign requests
//! and sends the answers. <https://docs.metastreams.io> documents the protocol.

use futures::{SinkExt, StreamExt};
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::mpsc::error::TrySendError;
use tokio::sync::{mpsc, watch};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::{self, Message};
use tracing::{debug, warn};
use uuid::Uuid;

use metastreams_types::error::ErrorDetail;
use metastreams_types::signer::{SignRequest, SignedTx, SignerClientMessage, SignerServerMessage};

use crate::constants::{COMMAND_BUFFER, SIGNER_BUFFER};
use crate::error::Result;
use crate::socket::{
    CloseReason, Keepalive, LostCause, close_socket, closed_error, read_frame, wait_closed,
};

/// One frame the server sends a signer, in the order it sends them.
#[derive(Debug, Clone, PartialEq)]
pub enum SignerEvent {
    /// A request to sign. Answer it before its `expires_at`. A signer that does not hold the
    /// wallet sends nothing, and another signer can answer.
    Request(Box<SignRequest>),
    /// The server refused a frame this side sent. `NOT_FOUND` names an answer to a request that is
    /// not open. `VALIDATION_ERROR` names a frame the server could not read.
    Refused {
        /// The request the refused frame named, when the server read one.
        request_id: Option<Uuid>,
        /// The error, as the REST envelope carries it.
        error: ErrorDetail,
    },
    /// A frame this version cannot read, such as a request on a chain it does not know. Refuse a
    /// request it names, or the swap waits until it fails as `signerUnavailable`.
    Unreadable {
        /// The request the frame names, when this version can read the id.
        request_id: Option<Uuid>,
        /// Why the frame does not read.
        error: String,
    },
}

/// One open `/v1/signer/stream` socket.
///
/// The socket lives as long as this handle, and it never reconnects. After a transient close, the
/// signer connects again itself. The server asks again for a request no signer answered.
#[derive(Debug)]
pub struct SignerConnection {
    events: mpsc::Receiver<SignerEvent>,
    /// The only strong sender, held unused: dropping it closes the socket after the queued answers.
    _frames: mpsc::Sender<SignerClientMessage>,
    answers: SignerAnswers,
}

impl SignerConnection {
    /// Hands `socket` to a task that runs it until it closes.
    pub(crate) fn spawn<T>(socket: WebSocketStream<T>) -> Self
    where
        T: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let (events, events_rx) = mpsc::channel(SIGNER_BUFFER);
        let (frames, frames_rx) = mpsc::channel(COMMAND_BUFFER);
        let (closing, closed) = watch::channel(None);
        let answers = SignerAnswers { frames: frames.downgrade(), closed };
        let driver = Driver { socket, events, answers: frames_rx, closing };
        tokio::spawn(driver.run());
        Self { events: events_rx, _frames: frames, answers }
    }

    /// The next frame. `None` once the socket closes; [`closed`](Self::closed) says why.
    pub async fn next(&mut self) -> Option<SignerEvent> {
        self.events.recv().await
    }

    /// A handle that answers requests from another task. It fails once this connection closes.
    #[must_use]
    pub fn answers(&self) -> SignerAnswers {
        self.answers.clone()
    }

    /// As [`SignerAnswers::sign`].
    ///
    /// # Errors
    /// `Closed` when the socket is gone.
    pub async fn sign(&self, request_id: Uuid, tx: SignedTx) -> Result<()> {
        self.answers.sign(request_id, tx).await
    }

    /// As [`SignerAnswers::refuse`].
    ///
    /// # Errors
    /// `Closed` when the socket is gone.
    pub async fn refuse(&self, request_id: Uuid) -> Result<()> {
        self.answers.refuse(request_id).await
    }

    /// Waits until the socket closes, and says why. `KeyRevoked` means the key can no longer trade.
    pub async fn closed(&self) -> CloseReason {
        wait_closed(self.answers.closed.clone()).await
    }

    /// Sends the queued answers and the close frame, and waits until the socket closes.
    pub async fn close(self) {
        let closed = self.answers.closed.clone();
        drop(self);
        wait_closed(closed).await;
    }
}

/// Sends a signer's answers on its socket. Clone it to answer from several tasks.
#[derive(Debug, Clone)]
pub struct SignerAnswers {
    /// Weak, so that an answer handle does not hold the socket open.
    frames: mpsc::WeakSender<SignerClientMessage>,
    closed: watch::Receiver<Option<CloseReason>>,
}

impl SignerAnswers {
    /// Answers `request_id` with the transaction the wallet signed. The server sends no reply when
    /// it accepts the answer. Read the result from the order.
    ///
    /// `Ok` means the answer is queued on the socket. A close before it goes out loses it, and
    /// the server then asks again.
    ///
    /// # Errors
    /// `Closed` when the socket is gone.
    pub async fn sign(&self, request_id: Uuid, tx: SignedTx) -> Result<()> {
        self.send(SignerClientMessage::Sign { request_id, tx }).await
    }

    /// Refuses `request_id`. The swap fails as `signatureRefused`, and no new request follows.
    ///
    /// # Errors
    /// `Closed` when the socket is gone.
    pub async fn refuse(&self, request_id: Uuid) -> Result<()> {
        self.send(SignerClientMessage::Refuse { request_id }).await
    }

    async fn send(&self, frame: SignerClientMessage) -> Result<()> {
        let Some(frames) = self.frames.upgrade() else {
            return Err(closed_error(&self.closed));
        };
        frames.send(frame).await.map_err(|_| closed_error(&self.closed))
    }
}

/// The task that owns the socket.
struct Driver<T> {
    socket: WebSocketStream<T>,
    events: mpsc::Sender<SignerEvent>,
    answers: mpsc::Receiver<SignerClientMessage>,
    closing: watch::Sender<Option<CloseReason>>,
}

impl<T: AsyncRead + AsyncWrite + Unpin + Send + 'static> Driver<T> {
    async fn run(mut self) {
        let reason = self.serve().await;
        debug!(%reason, "metastreams signer socket closed");
        self.closing.send_replace(Some(reason));
    }

    async fn serve(&mut self) -> CloseReason {
        let mut keepalive = Keepalive::new();
        loop {
            let outcome = tokio::select! {
                frame = self.socket.next() => {
                    keepalive.heard();
                    match read_frame(&mut self.socket, frame).await {
                        Ok(Some(text)) => {
                            if let Err(reason) = self.on_text(text.as_str()) {
                                close_socket(&mut self.socket).await;
                                return reason;
                            }
                            Ok(())
                        }
                        Ok(None) => Ok(()),
                        Err(reason) => return reason,
                    }
                }
                answer = self.answers.recv() => match answer {
                    Some(answer) => self.send(&answer).await,
                    None => {
                        close_socket(&mut self.socket).await;
                        return CloseReason::Client;
                    }
                },
                due = keepalive.due() => match due {
                    Ok(()) => self.send(&SignerClientMessage::Ping).await,
                    Err(reason) => return reason,
                },
            };
            if let Err(error) = outcome {
                return CloseReason::Lost(LostCause::Transport(error.to_string()));
            }
        }
    }

    /// Hands each frame to the reader without waiting. A full buffer closes the
    /// socket as `Lagged`, so no request goes unseen.
    fn on_text(&mut self, text: &str) -> std::result::Result<(), CloseReason> {
        let event = match serde_json::from_str::<SignerServerMessage>(text) {
            Ok(SignerServerMessage::SignRequest { data }) => SignerEvent::Request(data),
            Ok(SignerServerMessage::Error { request_id, error }) => {
                SignerEvent::Refused { request_id, error }
            }
            Ok(SignerServerMessage::Pong | SignerServerMessage::Unknown) => return Ok(()),
            Err(error) => {
                warn!(%error, "metastreams sent an unreadable signer frame");
                SignerEvent::Unreadable {
                    request_id: named_request(text),
                    error: error.to_string(),
                }
            }
        };
        match self.events.try_send(event) {
            Ok(()) => Ok(()),
            Err(TrySendError::Full(_)) => {
                warn!("the signer's events went unread; closing its socket");
                Err(CloseReason::Lagged)
            }
            Err(TrySendError::Closed(_)) => Err(CloseReason::Client),
        }
    }

    async fn send(&mut self, frame: &SignerClientMessage) -> tungstenite::Result<()> {
        let text = serde_json::to_string(frame).expect("a signer frame serializes to JSON");
        self.socket.send(Message::text(text)).await
    }
}

/// The request id a frame names, read alone, because the rest of the frame may not read.
fn named_request(text: &str) -> Option<Uuid> {
    let frame: Value = serde_json::from_str(text).ok()?;
    let id = frame["data"]["requestId"].as_str().or_else(|| frame["requestId"].as_str())?;
    id.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::future::Future;

    use serde_json::json;
    use tokio::net::{TcpListener, TcpStream};
    use tokio::task::JoinHandle;
    use tokio_tungstenite::accept_hdr_async;
    use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};
    use tokio_tungstenite::tungstenite::protocol::CloseFrame;
    use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;

    use metastreams_types::error::ErrorCode;

    use crate::MetastreamsProvider;
    use crate::error::MetastreamsError;

    const KEY: &str = "meta_trading";
    const REQUEST_ID: &str = "0b7e7c1e-0a1f-4a6e-9c55-3f2b8f0d9a41";

    type ServerSocket = WebSocketStream<TcpStream>;

    /// A server that upgrades one signer handshake with the key, then runs `script` on it.
    async fn serve<S, Fut>(script: S) -> (MetastreamsProvider, JoinHandle<()>)
    where
        S: FnOnce(ServerSocket) -> Fut + Send + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
        let address = listener.local_addr().expect("an address");
        let server = tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.expect("a client");
            let check = |request: &Request, response: Response| {
                assert_eq!(request.uri().path(), "/v1/signer/stream");
                let presented = request.headers()["authorization"].to_str().expect("ASCII");
                assert_eq!(presented, format!("Bearer {KEY}"));
                Ok(response)
            };
            script(accept_hdr_async(tcp, check).await.expect("an upgrade")).await;
        });
        let provider = MetastreamsProvider::new_with_base_url(KEY, &format!("http://{address}"))
            .expect("provider");
        (provider, server)
    }

    fn sign_request() -> Value {
        json!({
            "type": "signRequest",
            "data": {
                "requestId": REQUEST_ID,
                "swapId": "7d1c0f0e-2b0f-5c0a-8a55-0c9e3f6b1d22",
                "organizationId": "2b4c7a10-3e5f-4d6a-9b8c-1f2e3d4c5b6a",
                "orderId": "5f0c1b9e-6c0b-5a43-9d6e-2f1f0a7f3c11",
                "chain": "solana",
                "walletAddress": "9xQeWvG816bUx9EPjHmaT23yvVM2ZWbrrpZb9PusVFin",
                "tokenAddress": "JUPyiwrYJFskUPiHa7hkeR8VUtAeFoSYbKedZNsDvCN",
                "side": "buy",
                "amountIn": "0.5",
                "minOut": "1197.52",
                "tx": { "chainType": "solana", "version": "v0", "transaction": "AQAAAA==" },
                "expiresAt": 1_795_000_020_000_u64,
            },
        })
    }

    async fn push(socket: &mut ServerSocket, frame: Value) {
        socket.send(Message::text(frame.to_string())).await.expect("a frame");
    }

    /// The next text frame the client sends, skipping its pings.
    async fn read(socket: &mut ServerSocket) -> Value {
        loop {
            let Some(Ok(Message::Text(text))) = socket.next().await else {
                panic!("expected a text frame");
            };
            let frame: Value = serde_json::from_str(text.as_str()).expect("JSON");
            if frame["action"] != "ping" {
                return frame;
            }
        }
    }

    #[tokio::test]
    async fn a_signer_takes_a_request_and_answers_it() {
        let (provider, server) = serve(|mut socket| async move {
            push(&mut socket, json!({ "type": "pong" })).await;
            push(&mut socket, json!({ "type": "notice" })).await;
            push(&mut socket, sign_request()).await;
            let answer = read(&mut socket).await;
            assert_eq!(
                answer,
                json!({
                    "action": "sign",
                    "requestId": REQUEST_ID,
                    "tx": { "chainType": "solana", "transaction": "AZx3" },
                })
            );
            push(
                &mut socket,
                json!({ "type": "error", "requestId": REQUEST_ID, "code": "NOT_FOUND", "message": "Gone." }),
            )
            .await;
            assert_eq!(read(&mut socket).await, json!({ "action": "refuse", "requestId": REQUEST_ID }));
        })
        .await;
        let mut signer = provider.connect_signer().await.expect("a signer socket");

        let Some(SignerEvent::Request(request)) = signer.next().await else {
            panic!("expected a sign request");
        };
        let tx = SignedTx::Solana { transaction: "AZx3".into() };
        signer.sign(request.request_id, tx).await.expect("an answer");

        let Some(SignerEvent::Refused { request_id, error }) = signer.next().await else {
            panic!("expected a refusal");
        };
        assert_eq!(request_id, Some(request.request_id));
        assert_eq!(error.code, ErrorCode::NotFound);
        signer.answers().refuse(request.request_id).await.expect("an answer");
        server.await.expect("the server's script");
    }

    #[tokio::test]
    async fn a_request_this_version_cannot_read_still_names_its_id() {
        let (provider, server) = serve(|mut socket| async move {
            let mut frame = sign_request();
            frame["data"]["chain"] = json!("newchain");
            push(&mut socket, frame).await;
            assert_eq!(
                read(&mut socket).await,
                json!({ "action": "refuse", "requestId": REQUEST_ID })
            );
        })
        .await;
        let mut signer = provider.connect_signer().await.expect("a signer socket");

        let Some(SignerEvent::Unreadable { request_id: Some(id), error }) = signer.next().await
        else {
            panic!("expected an unreadable frame that names its request");
        };
        assert!(error.contains("newchain"), "{error}");
        signer.refuse(id).await.expect("an answer");
        server.await.expect("the server's script");
    }

    #[tokio::test]
    async fn a_key_that_can_no_longer_trade_closes_the_socket() {
        let (provider, server) = serve(|mut socket| async move {
            let revoked = CloseFrame { code: CloseCode::Policy, reason: "".into() };
            socket.close(Some(revoked)).await.expect("a close");
            while let Some(Ok(_)) = socket.next().await {}
        })
        .await;
        let mut signer = provider.connect_signer().await.expect("a signer socket");

        assert_eq!(signer.next().await, None);
        assert_eq!(signer.closed().await, CloseReason::KeyRevoked);
        let late = signer.refuse(Uuid::nil()).await.expect_err("the socket is gone");
        assert!(matches!(late, MetastreamsError::Closed(CloseReason::KeyRevoked)), "{late:?}");
        server.await.expect("the server's script");
    }

    #[tokio::test]
    async fn close_sends_a_normal_close() {
        let (provider, server) = serve(|mut socket| async move {
            let Some(Ok(Message::Close(Some(frame)))) = socket.next().await else {
                panic!("expected a close frame");
            };
            assert_eq!(frame.code, CloseCode::Normal);
        })
        .await;
        let signer = provider.connect_signer().await.expect("a signer socket");
        let answers = signer.answers();

        signer.close().await;

        assert!(answers.refuse(Uuid::nil()).await.is_err());
        server.await.expect("the server's script");
    }
}
