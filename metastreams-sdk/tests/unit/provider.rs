use std::time::Duration;

use metastreams_sdk::{MetastreamsError, *};
use metastreams_types::address::MultiChainAddress;
use metastreams_types::chain::SpotChain;
use metastreams_types::error::ErrorCode;
use metastreams_types::filter::TradeFilter;
use metastreams_types::native_price::NativePricesQuery;
use metastreams_types::order::{
    AmountKind, CreateOrder, OrderAmount, OrderLifecycle, OrderSide, OrderStatus, OrderType,
};
use metastreams_types::strategy::{
    CreateStrategy, StrategiesQuery, StrategyAmount, StrategyStatus,
};
use metastreams_types::time::UnixMilliseconds;
use metastreams_types::trade::{IdentityFeed, TradeSearch, WalletFilter};
use reqwest::StatusCode;
use serde_json::json;
use strum::IntoEnumIterator;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use wiremock::matchers::{body_json, header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

const KEY: &str = "meta_test";
const MINT: &str = "So11111111111111111111111111111111111111112";
const ORDER_ID: &str = "5f0c1b9e-6c0b-5a43-9d6e-2f1f0a7f3c11";
const WALLET: &str = "9xQeWvG816bUx9EPjHmaT23yvVM2ZWbrrpZb9PusVFin";

fn mint() -> MultiChainAddress {
    MINT.parse().expect("a valid mint")
}

fn kol() -> TradeSearch {
    let filter = TradeFilter { identities: vec![IdentityFeed::Kol], ..TradeFilter::default() };
    TradeSearch { filter, ..TradeSearch::default() }
}

fn empty_page() -> serde_json::Value {
    json!({ "trades": [], "nextCursor": null, "hasMore": false })
}

fn order(status: &str) -> serde_json::Value {
    json!({
        "id": ORDER_ID,
        "chain": "solana",
        "walletAddress": WALLET,
        "tokenAddress": MINT,
        "orderType": "limitBuyBelow",
        "side": "buy",
        "amount": { "kind": "absolute", "value": "0.5" },
        "triggerMarketCapUsd": "2000000",
        "schedule": null,
        "slippageBps": 300,
        "targetPriceNative": null,
        "priorityFeeNative": "0.0001",
        "validatorTipNative": "0.001",
        "expiresAt": null,
        "status": status,
        "swaps": [],
        "createdAt": 1_795_000_000_000_u64,
        "updatedAt": 1_795_000_000_000_u64,
    })
}

/// The slugs that a read without chains sends.
fn default_chains() -> Vec<String> {
    let slugs = SpotChain::iter().map(|chain| chain.to_string());
    slugs.filter(|slug| !matches!(slug.as_str(), "monad" | "optimism" | "xlayer")).collect()
}

fn provider(server: &MockServer) -> MetastreamsProvider {
    MetastreamsProvider::new_with_base_url(KEY, &server.uri()).expect("provider")
}

#[tokio::test]
async fn a_token_trades_read_sends_the_key_its_tokens_and_its_flags() {
    let default_chains = default_chains();
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/trades"))
        .and(header("authorization", format!("Bearer {KEY}")))
        .and(body_json(json!({
            "filter": { "chains": default_chains, "tokens": [MINT], "flags": ["bundler", "pro_trader"] },
            "limit": 50,
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(empty_page()))
        .expect(1)
        .mount(&server)
        .await;

    let search = TradeSearch {
        filter: TradeFilter {
            tokens: Some(vec![mint()]),
            flags: vec![WalletFilter::Bundler, WalletFilter::ProTrader],
            ..TradeFilter::default()
        },
        limit: Some(50),
        ..TradeSearch::default()
    };
    let page = provider(&server).trades(&search).await.expect("page");

    assert!(page.trades.is_empty());
    assert!(!page.has_more);
}

#[tokio::test]
async fn an_identity_read_without_chains_leaves_the_switched_chains_out() {
    let default_chains = default_chains();
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/trades"))
        .and(body_json(json!({ "filter": { "chains": default_chains, "identities": ["kol"] } })))
        .respond_with(ResponseTemplate::new(200).set_body_json(empty_page()))
        .expect(1)
        .mount(&server)
        .await;

    provider(&server).trades(&kol()).await.expect("page");
}

#[tokio::test]
async fn the_chain_list_reads_a_block_a_null_and_an_older_answer_and_drops_an_unknown_chain() {
    let evm = |chain: &str| json!({ "chain": chain, "displayName": chain, "evmChainId": 1, "nativeSymbol": "ETH" });
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/chains"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            { "chain": "solana", "displayName": "Solana", "evmChainId": null, "nativeSymbol": "SOL",
              "lastProcessedBlock": 485_948_139, "lastProcessedBlockAt": 1_798_234_340_000_i64 },
            { "chain": "base", "displayName": "Base", "evmChainId": 8453, "nativeSymbol": "ETH",
              "lastProcessedBlock": null, "lastProcessedBlockAt": null },
            evm("ethereum"),
            evm("a_newer_chain"),
        ])))
        .mount(&server)
        .await;

    let chains = provider(&server).chains().await.expect("chains").into_iter();
    let blocks: Vec<_> =
        chains.map(|c| (c.chain, c.last_processed_block, c.last_processed_block_at)).collect();
    assert_eq!(
        blocks,
        [
            (SpotChain::Solana, Some(485_948_139), Some(UnixMilliseconds(1_798_234_340_000))),
            (SpotChain::Base, None, None),
            (SpotChain::Ethereum, None, None),
        ]
    );
}

#[tokio::test]
async fn a_native_prices_read_leaves_the_switched_chains_out_and_reads_a_price() {
    let default_chains = default_chains();
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/native-prices"))
        .and(query_param("chains", default_chains.join(",")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([{
            "chain": "solana",
            "asset": "SOL",
            "price": { "native": "1", "usd": "150.25" },
            "observedAt": 1_790_930_462_000_u64,
        }])))
        .expect(1)
        .mount(&server)
        .await;

    let prices = provider(&server).native_prices(&NativePricesQuery::default()).await;
    let prices = prices.expect("prices");

    assert_eq!(prices.len(), 1);
    assert_eq!(prices[0].chain, SpotChain::Solana);
    assert_eq!(prices[0].price.usd.map(|usd| usd.to_string()).as_deref(), Some("150.25"));
}

#[tokio::test]
async fn an_order_create_sends_its_idempotency_key_and_body() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/orders"))
        .and(header("authorization", format!("Bearer {KEY}")))
        .and(header("x-idempotency-key", "buy-jup-1"))
        .and(body_json(json!({
            "orderType": "limitBuyBelow",
            "chain": "solana",
            "walletAddress": WALLET,
            "tokenAddress": MINT,
            "amount": { "kind": "absolute", "value": "0.5" },
            "triggerMarketCapUsd": "2000000",
            "slippageBps": 300,
        })))
        .respond_with(ResponseTemplate::new(201).set_body_json(order("open")))
        .expect(1)
        .mount(&server)
        .await;

    let create = CreateOrder {
        order_type: OrderType::LimitBuyBelow,
        side: None,
        chain: SpotChain::Solana,
        wallet_address: WALLET.parse().expect("a wallet"),
        token_address: mint(),
        amount: OrderAmount { kind: AmountKind::Absolute, value: "0.5".parse().expect("0.5") },
        trigger_market_cap_usd: Some("2000000".parse().expect("a market cap")),
        schedule: None,
        slippage_bps: 300,
        target_price_native: None,
        priority_fee_native: None,
        validator_tip_native: None,
        expires_at: None,
        cross_chain: None,
        condition: None,
    };
    let order = provider(&server).order_create("buy-jup-1", &create).await.expect("an order");

    assert_eq!(order.id.to_string(), ORDER_ID);
    assert_eq!(order.status, OrderStatus::Open);
}

const STRATEGY_ID: &str = "8c1d2e3f-4a5b-5c6d-9e7f-0a1b2c3d4e5f";

fn condition() -> serde_json::Value {
    json!({ "source": "trades", "tokens": "any", "when": { "field": "walletAddress", "in": [WALLET] } })
}

fn strategy(status: &str) -> serde_json::Value {
    json!({
        "id": STRATEGY_ID,
        "chain": "solana",
        "walletAddress": WALLET,
        "side": "buy",
        "tokenAddress": null,
        "amount": { "kind": "fixed", "native": "0.1" },
        "condition": condition(),
        "repeat": { "per": "token", "totalBudgetNative": "1", "maxPerTokenNative": null },
        "slippageBps": 300,
        "priorityFeeNative": "0",
        "validatorTipNative": "0.001",
        "expiresAt": null,
        "status": status,
        "skips": { "budget": 0, "maxPerToken": 0, "inFlightLimit": 0 },
        "createdAt": 1_795_000_000_000_u64,
        "updatedAt": 1_795_000_000_000_u64,
    })
}

#[tokio::test]
async fn a_strategy_is_placed_with_its_key_read_and_cancelled() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/strategies"))
        .and(header("x-idempotency-key", "copy-1"))
        .and(body_json(json!({
            "chain": "solana",
            "walletAddress": WALLET,
            "side": "buy",
            "amount": { "kind": "fixed", "native": "0.1" },
            "condition": condition(),
            "slippageBps": 300,
        })))
        .respond_with(ResponseTemplate::new(201).set_body_json(strategy("open")))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/strategies"))
        .and(query_param("lifecycle", "open"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "strategies": [strategy("open")], "nextCursor": null, "hasMore": false,
        })))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("DELETE"))
        .and(path(format!("/v1/strategies/{STRATEGY_ID}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(strategy("cancelled")))
        .expect(1)
        .mount(&server)
        .await;

    let create = CreateStrategy {
        chain: SpotChain::Solana,
        wallet_address: WALLET.parse().expect("a wallet"),
        side: OrderSide::Buy,
        token_address: None,
        amount: StrategyAmount::Fixed { native: "0.1".parse().expect("0.1") },
        condition: serde_json::from_value(condition()).expect("a condition"),
        repeat: None,
        slippage_bps: 300,
        priority_fee_native: None,
        validator_tip_native: None,
        expires_at: None,
    };
    let provider = provider(&server);
    let placed = provider.strategy_create("copy-1", &create).await.expect("a strategy");
    assert_eq!(placed.id.to_string(), STRATEGY_ID);
    assert_eq!(placed.status, StrategyStatus::Open);

    let query = StrategiesQuery { lifecycle: Some(OrderLifecycle::Open), ..Default::default() };
    let page = provider.strategies(&query).await.expect("a page");
    assert_eq!(page.strategies.len(), 1);
    assert!(!page.has_more);

    let cancelled = provider.strategy_cancel(placed.id).await.expect("a cancel");
    assert_eq!(cancelled.status, StrategyStatus::Cancelled);
}

#[tokio::test]
async fn a_path_on_the_base_url_is_kept() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/gateway/v1/trades"))
        .respond_with(ResponseTemplate::new(200).set_body_json(empty_page()))
        .expect(1)
        .mount(&server)
        .await;

    let provider =
        MetastreamsProvider::new_with_base_url(KEY, &format!("{}/gateway/", server.uri()))
            .expect("provider");
    provider.trades(&kol()).await.expect("page");
}

#[tokio::test]
async fn a_429_whose_body_breaks_off_still_carries_its_retry_after() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
    let address = listener.local_addr().expect("an address");
    tokio::spawn(async move {
        let (mut tcp, _) = listener.accept().await.expect("a client");
        let mut request = Vec::new();
        while !request.ends_with(b"\r\n\r\n") {
            let mut chunk = [0; 1024];
            let read = tcp.read(&mut chunk).await.expect("a read");
            request.extend_from_slice(&chunk[..read]);
        }
        // The body stops short of its length, and then the connection ends.
        let head =
            "HTTP/1.1 429 Too Many Requests\r\nretry-after: 7\r\ncontent-length: 100\r\n\r\n";
        tcp.write_all(format!("{head}{{\"error\"").as_bytes()).await.expect("a write");
    });
    let provider = MetastreamsProvider::new_with_base_url(KEY, &format!("http://{address}"))
        .expect("provider");

    let error = provider.native_prices(&NativePricesQuery::default()).await.expect_err("limited");

    assert!(
        matches!(
            error,
            MetastreamsError::RateLimited { retry_after: Some(wait), .. } if wait == Duration::from_secs(7)
        ),
        "{error:?}"
    );
}

#[test]
fn debug_never_prints_the_key() {
    let provider = MetastreamsProvider::new("meta_secret").expect("provider");
    assert!(!format!("{provider:?}").contains("meta_secret"));
}

#[test]
fn a_non_http_base_url_is_refused() {
    let error =
        MetastreamsProvider::new_with_base_url(KEY, "ftp://example.com").expect_err("not http");
    assert!(matches!(error, MetastreamsError::UnsupportedScheme(scheme) if scheme == "ftp"));
}

#[tokio::test]
async fn a_failure_body_reads_as_its_envelope_or_keeps_its_body() {
    let envelope =
        br#"{"error":{"code":"VALIDATION_ERROR","message":"Name at least one address."}}"#;
    let cases: [(StatusCode, &[u8], bool); 3] = [
        (StatusCode::BAD_REQUEST, envelope, false),
        (StatusCode::SERVICE_UNAVAILABLE, envelope, true),
        (StatusCode::BAD_GATEWAY, b"<html>Bad Gateway</html>", true),
    ];
    for (status, body, transient) in cases {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v1/native-prices"))
            .respond_with(
                ResponseTemplate::new(status.as_u16())
                    .insert_header("x-request-id", "req-1")
                    .set_body_bytes(body),
            )
            .mount(&server)
            .await;
        let answer = provider(&server).native_prices(&NativePricesQuery::default()).await;
        let error = answer.expect_err("a failure");
        match &error {
            MetastreamsError::Api { status: read, error: detail, request_id } => {
                assert_eq!(*read, status);
                assert_eq!(body, envelope);
                assert_eq!(detail.code, ErrorCode::ValidationError);
                assert_eq!(request_id.as_deref(), Some("req-1"));
            }
            MetastreamsError::Unexpected { status: read, body, request_id } => {
                assert_eq!(*read, status);
                assert!(body.contains("Bad Gateway"), "{body}");
                assert_eq!(request_id.as_deref(), Some("req-1"));
            }
            other => panic!("expected an API or unexpected error, got {other:?}"),
        }
        assert_eq!(error.is_transient(), transient, "{error:?}");
    }
}
