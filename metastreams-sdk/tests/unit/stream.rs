use std::future::Future;
use std::time::Duration;

use futures::{SinkExt, StreamExt, poll};
use metastreams_sdk::{CloseReason, MetastreamsError, MetastreamsProvider, Result, *};
use metastreams_types::address::MultiChainAddress;
use metastreams_types::candle::Timeframe;
use metastreams_types::chain::SpotChain;
use metastreams_types::error::{ErrorCode, ErrorDetail};
use metastreams_types::filter::{CandleFilter, Range, TokenFilter};
use metastreams_types::stream::{
    AckStatus, ClientMessage, ServerMessage, Subscription, SubscriptionId, UiTokenExit,
};
use reqwest::StatusCode;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::error::ProtocolError;
use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::{self, Message};
use tokio_tungstenite::{WebSocketStream, accept_hdr_async};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const KEY: &str = "meta_test";
const MINT: &str = "So11111111111111111111111111111111111111112";
const WALLET: &str = "9xQeWvG816bUx9EPjHmaT23yvVM2ZWbrrpZb9PusVFin";
const AT: i64 = 1_700_000_000_000;
/// The updates and exits one subscription may hold unread.
const SUBSCRIPTION_BUFFER: usize = 1024;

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
    assert!(matches!(unauthorized, MetastreamsError::Api { status: StatusCode::UNAUTHORIZED, .. }));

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
    let subscribe: ClientMessage = serde_json::from_value(frame.clone()).expect("a client frame");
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
    assert!(matches!(unreadable, MetastreamsError::FrameDecode { channel: "spot.candles", .. }));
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
        .body(Some(br#"{"error":{"code":"UNAUTHORIZED","message":"Invalid API key."}}"#.to_vec()))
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

#[tokio::test]
async fn a_throttle_goes_out_rounded_up_to_a_whole_millisecond() -> Result<()> {
    let cases = [
        (Duration::from_millis(250), 250),
        (Duration::from_micros(250_500), 251),
        (Duration::from_micros(1), 1),
    ];
    let (provider, server) = serve(move |mut socket| async move {
        for (throttle, ms) in cases {
            let (_, subscribe) = ack_subscribe(&mut socket).await;
            assert_eq!(subscribe["throttleMs"], ms, "{throttle:?}");
        }
    })
    .await;

    let connection = provider.connect().await?;
    let mut held = Vec::new();
    for (throttle, _) in cases {
        held.push(connection.subscribe_throttled(&large_caps(), throttle).await?);
    }

    server.await.expect("the server reads each throttle");
    Ok(())
}
