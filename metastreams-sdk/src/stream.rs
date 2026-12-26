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

    use tokio::time::Instant;
    use tokio_tungstenite::tungstenite::protocol::Role;

    use crate::constants::{IDLE_TIMEOUT, PING_INTERVAL};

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

    #[tokio::test(start_paused = true)]
    async fn a_server_that_answers_each_ping_stays_open_past_the_idle_timeout() {
        let (client, server) = tokio::io::duplex(1 << 16);
        let mut server = WebSocketStream::from_raw_socket(server, Role::Server, None).await;
        let client = WebSocketStream::from_raw_socket(client, Role::Client, None).await;
        tokio::spawn(async move {
            while let Some(Ok(Message::Text(text))) = server.next().await {
                if matches!(serde_json::from_str(text.as_str()), Ok(ClientMessage::Ping)) {
                    let pong = serde_json::to_string(&ServerMessage::Pong).expect("a frame");
                    server.send(Message::text(pong)).await.expect("a write");
                }
            }
        });
        let connection = StreamConnection::spawn(client);

        let open = tokio::time::timeout(IDLE_TIMEOUT * 3, connection.closed()).await;

        assert!(open.is_err(), "closed with {open:?}");
    }
}
