//! Live checks of every REST operation and every stream channel against a real API.
//!
//! They need a key, so they are ignored by default. Run them with
//! `METASTREAMS_API_KEY=... cargo test -p metastreams-sdk --test live -- --ignored`.
//! `METASTREAMS_BASE_URL` points them at another deployment.

use std::time::Duration;

use futures::StreamExt;
use tokio::time::timeout;

use metastreams_sdk::types::address::MultiChainAddress;
use metastreams_sdk::types::balance::WalletBalancesQuery;
use metastreams_sdk::types::candle::{CandleSeriesQuery, Timeframe};
use metastreams_sdk::types::chain::SpotChain;
use metastreams_sdk::types::discovery::{SpotPulseColumnConfig, SpotPulseSubscriptionConfig};
use metastreams_sdk::types::error::ErrorCode;
use metastreams_sdk::types::fast_swap::FastSwapsFilter;
use metastreams_sdk::types::filter::{CandleFilter, TokenFilter, TradeFilter, TransferFilter};
use metastreams_sdk::types::launchpad::{LaunchpadPeriod, LaunchpadsQuery};
use metastreams_sdk::types::native_price::NativePricesQuery;
use metastreams_sdk::types::order::{
    AmountKind, CreateOrder, CrossChainInput, OrderAmount, OrderType, OrdersQuery,
};
use metastreams_sdk::types::portfolio::{PortfolioInclude, PortfolioQuery};
use metastreams_sdk::types::position::PositionsQuery;
use metastreams_sdk::types::rwa::RwaQuery;
use metastreams_sdk::types::search::AssetSearchQuery;
use metastreams_sdk::types::session::CreateSessionTokenRequest;
use metastreams_sdk::types::strategy::StrategiesQuery;
use metastreams_sdk::types::stream::{
    NativePricesFilter, SpotHoldersFilter, SpotOrdersFilter, SpotPositionsFilter, Subscription,
    WalletBalancesFilter,
};
use metastreams_sdk::types::thesis::TokenThesesQuery;
use metastreams_sdk::types::token::TokensQuery;
use metastreams_sdk::types::token::holders::HolderSeriesQuery;
use metastreams_sdk::types::token::traders::{TraderSeriesQuery, TraderWindow};
use metastreams_sdk::types::trade::{IdentityFeed, TradeSearch};
use metastreams_sdk::types::trending::SpotTrendingFilter;
use metastreams_sdk::types::x::XPostsFilter;
use metastreams_sdk::types::x::XQuery;
use metastreams_sdk::{
    CandleOptions, Event, MetastreamsError, MetastreamsProvider, StreamConnection,
    SubscriptionStream, TrendingWindow,
};

/// How long a busy channel may stay silent before the check fails.
const FIRST_UPDATE: Duration = Duration::from_secs(30);

/// A token and a wallet that trades it, both live.
struct Sample {
    token: MultiChainAddress,
    wallet: MultiChainAddress,
}

fn provider() -> MetastreamsProvider {
    let key = std::env::var("METASTREAMS_API_KEY").expect("METASTREAMS_API_KEY is set");
    match std::env::var("METASTREAMS_BASE_URL") {
        Ok(base) => MetastreamsProvider::new_with_base_url(key, &base).expect("provider"),
        Err(_) => MetastreamsProvider::new(key).expect("provider"),
    }
}

/// The top Solana trending token, and the trader of its latest trade.
async fn sample(provider: &MetastreamsProvider) -> Sample {
    let request = SpotTrendingFilter {
        chains: vec![SpotChain::Solana],
        window: TrendingWindow::OneHour,
        limit: Some(5),
        filters: None,
        exclude_wash: None,
    };
    let board = provider.trending_board(&request).await.expect("trending board");
    let top = board.first().expect("a trending token");
    let token: MultiChainAddress = top.address.to_string().parse().expect("a token address");
    let search = TradeSearch {
        filter: TradeFilter {
            tokens: Some(vec![token.clone()]),
            chains: vec![SpotChain::Solana],
            ..TradeFilter::default()
        },
        limit: Some(1),
        ..TradeSearch::default()
    };
    let trades = provider.trades(&search).await.expect("token trades");
    let trade = trades.trades.first().expect("a trade on the top trending token");
    let wallet = trade.trader.parse().expect("a trader address");
    Sample { token, wallet }
}

/// The first update a subscription sends, decoded.
async fn first_update<F: Subscription>(mut stream: SubscriptionStream<F>) -> F::Update
where
    F::Update: std::fmt::Debug,
    F::Exit: std::fmt::Debug,
{
    loop {
        let item = timeout(FIRST_UPDATE, stream.next())
            .await
            .unwrap_or_else(|_| panic!("{} sent nothing in {FIRST_UPDATE:?}", F::CHANNEL))
            .unwrap_or_else(|| panic!("{} ended", F::CHANNEL));
        match item.unwrap_or_else(|error| panic!("{}: {error}", F::CHANNEL)) {
            Event::Update(update) => return update,
            Event::Exit(_) => continue,
        }
    }
}

/// Reads for `quiet`, failing on any frame the SDK cannot decode.
async fn no_unreadable_frame<F: Subscription>(mut stream: SubscriptionStream<F>, quiet: Duration) {
    let _ = timeout(quiet, async {
        while let Some(item) = stream.next().await {
            if let Err(error @ MetastreamsError::FrameDecode { .. }) = item {
                panic!("{}: {error}", F::CHANNEL);
            }
        }
    })
    .await;
}

async fn connect(provider: &MetastreamsProvider) -> StreamConnection {
    provider.connect().await.expect("the stream connects")
}

#[tokio::test]
#[ignore = "needs METASTREAMS_API_KEY"]
async fn every_token_read_answers() {
    let provider = provider();
    let Sample { token, .. } = sample(&provider).await;
    let chain = SpotChain::Solana;

    let solana = Some(vec![chain]);

    let query = TokensQuery::on(chain, vec![token.clone()]);
    provider
        .tokens(&TokensQuery { exclude_wash: Some(true), ..query.clone() })
        .await
        .expect("tokens");
    let tokens = provider.tokens(&query).await.expect("tokens");
    assert_eq!(tokens.len(), 1, "one token per chain in scope");
    assert_eq!(tokens[0].card.address.to_string(), token.to_string());
    let day = &tokens[0].card.stats.h24;
    if let (Some(high), Some(low)) = (&day.high_price, &day.low_price) {
        assert!(high.native.0 >= low.native.0, "the window's high is below its low");
    }

    let query = CandleSeriesQuery {
        tokens: vec![token.clone()],
        chains: solana.clone(),
        timeframe: Some(Timeframe::OneMin),
        metric: None,
        denomination: None,
        from: None,
        to: None,
        count_back: None,
        pool: None,
        cursor: None,
    };
    let series = provider.ohlcv(&query).await.expect("ohlcv");
    assert!(series.iter().any(|series| !series.candles.is_empty()), "no candles");
    let traded = series.iter().flat_map(|series| &series.candles).any(|c| c.buys + c.sells > 0);
    assert!(traded, "no candle counts a trade");
    let split = series.iter().flat_map(|series| &series.candles);
    for candle in split {
        let sides = (candle.buy_volume.is_some(), candle.sell_volume.is_some());
        assert!(sides.0 == sides.1, "a candle's side volumes are null together");
    }

    let search = TradeSearch {
        filter: TradeFilter {
            tokens: Some(vec![token.clone()]),
            chains: vec![chain],
            ..TradeFilter::default()
        },
        limit: Some(5),
        ..TradeSearch::default()
    };
    let trades = provider.trades(&search).await.expect("trades");
    assert!(!trades.trades.is_empty(), "no trades");

    let query = HolderSeriesQuery {
        tokens: vec![token.clone()],
        chains: solana.clone(),
        limit: Some(5),
        flags: None,
        period: None,
        cursor: None,
    };
    let holders = provider.holders(&query).await.expect("holders");
    assert!(holders.iter().any(|series| !series.holders.is_empty()), "no holders");

    let query = TraderSeriesQuery {
        tokens: vec![token.clone()],
        chains: solana,
        window: TraderWindow::OneDay,
        limit: Some(5),
        cursor: None,
    };
    let traders = provider.traders(&query).await.expect("traders");
    assert!(traders.iter().all(|series| series.chain == chain), "a series off the scope");

    let query =
        AssetSearchQuery { exclude_wash: Some(true), ..AssetSearchQuery::new(token.to_string()) };
    let hits = provider.asset_search(&query).await.expect("search");
    assert!(!hits.is_empty(), "no hit for a pasted token address");

    // Theses are enabled per organization; for a key without the feature, the route is not found.
    let query = TokenThesesQuery { limit: Some(5), ..TokenThesesQuery::default() };
    match provider.token_theses(chain, &token, &query).await {
        Ok(_) => {}
        Err(MetastreamsError::Api { error, .. }) if error.code == ErrorCode::NotFound => {
            eprintln!("theses are not enabled for this key's organization; skipped");
        }
        Err(error) => panic!("theses: {error}"),
    }
}

#[tokio::test]
#[ignore = "needs METASTREAMS_API_KEY"]
async fn every_wallet_and_board_read_answers() {
    let provider = provider();
    let Sample { wallet, .. } = sample(&provider).await;

    for identity in [IdentityFeed::Kol, IdentityFeed::Fomo] {
        let filter = TradeFilter { identities: vec![identity], ..TradeFilter::default() };
        let search = TradeSearch { filter, limit: Some(5), ..TradeSearch::default() };
        provider.trades(&search).await.expect("identity trades");
    }

    let query = WalletBalancesQuery { wallets: vec![wallet.clone()], chains: None };
    provider.wallet_balances(&query).await.expect("balances");

    let query = PortfolioQuery {
        wallets: vec![wallet.clone()],
        chains: None,
        include: Some(vec![PortfolioInclude::Stats, PortfolioInclude::Trading]),
        hide_low_liquidity: false,
    };
    let portfolio = provider.wallet_portfolio(&query).await.expect("portfolio");
    assert!(portfolio.stats.is_some(), "no portfolio stats");
    assert!(portfolio.trading.is_some(), "no portfolio trading");

    let query = PositionsQuery::wallets(vec![wallet]);
    provider.positions(&query).await.expect("positions");

    let prices = provider.native_prices(&NativePricesQuery::default()).await.expect("prices");
    assert!(!prices.is_empty(), "no native prices");

    let chains = provider.chains().await.expect("chains");
    let solana = chains.iter().find(|c| c.chain == SpotChain::Solana).expect("Solana is served");
    let block = (solana.last_processed_block.is_some(), solana.last_processed_block_at.is_some());
    assert!(block.0 == block.1, "a chain's newest block and its time are null together");

    let query = LaunchpadsQuery { chains: None, period: LaunchpadPeriod::OneDay };
    let launchpads = provider.launchpads(&query).await.expect("launchpads");
    assert!(!launchpads.launchpads.is_empty(), "no launchpads");

    let rwa = provider.rwa(&RwaQuery { limit: Some(5), ..RwaQuery::default() }).await.expect("rwa");
    assert!(!rwa.underlyings.is_empty(), "no real-world assets");

    let authors = Some(vec!["elonmusk".parse().expect("a handle")]);
    provider.x_posts(&XQuery { authors, limit: Some(5), ..XQuery::default() }).await.expect("x");

    let column = Some(SpotPulseColumnConfig { limit: Some(5), ..Default::default() });
    let request = SpotPulseSubscriptionConfig {
        chains: vec![SpotChain::Solana],
        new_pairs: column.clone(),
        graduating: column.clone(),
        graduated: column,
        exclude_wash: Some(true),
    };
    let board = provider.discovery_board(&request).await.expect("discovery");
    assert!(!board.is_empty(), "no discovery columns");

    for window in [TrendingWindow::OneMinute, TrendingWindow::OneHour] {
        let request = SpotTrendingFilter {
            chains: vec![SpotChain::Solana],
            window,
            limit: Some(5),
            filters: None,
            exclude_wash: Some(true),
        };
        let board = provider.trending_board(&request).await.expect("trending");
        assert!(!board.is_empty(), "an empty {window:?} board");
    }

    let request = CreateSessionTokenRequest {
        origins: vec!["https://qa.example.com".to_owned()],
        ttl_seconds: Some(60),
        ..CreateSessionTokenRequest::default()
    };
    let minted = provider.session_token_create(&request).await.expect("a session token");
    assert!(!minted.token.is_empty());

    // Orders and the signer need a trading key; for any other key, every order path is not found.
    match provider.orders(&OrdersQuery { limit: Some(5), ..OrdersQuery::default() }).await {
        Ok(_) => {
            provider.signer_settings().await.expect("signer settings");
            let query = StrategiesQuery { limit: Some(5), ..StrategiesQuery::default() };
            provider.strategies(&query).await.expect("strategies");
            cross_chain_quote(&provider).await;
        }
        Err(MetastreamsError::Api { error, .. }) if error.code == ErrorCode::NotFound => {
            eprintln!("this key cannot trade; the order, strategy and signer reads are skipped");
        }
        Err(error) => panic!("orders: {error}"),
    }
}

/// Quotes a BSC to Solana swap, which places nothing. A deployment whose treasuries cannot serve
/// it answers one of the cross-chain codes.
async fn cross_chain_quote(provider: &MetastreamsProvider) {
    let address = |text: &str| text.parse::<MultiChainAddress>().expect("an address");
    let request = CreateOrder {
        order_type: OrderType::CrossChainSwap,
        side: None,
        chain: SpotChain::Bsc,
        wallet_address: address("0x9f2c4b0e1d7a3c5e8b6f0a1d2c3e4f5a6b7c8d9e"),
        token_address: address("0x55d398326f99059ff775485246999027b3197955"),
        amount: OrderAmount { kind: AmountKind::Tokens, value: "100".parse().expect("a decimal") },
        trigger_market_cap_usd: None,
        schedule: None,
        slippage_bps: 100,
        target_price_native: None,
        priority_fee_native: None,
        validator_tip_native: None,
        expires_at: None,
        cross_chain: Some(CrossChainInput {
            destination_chain: SpotChain::Solana,
            destination_token_address: address("So11111111111111111111111111111111111111112"),
            recipient_address: address("9xQeWvG816bUx9EPjHmaT23yvVM2ZWbrrpZb9PusVFin"),
            min_out: None,
        }),
        condition: None,
    };
    match provider.order_quote(&request).await {
        Ok(quote) => {
            assert_eq!(
                (quote.deposit.chain, quote.release.chain),
                (SpotChain::Bsc, SpotChain::Solana)
            );
        }
        Err(MetastreamsError::Api { error, .. })
            if matches!(
                error.code,
                ErrorCode::NoRoute
                    | ErrorCode::OrderTooSmall
                    | ErrorCode::OrderOverLimit
                    | ErrorCode::CrossChainUnsupported
                    | ErrorCode::CrossChainUnavailable
                    | ErrorCode::TreasuryInsufficient
            ) =>
        {
            eprintln!("the quote is refused with {:?}", error.code);
        }
        Err(error) => panic!("order quote: {error}"),
    }
}

#[tokio::test]
#[ignore = "needs METASTREAMS_API_KEY"]
async fn every_busy_channel_sends_a_readable_update() {
    let provider = provider();
    let Sample { token, .. } = sample(&provider).await;
    let stream = connect(&provider).await;
    let solana = vec![SpotChain::Solana];

    let trades = TradeFilter { chains: solana.clone(), ..TradeFilter::default() };
    first_update(stream.subscribe(&trades).await.expect("spot.trades")).await;
    let throttled = stream.subscribe_throttled(&trades, Duration::from_millis(500)).await;
    first_update(throttled.expect("throttled spot.trades")).await;

    let transfers = TransferFilter { chains: solana.clone(), ..TransferFilter::default() };
    first_update(stream.subscribe(&transfers).await.expect("spot.transfers")).await;

    let tokens = TokenFilter { tokens: Some(vec![token.clone()]), ..TokenFilter::default() };
    first_update(stream.subscribe(&tokens).await.expect("spot.tokens")).await;

    let candles = CandleFilter {
        tokens: Some(vec![token.clone()]),
        timeframes: vec![Timeframe::OneSec],
        ..CandleFilter::default()
    };
    let opened = stream.subscribe_candles(&candles, CandleOptions::default()).await;
    first_update(opened.expect("spot.candles")).await;

    let holders =
        SpotHoldersFilter { chain: SpotChain::Solana, token, flags: vec![], period: None };
    first_update(stream.subscribe(&holders).await.expect("spot.holders")).await;

    let swaps = FastSwapsFilter { chains: solana.clone(), ..FastSwapsFilter::default() };
    first_update(stream.subscribe(&swaps).await.expect("spot.swaps")).await;

    let prices = NativePricesFilter::default();
    first_update(stream.subscribe(&prices).await.expect("chain.nativePrices")).await;

    let trending = SpotTrendingFilter {
        chains: solana.clone(),
        window: TrendingWindow::OneHour,
        limit: Some(5),
        filters: None,
        exclude_wash: None,
    };
    first_update(stream.subscribe(&trending).await.expect("spot.trending")).await;

    let column = Some(SpotPulseColumnConfig { limit: Some(5), ..Default::default() });
    let discovery = SpotPulseSubscriptionConfig {
        chains: solana,
        new_pairs: column,
        ..SpotPulseSubscriptionConfig::default()
    };
    first_update(stream.subscribe(&discovery).await.expect("spot.discovery")).await;

    stream.close().await;
}

#[tokio::test]
#[ignore = "needs METASTREAMS_API_KEY"]
async fn every_quiet_channel_subscribes_and_reads_cleanly() {
    let provider = provider();
    let Sample { wallet, .. } = sample(&provider).await;
    let stream = connect(&provider).await;
    let quiet = Duration::from_secs(10);

    let balances = WalletBalancesFilter { chain: SpotChain::Solana, wallets: vec![wallet.clone()] };
    let opened = stream.subscribe(&balances).await.expect("wallet.balances");
    no_unreadable_frame(opened, quiet).await;

    let positions = SpotPositionsFilter { chain: SpotChain::Solana, wallets: vec![wallet] };
    let opened = stream.subscribe(&positions).await.expect("spot.positions");
    no_unreadable_frame(opened, quiet).await;

    // `spot.orders` needs a trading key, like every order path.
    match stream.subscribe(&SpotOrdersFilter::default()).await {
        Ok(opened) => no_unreadable_frame(opened, quiet).await,
        Err(MetastreamsError::Rejected { error, .. }) if error.code == ErrorCode::NotFound => {
            eprintln!("this key cannot trade; spot.orders is skipped");
        }
        Err(error) => panic!("spot.orders: {error}"),
    }

    // `x.posts` sends a post only when a tracked account posts, so it may stay quiet.
    let opened = stream.subscribe(&XPostsFilter::default()).await.expect("x.posts");
    no_unreadable_frame(opened, quiet).await;

    stream.close().await;
}
