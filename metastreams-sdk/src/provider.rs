//! [`MetastreamsProvider`]: one method per `/v1` operation, and the `/v1/stream` socket; each sends the bearer key.

use std::sync::Arc;
use std::time::Duration;
use std::{fmt, io};

use reqwest::{Client, RequestBuilder, StatusCode};
use rustls::crypto::aws_lc_rs;
use rustls::{ClientConfig, RootCertStore};
use serde::de::DeserializeOwned;
use strum::IntoEnumIterator;
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::http::header::AUTHORIZATION;
use tokio_tungstenite::{
    Connector, MaybeTlsStream, WebSocketStream, connect_async_tls_with_config, tungstenite,
};
use tracing::instrument;
use url::Url;
use uuid::Uuid;

use metastreams_types::address::MultiChainAddress;
use metastreams_types::balance::{UiWalletBalances, WalletBalancesQuery};
use metastreams_types::candle::{CandleSeriesQuery, UiCandleSeries};
use metastreams_types::chain::SpotChain;
use metastreams_types::connect::UiStreamConnection;
use metastreams_types::discovery::{SpotPulseSubscriptionConfig, UiSpotPulseUpdate};
use metastreams_types::launchpad::{LaunchpadsQuery, UiLaunchpads};
use metastreams_types::native_price::{NativePricesQuery, UiNativePrice};
use metastreams_types::order::{CreateOrder, CrossChainQuote, Order, OrderList, OrdersQuery};
use metastreams_types::portfolio::{PortfolioQuery, UiPortfolioResponse};
use metastreams_types::position::{PositionsQuery, UiSpotPositions};
use metastreams_types::rwa::{RwaQuery, UiRwaPage};
use metastreams_types::search::{AssetSearchQuery, UiAssetSearchHit};
use metastreams_types::session::{CreateSessionTokenRequest, UiSessionToken};
use metastreams_types::signer::{SetSigner, SignerSettings};
use metastreams_types::thesis::{TokenThesesQuery, UiTokenTheses};
use metastreams_types::token::holders::{HolderSeriesQuery, UiHolderSeries};
use metastreams_types::token::{TokensQuery, UiSpotToken};
use metastreams_types::trade::{TradeSearch, UiSpotTrades};
use metastreams_types::trending::{SpotTrendingFilter, UiSpotTrendingDelta};
use metastreams_types::x::{UiXPosts, XQuery};

use crate::constants::{
    BASE_URL, CONNECT_TIMEOUT, DIRECT_CONNECT_TIMEOUT, IDEMPOTENCY_KEY_HEADER, REQUEST_TIMEOUT,
};
use crate::error::{MetastreamsError, Result, request_id};
use crate::signer::SignerConnection;
use crate::stream::StreamConnection;

/// The path a stream socket takes. The frames, limits and billing are the same on both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum StreamRoute {
    /// The server's direct stream, after a free connect call. No proxy sits between.
    /// It falls back to [`Proxied`](Self::Proxied) when the server has no direct stream or the
    /// connect call fails. It also falls back when the direct handshake fails or takes over
    /// 3 seconds.
    /// A `401`, `402` or `429` on the connect call returns at once, because every route refuses it.
    Direct,
    /// `/v1/stream` on the base URL, through the proxy in front of the API, with no connect call.
    Proxied,
}

/// Typed client for the Metastreams API. Each call sends one request and never retries.
#[derive(Clone)]
pub struct MetastreamsProvider {
    client: Client,
    /// The stream socket's TLS setup.
    tls: Arc<ClientConfig>,
    base: Url,
    api_key: String,
}

impl MetastreamsProvider {
    /// Provider against the production API.
    ///
    /// # Errors
    /// Fails when the HTTP client cannot start its TLS backend.
    pub fn new(api_key: impl Into<String>) -> Result<Self> {
        Self::new_with_base_url(api_key, BASE_URL)
    }

    /// Provider against another origin, such as staging or a test server; paths append under its path.
    ///
    /// # Errors
    /// Fails when `base_url` is not an `http` or `https` URL, or the HTTP client cannot start.
    pub fn new_with_base_url(api_key: impl Into<String>, base_url: &str) -> Result<Self> {
        let base = Url::parse(base_url)?;
        if !matches!(base.scheme(), "http" | "https") {
            return Err(MetastreamsError::UnsupportedScheme(base.scheme().to_owned()));
        }
        let client =
            Client::builder().timeout(REQUEST_TIMEOUT).connect_timeout(CONNECT_TIMEOUT).build()?;
        Ok(Self { client, tls: tls_config(), base, api_key: api_key.into() })
    }

    /// Opens one stream socket on [`StreamRoute::Direct`]; each [`StreamConnection::subscribe`]
    /// shares it.
    ///
    /// # Errors
    /// As [`connect_via`](Self::connect_via).
    pub async fn connect(&self) -> Result<StreamConnection> {
        self.connect_via(StreamRoute::Direct).await
    }

    /// Opens one stream socket on `route`; each [`StreamConnection::subscribe`] shares it.
    ///
    /// # Errors
    /// A refused connect call or handshake reads as a refused REST call. A bad key is `Api` with
    /// `UNAUTHORIZED`; a key at its socket limit is `RateLimited`.
    #[instrument(skip(self))]
    pub async fn connect_via(&self, route: StreamRoute) -> Result<StreamConnection> {
        match route {
            StreamRoute::Direct => self.connect_direct_or_proxied().await,
            StreamRoute::Proxied => self.connect_proxied().await,
        }
    }

    async fn connect_direct_or_proxied(&self) -> Result<StreamConnection> {
        let request = self.client.post(self.url("v1/stream/connect"));
        let direct: UiStreamConnection = match self.send(request).await {
            Ok(direct) => direct,
            Err(error) if refuses_every_path(&error) => return Err(error),
            Err(error) => {
                tracing::debug!(%error, "no direct stream; opening the proxied stream");
                return self.connect_proxied().await;
            }
        };
        match self.connect_direct(&direct).await {
            Ok(connection) => Ok(connection),
            Err(error) => {
                tracing::warn!(%error, url = %direct.url, "the direct stream failed to open");
                self.connect_proxied().await
            }
        }
    }

    async fn connect_direct(&self, direct: &UiStreamConnection) -> Result<StreamConnection> {
        let url = Url::parse(&direct.url)?;
        // A token in clear text opens sockets for whoever reads it.
        match (url.scheme(), self.base.scheme()) {
            ("wss", _) | ("ws", "http") => {}
            (scheme, _) => return Err(MetastreamsError::UnsupportedScheme(scheme.to_owned())),
        }

        let socket = self.open(&url, &direct.token, DIRECT_CONNECT_TIMEOUT).await?;
        Ok(StreamConnection::spawn(socket))
    }

    async fn connect_proxied(&self) -> Result<StreamConnection> {
        let socket =
            self.open(&self.socket_url("v1/stream"), &self.api_key, CONNECT_TIMEOUT).await?;
        Ok(StreamConnection::spawn(socket))
    }

    /// Opens a signer socket, `WS /v1/signer/stream`, with this provider's trading key. It receives
    /// the sign requests while the organization has no callback URL set.
    ///
    /// # Errors
    /// A refused handshake reads as a refused REST call. A key that cannot trade is `Api` with
    /// `NOT_FOUND`, as on every order path. A key at its signer socket cap is `RateLimited`. A
    /// server on standby answers `Api` with `SERVICE_UNAVAILABLE`.
    #[instrument(skip(self))]
    pub async fn connect_signer(&self) -> Result<SignerConnection> {
        let url = self.socket_url("v1/signer/stream");
        let socket = self.open(&url, &self.api_key, CONNECT_TIMEOUT).await?;
        Ok(SignerConnection::spawn(socket))
    }

    /// `path` on the base URL, as a `ws` or `wss` URL.
    fn socket_url(&self, path: &str) -> Url {
        let mut url = self.url(path);
        let scheme = if url.scheme() == "https" { "wss" } else { "ws" };
        url.set_scheme(scheme).expect("http(s) and ws(s) are interchangeable special schemes");
        url
    }

    /// Opens a socket at `url`, presenting `credential` as its bearer, within `deadline`.
    async fn open(
        &self,
        url: &Url,
        credential: &str,
        deadline: Duration,
    ) -> Result<WebSocketStream<MaybeTlsStream<TcpStream>>> {
        let mut request = url.as_str().into_client_request()?;
        let mut bearer = HeaderValue::from_str(&format!("Bearer {credential}"))
            .map_err(|_| MetastreamsError::InvalidKey)?;
        bearer.set_sensitive(true);
        request.headers_mut().insert(AUTHORIZATION, bearer);

        let connector = Connector::Rustls(Arc::clone(&self.tls));
        let handshake = connect_async_tls_with_config(request, None, true, Some(connector));
        let (socket, _) = timeout(deadline, handshake).await.map_err(|_| {
            tungstenite::Error::Io(io::Error::new(io::ErrorKind::TimedOut, "stream handshake"))
        })??;
        Ok(socket)
    }

    /// Each named token on each chain in scope, `GET /v1/tokens`.
    #[instrument(skip(self))]
    pub async fn tokens(&self, query: &TokensQuery) -> Result<Vec<UiSpotToken>> {
        let query = TokensQuery { chains: known_chains(&query.chains), ..query.clone() };
        self.send(self.client.get(self.url("v1/tokens")).query(&query)).await
    }

    /// Each named token's candles, oldest first, `GET /v1/ohlcv`.
    #[instrument(skip(self))]
    pub async fn ohlcv(&self, query: &CandleSeriesQuery) -> Result<Vec<UiCandleSeries>> {
        let query = CandleSeriesQuery { chains: known_chains(&query.chains), ..query.clone() };
        self.send(self.client.get(self.url("v1/ohlcv")).query(&query)).await
    }

    /// One page of the trades that a `spot.trades` filter keeps, in time order or ranked.
    /// It calls `POST /v1/trades`.
    #[instrument(skip(self))]
    pub async fn trades(&self, search: &TradeSearch) -> Result<UiSpotTrades> {
        let mut search = search.clone();
        if search.filter.chains.is_empty() {
            search.filter.chains = SpotChain::iter().collect();
        }
        self.send(self.client.post(self.url("v1/trades")).json(&search)).await
    }

    /// Each named token's current holders, largest balance first, `GET /v1/holders`.
    #[instrument(skip(self))]
    pub async fn holders(&self, query: &HolderSeriesQuery) -> Result<Vec<UiHolderSeries>> {
        let query = HolderSeriesQuery { chains: known_chains(&query.chains), ..query.clone() };
        self.send(self.client.get(self.url("v1/holders")).query(&query)).await
    }

    /// One page of a token's theses, `GET /v1/tokens/{chain}/{address}/theses`.
    #[instrument(skip(self))]
    pub async fn token_theses(
        &self,
        chain: SpotChain,
        address: &MultiChainAddress,
        query: &TokenThesesQuery,
    ) -> Result<UiTokenTheses> {
        let url = self.url(&format!("v1/tokens/{chain}/{address}/theses"));
        self.send(self.client.get(url).query(query)).await
    }

    /// The latest balance of each named wallet, per chain and asset, `GET /v1/balances`.
    #[instrument(skip(self))]
    pub async fn wallet_balances(&self, query: &WalletBalancesQuery) -> Result<UiWalletBalances> {
        let query = WalletBalancesQuery { chains: known_chains(&query.chains), ..query.clone() };
        self.send(self.client.get(self.url("v1/balances")).query(&query)).await
    }

    /// The summed spot holdings of the named wallets, `GET /v1/portfolio`.
    #[instrument(skip(self))]
    pub async fn wallet_portfolio(&self, query: &PortfolioQuery) -> Result<UiPortfolioResponse> {
        let query = PortfolioQuery { chains: known_chains(&query.chains), ..query.clone() };
        self.send(self.client.get(self.url("v1/portfolio")).query(&query)).await
    }

    /// The newest USD price of each chain's gas asset, `GET /v1/native-prices`.
    #[instrument(skip(self))]
    pub async fn native_prices(&self, query: &NativePricesQuery) -> Result<Vec<UiNativePrice>> {
        let query = NativePricesQuery { chains: known_chains(&query.chains) };
        self.send(self.client.get(self.url("v1/native-prices")).query(&query)).await
    }

    /// One page of the named wallets' positions, `GET /v1/positions`.
    #[instrument(skip(self))]
    pub async fn positions(&self, query: &PositionsQuery) -> Result<UiSpotPositions> {
        let query = PositionsQuery { chains: known_chains(&query.chains), ..query.clone() };
        self.send(self.client.get(self.url("v1/positions")).query(&query)).await
    }

    /// Assets matching a text query, `GET /v1/search`.
    #[instrument(skip(self))]
    pub async fn asset_search(&self, query: &AssetSearchQuery) -> Result<Vec<UiAssetSearchHit>> {
        // The server unions `chain` and `chains`, so a `chain` scope goes out with no `chains`.
        let chains =
            if query.chain.is_some() { query.chains.clone() } else { known_chains(&query.chains) };
        let query = AssetSearchQuery { chains, ..query.clone() };
        self.send(self.client.get(self.url("v1/search")).query(&query)).await
    }

    /// Launches, graduations and USD volume per launchpad over one window, `GET /v1/launchpads`.
    #[instrument(skip(self))]
    pub async fn launchpads(&self, query: &LaunchpadsQuery) -> Result<UiLaunchpads> {
        let query = LaunchpadsQuery { chains: known_chains(&query.chains), ..query.clone() };
        self.send(self.client.get(self.url("v1/launchpads")).query(&query)).await
    }

    /// One page of real-world assets with the tokens and perps markets that track each, `GET /v1/rwa`.
    #[instrument(skip(self))]
    pub async fn rwa(&self, query: &RwaQuery) -> Result<UiRwaPage> {
        let query = RwaQuery { chains: known_chains(&query.chains), ..query.clone() };
        self.send(self.client.get(self.url("v1/rwa")).query(&query)).await
    }

    /// One page of the named X accounts' posts, newest first, `GET /v1/x`.
    #[instrument(skip(self))]
    pub async fn x_posts(&self, query: &XQuery) -> Result<UiXPosts> {
        self.send(self.client.get(self.url("v1/x")).query(query)).await
    }

    /// The requested discovery columns, each ranked over every requested chain,
    /// `POST /v1/discovery`.
    #[instrument(skip(self))]
    pub async fn discovery_board(
        &self,
        request: &SpotPulseSubscriptionConfig,
    ) -> Result<Vec<UiSpotPulseUpdate>> {
        self.send(self.client.post(self.url("v1/discovery")).json(request)).await
    }

    /// The tokens ranked by trending score over every requested chain, `POST /v1/trending`.
    #[instrument(skip(self))]
    pub async fn trending_board(
        &self,
        request: &SpotTrendingFilter,
    ) -> Result<Vec<UiSpotTrendingDelta>> {
        self.send(self.client.post(self.url("v1/trending")).json(request)).await
    }

    /// A session token for one browser or app user, `POST /v1/session-tokens`.
    ///
    /// A deployment that seals no tokens answers `Api` with `NOT_FOUND`. A session token
    /// presented as this provider's key answers `Api` with `FORBIDDEN`.
    #[instrument(skip(self))]
    pub async fn session_token_create(
        &self,
        request: &CreateSessionTokenRequest,
    ) -> Result<UiSessionToken> {
        self.send(self.client.post(self.url("v1/session-tokens")).json(request)).await
    }

    /// Places an order, `POST /v1/orders`. `idempotency_key` identifies this placement, and the
    /// server derives the order's id from it.
    ///
    /// A repeat with the same key and body answers the order as it stands, and costs no credit.
    /// Send the same key again after a transport failure, so the order is never placed twice.
    ///
    /// # Errors
    /// A key that is not 1 to 128 printable ASCII characters fails: `Http` when it is not a valid
    /// header value, `Api` with `VALIDATION_ERROR` otherwise. The key of another order answers
    /// `IDEMPOTENCY_KEY_REUSED`.
    #[instrument(skip(self))]
    pub async fn order_create(
        &self,
        idempotency_key: &str,
        request: &CreateOrder,
    ) -> Result<Order> {
        let request = self
            .client
            .post(self.url("v1/orders"))
            .header(IDEMPOTENCY_KEY_HEADER, idempotency_key)
            .json(request);
        self.send(request).await
    }

    /// Prices a cross-chain swap and places nothing, `POST /v1/orders/quote`. `request` is the
    /// create body of a `crossChainSwap`.
    ///
    /// # Errors
    /// A swap the treasuries cannot serve answers `Api` with its code, such as `NO_ROUTE` or
    /// `ORDER_OVER_LIMIT`.
    #[instrument(skip(self))]
    pub async fn order_quote(&self, request: &CreateOrder) -> Result<CrossChainQuote> {
        self.send(self.client.post(self.url("v1/orders/quote")).json(request)).await
    }

    /// One page of the organization's orders, newest first, `GET /v1/orders`.
    #[instrument(skip(self))]
    pub async fn orders(&self, query: &OrdersQuery) -> Result<OrderList> {
        self.send(self.client.get(self.url("v1/orders")).query(query)).await
    }

    /// Cancels an order and answers it as it stands, `DELETE /v1/orders/{id}`.
    ///
    /// # Errors
    /// A swap under way, or a `crossChainSwap` whose deposit started, answers `Api` with
    /// `ORDER_IN_FLIGHT`. A spot order's cancel holds, and the order closes as cancelled once
    /// that swap ends. A `crossChainSwap` runs its legs to their end, and the cancel does not hold.
    #[instrument(skip(self))]
    pub async fn order_cancel(&self, id: Uuid) -> Result<Order> {
        self.send(self.client.delete(self.url(&format!("v1/orders/{id}")))).await
    }

    /// The organization's signer settings, `GET /v1/signer`.
    #[instrument(skip(self))]
    pub async fn signer_settings(&self) -> Result<SignerSettings> {
        self.send(self.client.get(self.url("v1/signer"))).await
    }

    /// Sets where the sign requests go, and answers the settings, `PUT /v1/signer`.
    #[instrument(skip(self))]
    pub async fn signer_settings_set(&self, request: &SetSigner) -> Result<SignerSettings> {
        self.send(self.client.put(self.url("v1/signer")).json(request)).await
    }

    /// Joins `path` below any path the base URL carries.
    fn url(&self, path: &str) -> Url {
        let mut url = self.base.clone();
        url.path_segments_mut()
            .expect("an http(s) URL carries a path")
            .pop_if_empty()
            .extend(path.split('/'));
        url
    }

    /// Sends `request` with the key. Reads the body as `T`, or the failure as a [`MetastreamsError`].
    async fn send<T: DeserializeOwned>(&self, request: RequestBuilder) -> Result<T> {
        let response = request.bearer_auth(&self.api_key).send().await?;
        let status = response.status();
        // A 429 reads from its headers alone, so a failed body read cannot lose its `Retry-After`.
        if status == StatusCode::TOO_MANY_REQUESTS {
            return Err(MetastreamsError::from_response(status, response.headers(), &[]));
        }
        let headers = response.headers().clone();
        let body = response.bytes().await?;

        if !status.is_success() {
            return Err(MetastreamsError::from_response(status, &headers, &body));
        }
        serde_json::from_slice(&body).map_err(|source| MetastreamsError::Decode {
            status,
            source,
            request_id: request_id(&headers),
        })
    }
}

impl fmt::Debug for MetastreamsProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MetastreamsProvider")
            .field("base", &self.base.as_str())
            .field("api_key", &"[REDACTED]")
            .finish_non_exhaustive()
    }
}

/// Whether `error` refuses the key on every path: a bad key, spent credits or a rate limit.
fn refuses_every_path(error: &MetastreamsError) -> bool {
    match error {
        MetastreamsError::RateLimited { .. } => true,
        MetastreamsError::Api { status, .. } | MetastreamsError::Unexpected { status, .. } => {
            matches!(*status, StatusCode::UNAUTHORIZED | StatusCode::PAYMENT_REQUIRED)
        }
        _ => false,
    }
}

/// The scope a query sends: its own, else every chain this build knows.
/// The server's default scope can hold a chain this build cannot decode.
fn known_chains(chains: &Option<Vec<SpotChain>>) -> Option<Vec<SpotChain>> {
    Some(chains.clone().unwrap_or_else(|| SpotChain::iter().collect()))
}

/// TLS on the public web roots with its own crypto provider, not a process-wide one.
fn tls_config() -> Arc<ClientConfig> {
    let roots = RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
    let config = ClientConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
        .with_safe_default_protocol_versions()
        .expect("aws-lc-rs supports the default TLS versions")
        .with_root_certificates(roots)
        .with_no_client_auth();
    Arc::new(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    use reqwest::header::{HeaderMap, HeaderValue};
    use serde_json::json;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use wiremock::matchers::{body_json, header, method, path, query_param};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use metastreams_types::error::ErrorCode;
    use metastreams_types::filter::TradeFilter;
    use metastreams_types::order::{AmountKind, OrderAmount, OrderStatus, OrderType};
    use metastreams_types::time::UnixMilliseconds;
    use metastreams_types::trade::{IdentityFeed, WalletFilter};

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

    fn provider(server: &MockServer) -> MetastreamsProvider {
        MetastreamsProvider::new_with_base_url(KEY, &server.uri()).expect("provider")
    }

    #[tokio::test]
    async fn a_token_trades_read_sends_the_key_its_tokens_and_its_flags() {
        let every_chain: Vec<String> = SpotChain::iter().map(|chain| chain.to_string()).collect();
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/trades"))
            .and(header("authorization", format!("Bearer {KEY}")))
            .and(body_json(json!({
                "filter": { "chains": every_chain, "tokens": [MINT], "flags": ["bundler", "pro_trader"] },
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
    async fn an_identity_read_without_chains_names_every_chain_this_build_knows() {
        let every_chain: Vec<String> = SpotChain::iter().map(|chain| chain.to_string()).collect();
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/trades"))
            .and(body_json(json!({ "filter": { "chains": every_chain, "identities": ["kol"] } })))
            .respond_with(ResponseTemplate::new(200).set_body_json(empty_page()))
            .expect(1)
            .mount(&server)
            .await;

        provider(&server).trades(&kol()).await.expect("page");
    }

    #[tokio::test]
    async fn a_native_prices_read_names_every_chain_this_build_knows_and_reads_a_price() {
        let every_chain: Vec<String> = SpotChain::iter().map(|chain| chain.to_string()).collect();
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v1/native-prices"))
            .and(query_param("chains", every_chain.join(",")))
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
        };
        let order = provider(&server).order_create("buy-jup-1", &create).await.expect("an order");

        assert_eq!(order.id.to_string(), ORDER_ID);
        assert_eq!(order.status, OrderStatus::Open);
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

        let error =
            provider.native_prices(&NativePricesQuery::default()).await.expect_err("limited");

        assert!(
            matches!(
                error,
                MetastreamsError::RateLimited { retry_after: Some(wait), .. } if wait == Duration::from_secs(7)
            ),
            "{error:?}"
        );
    }

    #[test]
    fn a_failure_body_reads_as_its_envelope_or_keeps_its_body() {
        let mut headers = HeaderMap::new();
        headers.insert("x-request-id", HeaderValue::from_static("req-1"));
        let envelope =
            br#"{"error":{"code":"VALIDATION_ERROR","message":"Name at least one address."}}"#;
        let cases: [(StatusCode, &[u8], bool); 3] = [
            (StatusCode::BAD_REQUEST, envelope, false),
            (StatusCode::SERVICE_UNAVAILABLE, envelope, true),
            (StatusCode::BAD_GATEWAY, b"<html>Bad Gateway</html>", true),
        ];
        for (status, body, transient) in cases {
            let error = MetastreamsError::from_response(status, &headers, body);
            match &error {
                MetastreamsError::Api { status: read, error: detail, request_id } => {
                    assert_eq!(*read, status);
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
    async fn a_plain_direct_url_from_an_https_base_is_never_opened() {
        let provider = MetastreamsProvider::new_with_base_url(KEY, "https://api.example.com")
            .expect("provider");
        let direct = UiStreamConnection {
            url: "ws://stream.example.com/v1/stream".to_owned(),
            token: "metaconnect_t".to_owned(),
            expires_at: UnixMilliseconds(1_700_000_000_000),
        };

        let refused = provider.connect_direct(&direct).await.expect_err("a refusal");

        assert!(matches!(refused, MetastreamsError::UnsupportedScheme(scheme) if scheme == "ws"));
    }
}
