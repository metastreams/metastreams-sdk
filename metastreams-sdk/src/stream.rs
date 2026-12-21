//! The `/v1/stream` socket: one [`StreamConnection`] carries many typed [`SubscriptionStream`]s.
//! <https://docs.metastreams.io/streams/overview> documents the protocol.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::fmt;
use std::marker::PhantomData;
use std::pin::Pin;
use std::sync::{Arc, OnceLock};
use std::task::{Context, Poll, ready};
use std::time::Duration;

use futures::{SinkExt, Stream, StreamExt};
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::mpsc::error::TrySendError;
use tokio::sync::{mpsc, oneshot, watch};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::{self, Message};
use tracing::{debug, warn};

use metastreams_types::candle::{CandleDenomination, CandleMetric};
use metastreams_types::error::ErrorDetail;
use metastreams_types::filter::CandleFilter;
use metastreams_types::stream::{
    ClientMessage, ServerMessage, SubscribeOptions, Subscription, SubscriptionId, Throttled,
};

use crate::constants::{COMMAND_BUFFER, SUBSCRIPTION_BUFFER};
use crate::error::{MetastreamsError, Result};
use crate::socket::{
    CloseReason, Keepalive, LostCause, close_socket, closed_error, read_frame, wait_closed,
};

/// One open `/v1/stream` socket.
///
/// The socket lives as long as this handle; share it behind an `Arc`. It never reconnects.
#[derive(Debug)]
pub struct StreamConnection {
    commands: mpsc::Sender<Command>,
    closed: watch::Receiver<Option<CloseReason>>,
}

impl StreamConnection {
    /// Hands `socket` to a task that routes its frames until it closes.
    pub(crate) fn spawn<T>(socket: WebSocketStream<T>) -> Self
    where
        T: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let (commands, inbox) = mpsc::channel(COMMAND_BUFFER);
        let (closing, closed) = watch::channel(None);
        let driver = Driver {
            socket,
            inbox,
            commands: commands.downgrade(),
            pending: HashMap::new(),
            routes: HashMap::new(),
            last_request: 0,
            closing,
        };
        tokio::spawn(driver.run());
        Self { commands, closed }
    }

    /// Opens one subscription and waits for its ack. Its first update is the next live change.
    /// The stream sends no snapshot, so read the REST view after the ack. `spot.trending` and
    /// `spot.discovery` are the exceptions: each first sends its whole board. `spot.discovery`
    /// sends it as one update per column.
    ///
    /// # Errors
    /// `Rejected` when the server refuses the filter or the key holds its most
    /// subscriptions; `Closed` when the socket is gone.
    pub async fn subscribe<F: Subscription>(&self, filter: &F) -> Result<SubscriptionStream<F>> {
        self.open(filter, SubscribeOptions::default()).await
    }

    /// Opens one subscription that sends each token at most once per `throttle`.
    /// An exit skips the throttle.
    ///
    /// # Errors
    /// `Rejected` with `VALIDATION_ERROR` when `throttle` is above the server's limit;
    /// otherwise as [`subscribe`](Self::subscribe).
    pub async fn subscribe_throttled<F: Throttled>(
        &self,
        filter: &F,
        throttle: Duration,
    ) -> Result<SubscriptionStream<F>> {
        let options =
            SubscribeOptions { throttle_ms: Some(throttle_ms(throttle)), ..Default::default() };
        self.open(filter, options).await
    }

    /// Opens one `spot.candles` subscription, shaped by `options`.
    ///
    /// # Errors
    /// As [`subscribe_throttled`](Self::subscribe_throttled).
    pub async fn subscribe_candles(
        &self,
        filter: &CandleFilter,
        options: CandleOptions,
    ) -> Result<SubscriptionStream<CandleFilter>> {
        let options = SubscribeOptions {
            throttle_ms: options.throttle.map(throttle_ms),
            closed_only: options.closed_only.then_some(true),
            metric: Some(options.metric),
            denomination: Some(options.denomination),
        };
        self.open(filter, options).await
    }

    /// Sends the subscribe and waits for its ack or its refusal.
    async fn open<F: Subscription>(
        &self,
        filter: &F,
        options: SubscribeOptions,
    ) -> Result<SubscriptionStream<F>> {
        let filters = serde_json::to_value(filter).expect("a filter serializes to JSON");
        let (reply, answer) = oneshot::channel();
        let command = Command::Subscribe { channel: F::CHANNEL, filters, options, reply };
        self.commands.send(command).await.map_err(|_| self.closed_error())?;
        let opened = answer.await.map_err(|_| self.closed_error())??;
        Ok(SubscriptionStream { opened, finished: false, filter: PhantomData })
    }

    /// Waits until the socket closes, and says why. Every subscription on it ends then too.
    pub async fn closed(&self) -> CloseReason {
        wait_closed(self.closed.clone()).await
    }

    /// Sends the close frame; every subscription on the socket ends with `Closed(Client)`.
    pub async fn close(self) {
        drop(self.commands);
        wait_closed(self.closed).await;
    }

    fn closed_error(&self) -> MetastreamsError {
        closed_error(&self.closed)
    }
}

/// One frame of a subscription, in the order the server sends it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event<U, E> {
    /// A payload that matches the filter.
    Update(U),
    /// Something the subscription matched leaves it: it stops matching, or the server's tracking
    /// cap evicts it. The subscription stays open, and a later match arrives as a full update.
    Exit(E),
}

/// One subscription's frames, each decoded as an [`Event`] of its channel's payloads.
///
/// It ends with one `Err(Closed)` that says why. Dropping it unsubscribes. A frame
/// that does not decode yields `Err(FrameDecode)`, and the stream goes on.
pub struct SubscriptionStream<F: Subscription> {
    opened: Opened,
    finished: bool,
    filter: PhantomData<fn() -> F>,
}

impl<F: Subscription> SubscriptionStream<F> {
    /// The id the server assigns; every update and exit for this subscription carries it.
    #[must_use]
    pub fn id(&self) -> SubscriptionId {
        self.opened.id
    }
}

impl<F: Subscription> Stream for SubscriptionStream<F> {
    type Item = Result<Event<F::Update, F::Exit>>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        if self.finished {
            return Poll::Ready(None);
        }
        let Some(frame) = ready!(self.opened.frames.poll_recv(cx)) else {
            self.finished = true;
            let reason = self.opened.ended.get().cloned().unwrap_or_else(CloseReason::task_ended);
            return Poll::Ready(Some(Err(MetastreamsError::Closed(reason))));
        };
        Poll::Ready(Some(frame.decode::<F>()))
    }
}

impl<F: Subscription> fmt::Debug for SubscriptionStream<F> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SubscriptionStream")
            .field("channel", &F::CHANNEL)
            .field("id", &self.opened.id)
            .finish_non_exhaustive()
    }
}

/// What a `spot.candles` subscription asks beside its filter.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CandleOptions {
    /// What the values measure.
    pub metric: CandleMetric,
    /// What the values are denominated in.
    pub denomination: CandleDenomination,
    /// Whether to receive only finished buckets.
    pub closed_only: bool,
    /// The shortest gap between two updates of one series; `None` sends every update.
    pub throttle: Option<Duration>,
}

/// A request from a handle to the task that owns the socket.
enum Command {
    Subscribe {
        channel: &'static str,
        filters: Value,
        options: SubscribeOptions,
        reply: oneshot::Sender<Result<Opened>>,
    },
    Unsubscribe {
        id: SubscriptionId,
    },
}

/// One subscription's frame, routed and not yet decoded.
enum Frame {
    Update(Value),
    Exit(Value),
}

impl Frame {
    /// Reads the frame as `F`'s update or exit payload.
    fn decode<F: Subscription>(self) -> Result<Event<F::Update, F::Exit>> {
        let event = match self {
            Self::Update(data) => serde_json::from_value(data).map(Event::Update),
            Self::Exit(data) => serde_json::from_value(data).map(Event::Exit),
        };
        event.map_err(|source| MetastreamsError::FrameDecode { channel: F::CHANNEL, source })
    }
}

/// What an acked subscribe hands back to its caller. Dropping it unsubscribes, even
/// unread in a reply whose caller left. An unsubscribe that a full inbox refuses
/// goes out on the next frame instead.
struct Opened {
    id: SubscriptionId,
    frames: mpsc::Receiver<Frame>,
    ended: Arc<OnceLock<CloseReason>>,
    /// Weak, so that a live subscription does not hold the socket open.
    commands: mpsc::WeakSender<Command>,
}

impl Drop for Opened {
    fn drop(&mut self) {
        if self.ended.get().is_none()
            && let Some(commands) = self.commands.upgrade()
        {
            if commands.try_send(Command::Unsubscribe { id: self.id }).is_err() {
                tracing::debug!("commands.try_send failed: the receiver is gone");
            }
        }
    }
}

/// A subscribe sent and not yet answered.
struct Pending {
    channel: &'static str,
    reply: oneshot::Sender<Result<Opened>>,
}

/// Where one subscription's frames go.
struct Route {
    channel: &'static str,
    frames: mpsc::Sender<Frame>,
    ended: Arc<OnceLock<CloseReason>>,
}

/// The task that owns the socket: it routes each update and exit to its subscription.
struct Driver<T> {
    socket: WebSocketStream<T>,
    inbox: mpsc::Receiver<Command>,
    /// Weak, so that the task does not hold its own inbox open.
    commands: mpsc::WeakSender<Command>,
    /// Unanswered subscribes, keyed by their request id.
    pending: HashMap<String, Pending>,
    routes: HashMap<SubscriptionId, Route>,
    last_request: u64,
    closing: watch::Sender<Option<CloseReason>>,
}

impl<T: AsyncRead + AsyncWrite + Unpin + Send + 'static> Driver<T> {
    async fn run(mut self) {
        let reason = self.serve().await;
        debug!(%reason, "metastreams stream closed");
        self.closing.send_replace(Some(reason.clone()));
        for (_, pending) in self.pending.drain() {
            if pending.reply.send(Err(MetastreamsError::Closed(reason.clone()))).is_err() {
                tracing::debug!("reply.send failed: the receiver is gone");
            }
        }
        for (_, route) in self.routes.drain() {
            if route.ended.set(reason.clone()).is_err() {
                tracing::warn!("ended is set already");
            }
        }
    }

    async fn serve(&mut self) -> CloseReason {
        let mut keepalive = Keepalive::new();
        loop {
            let outcome = tokio::select! {
                frame = self.socket.next() => {
                    keepalive.heard();
                    match read_frame(&mut self.socket, frame).await {
                        Ok(Some(text)) => self.on_text(text.as_str()).await,
                        Ok(None) => Ok(()),
                        Err(reason) => return reason,
                    }
                }
                command = self.inbox.recv() => match command {
                    Some(command) => self.on_command(command).await,
                    None => {
                        close_socket(&mut self.socket).await;
                        return CloseReason::Client;
                    }
                },
                due = keepalive.due() => match due {
                    Ok(()) => self.send(&ClientMessage::Ping).await,
                    Err(reason) => return reason,
                },
            };
            if let Err(error) = outcome {
                return CloseReason::Lost(LostCause::Transport(error.to_string()));
            }
        }
    }

    async fn on_command(&mut self, command: Command) -> tungstenite::Result<()> {
        match command {
            Command::Subscribe { channel, filters, options, reply } => {
                self.last_request += 1;
                let id = self.last_request.to_string();
                self.pending.insert(id.clone(), Pending { channel, reply });
                self.send(&ClientMessage::Subscribe {
                    channel: channel.to_owned(),
                    filters,
                    id: Some(id),
                    options,
                })
                .await
            }
            Command::Unsubscribe { id } => {
                // A lagged or already-unsubscribed subscription has no route: its unsubscribe went out.
                let Some(route) = self.routes.remove(&id) else {
                    return Ok(());
                };
                self.send(&unsubscribe(route.channel, id)).await
            }
        }
    }

    async fn on_text(&mut self, text: &str) -> tungstenite::Result<()> {
        let message = match serde_json::from_str::<ServerMessage>(text) {
            Ok(message) => message,
            Err(error) => {
                warn!(%error, "metastreams sent an unreadable frame");
                return Ok(());
            }
        };
        match message {
            ServerMessage::Update { subscription_id, data, .. } => {
                self.deliver(subscription_id, Frame::Update(data)).await
            }
            ServerMessage::Exit { subscription_id, data, .. } => {
                self.deliver(subscription_id, Frame::Exit(data)).await
            }
            ServerMessage::Ack { id: Some(request), subscription_id: Some(id), .. } => {
                self.open(&request, id);
                Ok(())
            }
            ServerMessage::Error { subscription_id: Some(id), error, .. } => {
                self.end(id, error);
                Ok(())
            }
            ServerMessage::Error { id: Some(request), error, .. } => {
                self.reject(&request, error);
                Ok(())
            }
            ServerMessage::Error { id: None, error, .. } => {
                warn!(code = ?error.code, message = %error.message, "metastreams refused a frame");
                Ok(())
            }
            ServerMessage::Ack { .. } | ServerMessage::Pong | ServerMessage::Unknown => Ok(()),
        }
    }

    /// Routes the ack of subscribe `request` to its caller. A caller that left drops the
    /// `Opened`, and that drop unsubscribes it.
    fn open(&mut self, request: &str, id: SubscriptionId) {
        let Some(Pending { channel, reply }) = self.pending.remove(request) else {
            return;
        };
        let (frames, receiver) = mpsc::channel(SUBSCRIPTION_BUFFER);
        let ended = Arc::new(OnceLock::new());
        self.routes.insert(id, Route { channel, frames, ended: Arc::clone(&ended) });
        let commands = self.commands.clone();
        if reply.send(Ok(Opened { id, frames: receiver, ended, commands })).is_err() {
            tracing::debug!("reply.send failed: the receiver is gone");
        }
    }

    /// Hands the refusal of subscribe `request` to its caller.
    fn reject(&mut self, request: &str, error: ErrorDetail) {
        let Some(Pending { channel, reply }) = self.pending.remove(request) else {
            return;
        };
        if reply.send(Err(MetastreamsError::Rejected { channel, error: Box::new(error) })).is_err()
        {
            tracing::debug!("reply.send failed: the receiver is gone");
        }
    }

    /// Ends subscription `id`, which the server closed with `error`. Its stream yields the frames
    /// it holds, then the close.
    fn end(&mut self, id: SubscriptionId, error: ErrorDetail) {
        // The server's close can race this side's unsubscribe.
        let Some(route) = self.routes.remove(&id) else {
            return;
        };
        let (code, message) = (error.code, error.message.as_str());
        warn!(channel = route.channel, ?id, ?code, message, "metastreams ended a subscription");
        if route.ended.set(CloseReason::Failed(Box::new(error))).is_err() {
            tracing::warn!("ended is set already");
        }
    }

    /// Hands `frame` to subscription `id` without waiting, so one unread subscription
    /// cannot stall the others.
    async fn deliver(&mut self, id: SubscriptionId, frame: Frame) -> tungstenite::Result<()> {
        // A frame can race its own unsubscribe.
        let Entry::Occupied(route) = self.routes.entry(id) else {
            return Ok(());
        };
        match route.get().frames.try_send(frame) {
            Ok(()) => Ok(()),
            Err(TrySendError::Closed(_)) => {
                let route = route.remove();
                self.send(&unsubscribe(route.channel, id)).await
            }
            Err(TrySendError::Full(_)) => {
                let route = route.remove();
                if route.ended.set(CloseReason::Lagged).is_err() {
                    tracing::warn!("ended is set already");
                }
                warn!(channel = route.channel, ?id, "metastreams subscription lagged; closing it");
                self.send(&unsubscribe(route.channel, id)).await
            }
        }
    }

    async fn send(&mut self, message: &ClientMessage) -> tungstenite::Result<()> {
        let text = serde_json::to_string(message).expect("a client frame serializes to JSON");
        self.socket.send(Message::text(text)).await
    }
}

/// `throttle` in whole milliseconds, rounded up so the server's gap is never shorter. Rounded
/// down, a gap below 1 ms is 0, and 0 sends every update.
fn throttle_ms(throttle: Duration) -> u64 {
    u64::try_from(throttle.as_nanos().div_ceil(1_000_000)).unwrap_or(u64::MAX)
}

fn unsubscribe(channel: &'static str, id: SubscriptionId) -> ClientMessage {
    ClientMessage::Unsubscribe { channel: channel.to_owned(), subscription_id: Some(id) }
}

#[cfg(test)]
mod tests {
    use super::*;

    use tokio::time::{Instant, timeout};
    use tokio_tungstenite::tungstenite::error::ProtocolError;
    use tokio_tungstenite::tungstenite::protocol::CloseFrame;
    use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;

    use metastreams_types::error::ErrorCode;

    use crate::constants::{IDLE_TIMEOUT, PING_INTERVAL};

    use std::future::Future;

    use futures::poll;
    use reqwest::StatusCode;
    use serde_json::json;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};
    use tokio::task::JoinHandle;
    use tokio_tungstenite::accept_hdr_async;
    use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};
    use tokio_tungstenite::tungstenite::protocol::Role;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use metastreams_types::address::MultiChainAddress;
    use metastreams_types::candle::Timeframe;
    use metastreams_types::chain::SpotChain;
    use metastreams_types::filter::{Range, TokenFilter};
    use metastreams_types::stream::{AckStatus, UiTokenExit};

    use crate::MetastreamsProvider;

    const KEY: &str = "meta_test";
    const MINT: &str = "So11111111111111111111111111111111111111112";
    const WALLET: &str = "9xQeWvG816bUx9EPjHmaT23yvVM2ZWbrrpZb9PusVFin";
    const AT: i64 = 1_700_000_000_000;

    type ServerSocket = WebSocketStream<TcpStream>;

    /// The answer of a server with no direct stream to its connect call.
    const NOT_FOUND: &[u8] =
        b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n";

    /// A one-socket server with no direct stream. It checks the upgrade, then runs `script` on it.
    async fn serve<S, Fut>(script: S) -> (MetastreamsProvider, JoinHandle<()>)
    where
        S: FnOnce(ServerSocket) -> Fut + Send + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
        let address = listener.local_addr().expect("an address");
        let server = tokio::spawn(accept_one(listener, KEY.to_owned(), script));
        let provider = MetastreamsProvider::new_with_base_url(KEY, &format!("http://{address}"))
            .expect("provider");
        (provider, server)
    }

    /// Answer each plain request on `listener` with `404`, as a server with no direct stream does.
    /// Then upgrade the first handshake that presents `bearer`, and run `script` on it.
    async fn accept_one<S, Fut>(listener: TcpListener, bearer: String, script: S)
    where
        S: FnOnce(ServerSocket) -> Fut + Send + 'static,
        Fut: Future<Output = ()> + Send,
    {
        loop {
            let (mut tcp, _) = listener.accept().await.expect("a client");
            let mut head = [0_u8; 4];
            tcp.peek(&mut head).await.expect("a request");
            if &head != b"GET " {
                tcp.write_all(NOT_FOUND).await.expect("a write");
                continue;
            }
            #[allow(
                clippy::result_large_err,
                reason = "the websocket handshake callback fixes the error type"
            )]
            let check = |request: &Request, response: Response| {
                assert_eq!(request.uri().path(), "/v1/stream");
                let presented = request.headers()["authorization"].to_str().expect("ASCII");
                assert_eq!(presented, format!("Bearer {bearer}"));
                Ok(response)
            };
            script(accept_hdr_async(tcp, check).await.expect("an upgrade")).await;
            return;
        }
    }

    #[tokio::test]
    async fn connect_opens_the_direct_stream_with_the_token_it_is_given() {
        let direct = TcpListener::bind("127.0.0.1:0").await.expect("a port");
        let url = format!("ws://{}/v1/stream", direct.local_addr().expect("an address"));
        let _direct = tokio::spawn(accept_one(direct, "metaconnect_t".to_owned(), drain));
        let api = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/stream/connect"))
            .respond_with(ResponseTemplate::new(201).set_body_json(json!({
                "url": url,
                "token": "metaconnect_t",
                "expiresAt": AT,
            })))
            .expect(1)
            .mount(&api)
            .await;
        let provider = MetastreamsProvider::new_with_base_url(KEY, &api.uri()).expect("provider");

        provider.connect().await.expect("a direct socket");
    }

    /// The error a connect call that answers `status` returns, with no try on the proxied route.
    async fn refused_connect(status: u16, code: &str) -> MetastreamsError {
        let api = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/stream/connect"))
            .respond_with(
                ResponseTemplate::new(status)
                    .insert_header("retry-after", "1")
                    .set_body_json(json!({ "error": { "code": code, "message": "Refused." } })),
            )
            .expect(1)
            .mount(&api)
            .await;
        let base_stream = Mock::given(method("GET")).and(path("/v1/stream"));
        base_stream.respond_with(ResponseTemplate::new(500)).expect(0).mount(&api).await;
        let provider = MetastreamsProvider::new_with_base_url(KEY, &api.uri()).expect("provider");

        provider.connect().await.expect_err("a refusal")
    }

    #[tokio::test]
    async fn a_refused_connect_call_is_returned_and_never_retried_on_the_proxied_route() {
        let unauthorized = refused_connect(401, "UNAUTHORIZED").await;
        assert!(matches!(
            unauthorized,
            MetastreamsError::Api { status: StatusCode::UNAUTHORIZED, .. }
        ));

        let exhausted = refused_connect(402, "CREDITS_EXHAUSTED").await;
        assert!(matches!(
            exhausted,
            MetastreamsError::Api { status: StatusCode::PAYMENT_REQUIRED, .. }
        ));

        let limited = refused_connect(429, "RATE_LIMITED").await;
        assert!(matches!(limited, MetastreamsError::RateLimited { .. }), "{limited:?}");
    }

    #[tokio::test]
    async fn connect_falls_back_to_the_proxied_route_when_the_direct_handshake_hangs() {
        // The direct listener accepts the connection and never answers the upgrade.
        let silent = TcpListener::bind("127.0.0.1:0").await.expect("a port");
        let url = format!("ws://{}/v1/stream", silent.local_addr().expect("an address"));
        let _silent = tokio::spawn(async move {
            let (_held, _) = silent.accept().await.expect("a client");
            std::future::pending::<()>().await;
        });
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
        let address = listener.local_addr().expect("an address");
        let _server = tokio::spawn(async move {
            let (mut tcp, _) = listener.accept().await.expect("a client");
            let mut request = [0_u8; 1024];
            let read = tcp.read(&mut request).await.expect("a request");
            assert!(read > 0, "a request");
            let body = json!({ "url": url, "token": "metaconnect_t", "expiresAt": AT }).to_string();
            let answer = format!(
                "HTTP/1.1 201 Created\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            tcp.write_all(answer.as_bytes()).await.expect("a write");
            accept_one(listener, KEY.to_owned(), drain).await;
        });
        let provider = MetastreamsProvider::new_with_base_url(KEY, &format!("http://{address}"))
            .expect("provider");

        let started = std::time::Instant::now();
        provider.connect().await.expect("a proxied socket");
        assert!(started.elapsed() >= Duration::from_secs(3), "{:?}", started.elapsed());
    }

    #[tokio::test]
    async fn connect_falls_back_to_the_proxied_route_when_the_direct_socket_fails() {
        let closed = TcpListener::bind("127.0.0.1:0").await.expect("a port");
        let unreachable = format!("ws://{}/v1/stream", closed.local_addr().expect("an address"));
        drop(closed);
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
        let address = listener.local_addr().expect("an address");
        let _server = tokio::spawn(async move {
            // The connect call answers the unreachable URL; the handshake then comes here.
            let (mut tcp, _) = listener.accept().await.expect("a client");
            let mut request = [0_u8; 1024];
            let read = tcp.read(&mut request).await.expect("a request");
            assert!(read > 0, "a request");
            let body = json!({ "url": unreachable, "token": "metaconnect_t", "expiresAt": AT });
            let body = body.to_string();
            let answer = format!(
                "HTTP/1.1 201 Created\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            tcp.write_all(answer.as_bytes()).await.expect("a write");
            accept_one(listener, KEY.to_owned(), drain).await;
        });
        let provider = MetastreamsProvider::new_with_base_url(KEY, &format!("http://{address}"))
            .expect("provider");

        provider.connect().await.expect("a socket on the base URL");
    }

    /// The next text frame, as the client sends it.
    async fn read_json(socket: &mut ServerSocket) -> Value {
        loop {
            if let Message::Text(text) = socket.next().await.expect("a frame").expect("a read") {
                return serde_json::from_str(text.as_str()).expect("a JSON frame");
            }
        }
    }

    async fn read(socket: &mut ServerSocket) -> ClientMessage {
        serde_json::from_value(read_json(socket).await).expect("a client frame")
    }

    async fn write(socket: &mut ServerSocket, message: &ServerMessage) {
        let text = serde_json::to_string(message).expect("a server frame");
        socket.send(Message::text(text)).await.expect("a write");
    }

    /// Acks the next subscribe. Returns the id it assigns and the subscribe as sent.
    async fn ack_subscribe(socket: &mut ServerSocket) -> (SubscriptionId, Value) {
        let frame = read_json(socket).await;
        let subscribe: ClientMessage =
            serde_json::from_value(frame.clone()).expect("a client frame");
        let ClientMessage::Subscribe { channel, id, .. } = subscribe else {
            panic!("expected a subscribe, got {frame}");
        };
        let subscription_id = SubscriptionId::new();
        let ack = ServerMessage::Ack {
            channel,
            subscription_id: Some(subscription_id),
            id,
            status: AckStatus::Success,
            message: "subscribe successful".to_owned(),
        };
        write(socket, &ack).await;
        (subscription_id, frame)
    }

    /// Acks the next subscribe and returns the id it assigns.
    async fn ack(socket: &mut ServerSocket) -> SubscriptionId {
        ack_subscribe(socket).await.0
    }

    async fn update<F: Subscription>(socket: &mut ServerSocket, id: SubscriptionId, data: Value) {
        let channel = F::CHANNEL.into();
        let update = ServerMessage::Update { channel, subscription_id: id, data, timing: None };
        write(socket, &update).await;
    }

    async fn exit<F: Subscription>(socket: &mut ServerSocket, id: SubscriptionId, data: Value) {
        let exit = ServerMessage::Exit { channel: F::CHANNEL.into(), subscription_id: id, data };
        write(socket, &exit).await;
    }

    /// Holds the socket open until the client closes it.
    async fn drain(mut socket: ServerSocket) {
        while let Some(Ok(_)) = socket.next().await {}
    }

    /// One mint's one-minute candles.
    fn candles() -> CandleFilter {
        CandleFilter {
            tokens: Some(vec![MINT.parse::<MultiChainAddress>().expect("a valid mint")]),
            timeframes: vec![Timeframe::OneMin],
            ..Default::default()
        }
    }

    fn candle(open: f64) -> Value {
        json!({
            "chain": "solana", "token": MINT, "pool": null, "timeframe": "1m",
            "time": AT, "open": open, "high": 2.0, "low": 0.5, "close": 0.7, "volume": 10.0,
            "buys": 1, "sells": 0, "liquidityUsd": null
        })
    }

    /// Solana tokens worth at least $1M.
    fn large_caps() -> TokenFilter {
        let floor = "1000000".parse().expect("a decimal");
        TokenFilter {
            chains: vec![SpotChain::Solana],
            market_cap_usd: Some(Range { min: Some(floor), max: None }),
            ..Default::default()
        }
    }

    /// A `spot.tokens` payload for `MINT` with every required field.
    fn token_payload() -> Value {
        let money = json!({ "native": "1", "usd": "150" });
        let window = json!({
            "priceChangePct": "0",
            "volume": money,
            "buyCount": 0,
            "sellCount": 0,
            "buyVolume": money,
            "sellVolume": money,
        });
        json!({
            "chain": "solana",
            "address": MINT,
            "name": "Wrapped SOL",
            "symbol": "SOL",
            "decimals": 9,
            "supply": "1000000000",
            "totalSupply": "1000000000",
            "fdv": money,
            "logo": {
                "small": format!("https://cdn.click.trade/{MINT}_16x16.webp"),
                "medium": format!("https://cdn.click.trade/{MINT}_60x60.webp"),
                "large": format!("https://cdn.click.trade/{MINT}.webp"),
            },
            "creator": WALLET,
            "devFunding": { "status": "unresolved" },
            "createdAt": AT,
            "dexes": ["pumpswap"],
            "price": money,
            "marketCap": money,
            "liquidity": money,
            "ath": { "price": money, "priceAt": AT, "marketCap": money, "marketCapAt": AT },
            "stats": { "5m": window, "30m": window, "1h": window, "6h": window, "24h": window },
            "totals": {
                "volume": money,
                "fees": { "transaction": money, "validator": money, "platform": money },
            },
            "holders": {
                "count": 0,
                "top10Pct": "0",
                "devPct": "0",
                "sniperPct": "0",
                "sniperCount": 0,
                "bundlerPct": "0",
                "bundlerCount": 0,
                "insiderPct": "0",
                "insiderCount": 0,
                "phishingPct": "0",
                "phishingCount": 0,
                "freshWalletPct": "0",
                "freshWalletCount": 0,
                "fomoPct": "0",
                "fomoCount": 0,
                "proTraderPct": "0",
                "proTraderCount": 0,
                "fundedByCexPct": "0",
            },
            "security": { "mintDisabled": true, "transferBlockable": false, "rugPct": "0", "isScam": false },
            "metadata": { "twitterReuseCount": 0 },
            "updatedAt": AT,
        })
    }

    fn mint_exit() -> Value {
        json!({ "chain": "solana", "address": MINT })
    }

    #[tokio::test]
    async fn a_subscription_reads_its_updates_and_skips_an_unreadable_one() -> Result<()> {
        let (provider, _server) = serve(|mut socket| async move {
            let id = ack(&mut socket).await;
            update::<CandleFilter>(&mut socket, id, candle(1.5)).await;
            update::<CandleFilter>(&mut socket, id, json!({ "open": "not a candle" })).await;
            update::<CandleFilter>(&mut socket, id, candle(2.5)).await;
            drain(socket).await;
        })
        .await;

        let connection = provider.connect().await?;
        let mut candles = connection.subscribe(&candles()).await?;

        // `spot.candles` sends no exit, so the pattern needs no `Exit` arm.
        let Event::Update(first) = candles.next().await.expect("an item")?;
        assert!((first.candle.open - 1.5).abs() < f64::EPSILON);
        let unreadable = candles.next().await.expect("an item").expect_err("a bad payload");
        assert!(matches!(
            unreadable,
            MetastreamsError::FrameDecode { channel: "spot.candles", .. }
        ));
        let Event::Update(third) = candles.next().await.expect("an item")?;
        assert!((third.candle.open - 2.5).abs() < f64::EPSILON);
        Ok(())
    }

    #[tokio::test]
    async fn a_full_buffer_ends_only_its_subscription_after_the_frames_it_holds() {
        let (provider, _server) = serve(|mut socket| async move {
            let slow = ack(&mut socket).await;
            let fast = ack(&mut socket).await;
            // One update and its exits fill the buffer; one exit more overflows it.
            update::<TokenFilter>(&mut socket, slow, token_payload()).await;
            for _ in 0..SUBSCRIPTION_BUFFER {
                exit::<TokenFilter>(&mut socket, slow, mint_exit()).await;
            }
            update::<CandleFilter>(&mut socket, fast, candle(1.5)).await;
            let unsubscribe = read(&mut socket).await;
            let expected = ClientMessage::Unsubscribe {
                channel: TokenFilter::CHANNEL.to_owned(),
                subscription_id: Some(slow),
            };
            assert_eq!(unsubscribe, expected);
            update::<CandleFilter>(&mut socket, fast, candle(2.5)).await;
            drain(socket).await;
        })
        .await;

        let connection = provider.connect().await.expect("a socket");
        let mut slow = connection.subscribe(&large_caps()).await.expect("an ack");
        let mut fast = connection.subscribe(&candles()).await.expect("an ack");

        // The socket is in order, so the driver has routed every slow frame by now.
        let Event::Update(first) = fast.next().await.expect("an item").expect("a candle");
        assert!((first.candle.open - 1.5).abs() < f64::EPSILON);
        let held = slow.next().await.expect("an item").expect("a token");
        assert!(matches!(&held, Event::Update(token) if token.card.address == MINT), "{held:?}");
        let exit = Event::Exit(UiTokenExit { chain: SpotChain::Solana, address: MINT.to_owned() });
        for _ in 1..SUBSCRIPTION_BUFFER {
            assert_eq!(slow.next().await.expect("an item").expect("an exit"), exit);
        }
        let end = slow.next().await.expect("an item").expect_err("a lag");
        assert!(matches!(&end, MetastreamsError::Closed(CloseReason::Lagged)), "{end:?}");
        assert!(end.is_transient());
        assert!(slow.next().await.is_none());
        // The server sends this only after it reads the slow subscription's unsubscribe.
        let Event::Update(second) = fast.next().await.expect("an item").expect("a candle");
        assert!((second.candle.open - 2.5).abs() < f64::EPSILON);
    }

    #[tokio::test]
    async fn a_refused_subscribe_is_rejected_with_its_code() {
        let (provider, _server) = serve(|mut socket| async move {
            let ClientMessage::Subscribe { id, .. } = read(&mut socket).await else {
                panic!("expected a subscribe");
            };
            let error = ServerMessage::Error {
                id,
                subscription_id: None,
                error: ErrorDetail {
                    code: ErrorCode::ValidationError,
                    message: "This key holds the most subscriptions it may.".to_owned(),
                    details: None,
                },
            };
            write(&mut socket, &error).await;
            drain(socket).await;
        })
        .await;

        let connection = provider.connect().await.expect("a socket");
        let error = connection.subscribe(&candles()).await.expect_err("a refusal");

        let MetastreamsError::Rejected { channel, error: detail } = &error else {
            panic!("expected a rejection, got {error:?}");
        };
        assert_eq!(*channel, "spot.candles");
        assert_eq!(detail.code, ErrorCode::ValidationError);
        assert!(!error.is_transient());
    }

    #[tokio::test]
    async fn an_error_that_names_a_subscription_ends_only_that_one_with_its_detail() {
        let (provider, _server) = serve(|mut socket| async move {
            let failed = ack(&mut socket).await;
            let live = ack(&mut socket).await;
            update::<CandleFilter>(&mut socket, failed, candle(1.5)).await;
            let error = ServerMessage::Error {
                id: Some("1".to_owned()),
                subscription_id: Some(failed),
                error: ErrorDetail {
                    code: ErrorCode::InternalError,
                    message: "Something went wrong.".to_owned(),
                    details: None,
                },
            };
            write(&mut socket, &error).await;
            update::<CandleFilter>(&mut socket, live, candle(2.5)).await;
            drain(socket).await;
        })
        .await;

        let connection = provider.connect().await.expect("a socket");
        let mut failed = connection.subscribe(&candles()).await.expect("an ack");
        let mut live = connection.subscribe(&candles()).await.expect("an ack");

        let Event::Update(held) = failed.next().await.expect("an item").expect("a candle");
        assert!((held.candle.open - 1.5).abs() < f64::EPSILON);
        let end = failed.next().await.expect("an item").expect_err("a close");
        let MetastreamsError::Closed(CloseReason::Failed(error)) = &end else {
            panic!("expected the server's close, got {end:?}");
        };
        assert_eq!(error.code, ErrorCode::InternalError);
        assert!(end.is_transient());
        assert!(failed.next().await.is_none());
        let Event::Update(next) = live.next().await.expect("an item").expect("a candle");
        assert!((next.candle.open - 2.5).abs() < f64::EPSILON);
    }

    #[tokio::test]
    async fn a_server_close_ends_every_subscription_with_its_reason() {
        let (provider, _server) = serve(|mut socket| async move {
            ack(&mut socket).await;
            ack(&mut socket).await;
            let close = CloseFrame { code: CloseCode::from(4008), reason: "slow consumer".into() };
            socket.close(Some(close)).await.expect("a close");
            drain(socket).await;
        })
        .await;

        let connection = provider.connect().await.expect("a socket");
        let mut first = connection.subscribe(&candles()).await.expect("an ack");
        let mut second = connection.subscribe(&candles()).await.expect("an ack");

        for stream in [&mut first, &mut second] {
            let end = stream.next().await.expect("an item").expect_err("a close");
            assert!(matches!(&end, MetastreamsError::Closed(CloseReason::SlowConsumer)));
            assert!(end.is_transient());
            assert!(stream.next().await.is_none());
        }
        let late = connection.subscribe(&candles()).await.expect_err("a closed socket");
        assert!(matches!(late, MetastreamsError::Closed(CloseReason::SlowConsumer)));
        assert_eq!(connection.closed().await, CloseReason::SlowConsumer);
    }

    // The paused clock jumps ahead of a TCP frame in flight. An in-memory socket wakes its reader at once.
    #[tokio::test(start_paused = true)]
    async fn a_server_that_falls_silent_is_lost_one_idle_timeout_after_its_last_frame() {
        let (client, server) = tokio::io::duplex(1 << 16);
        let mut server = WebSocketStream::from_raw_socket(server, Role::Server, None).await;
        let client = WebSocketStream::from_raw_socket(client, Role::Client, None).await;
        let lull = Duration::from_millis(500);
        tokio::spawn(async move {
            server.next().await.expect("a ping").expect("a read");
            // The last frame lands between two ping ticks.
            tokio::time::sleep(lull).await;
            let pong = serde_json::to_string(&ServerMessage::Pong).expect("a server frame");
            server.send(Message::text(pong)).await.expect("a write");
            while let Some(Ok(_)) = server.next().await {}
        });
        let start = Instant::now();

        let reason = StreamConnection::spawn(client).closed().await;

        assert_eq!(reason, CloseReason::Lost(LostCause::IdleTimeout));
        let lost = start.elapsed();
        let deadline = PING_INTERVAL + lull + IDLE_TIMEOUT;
        assert!(lost >= deadline, "the pong did not move the deadline: {lost:?}");
        // The timer rounds up to its next millisecond. A check on the ping tick waits a tick more.
        assert!(lost < deadline + Duration::from_secs(1), "lost after {lost:?}");
    }

    #[tokio::test]
    async fn a_server_that_answers_each_ping_stays_open_past_the_idle_timeout() {
        let (provider, _server) = serve(|mut socket| async move {
            while let Some(Ok(Message::Text(text))) = socket.next().await {
                if matches!(serde_json::from_str(text.as_str()), Ok(ClientMessage::Ping)) {
                    write(&mut socket, &ServerMessage::Pong).await;
                }
            }
        })
        .await;
        let connection = provider.connect().await.expect("a socket");

        tokio::time::pause();
        let open = timeout(IDLE_TIMEOUT * 3, connection.closed()).await;

        assert!(open.is_err(), "closed with {open:?}");
    }

    #[tokio::test]
    async fn a_subscribe_dropped_after_its_ack_unsubscribes() {
        let (acked, on_ack) = oneshot::channel();
        let (provider, server) = serve(|mut socket| async move {
            let id = ack(&mut socket).await;
            acked.send(()).expect("the test waits");
            let unsubscribe = read(&mut socket).await;
            assert_eq!(
                unsubscribe,
                ClientMessage::Unsubscribe {
                    channel: "spot.candles".to_owned(),
                    subscription_id: Some(id),
                }
            );
        })
        .await;

        let connection = provider.connect().await.expect("a socket");
        let filter = candles();
        let mut subscribe = Box::pin(connection.subscribe(&filter));
        assert!(poll!(&mut subscribe).is_pending(), "the subscribe waits for its ack");
        on_ack.await.expect("an ack");
        // Leave the driver time to hand the ack to a caller that never reads it.
        tokio::time::sleep(Duration::from_millis(50)).await;
        drop(subscribe);

        server.await.expect("the server reads the unsubscribe");
    }

    #[test]
    fn a_refused_handshake_reads_as_the_rest_error_and_a_cut_one_is_transient() {
        let refused = tungstenite::http::Response::builder()
            .status(401)
            .body(Some(
                br#"{"error":{"code":"UNAUTHORIZED","message":"Invalid API key."}}"#.to_vec(),
            ))
            .expect("a response");
        let cases = [
            (tungstenite::Error::Http(Box::new(refused)), Some(ErrorCode::Unauthorized), false),
            (tungstenite::Error::Protocol(ProtocolError::HandshakeIncomplete), None, true),
        ];
        for (raw, code, transient) in cases {
            let error = MetastreamsError::from(raw);
            match code {
                Some(code) => assert!(
                    matches!(&error, MetastreamsError::Api { error: detail, .. } if detail.code == code),
                    "{error:?}"
                ),
                None => assert!(matches!(error, MetastreamsError::WebSocket(_)), "{error:?}"),
            }
            assert_eq!(error.is_transient(), transient, "{error:?}");
        }
    }

    #[test]
    fn throttle_ms_rounds_up_to_a_whole_millisecond() {
        let cases = [
            (Duration::from_millis(250), 250),
            (Duration::from_micros(250_500), 251),
            (Duration::from_micros(1), 1),
        ];
        for (throttle, ms) in cases {
            assert_eq!(throttle_ms(throttle), ms, "{throttle:?}");
        }
    }
}
