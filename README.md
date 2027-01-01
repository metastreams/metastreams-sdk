# metastreams-sdk

The Rust client for the [Metastreams](https://docs.metastreams.io) market-data API. Two crates:

| Crate | What it is |
|-------|------------|
| `metastreams-types` | Every request and response of the API, as serde types. The server and this SDK share them, so the two cannot drift. |
| `metastreams-sdk` | `MetastreamsProvider`, one method per `/v1` operation, `StreamConnection`, typed subscriptions over the `/v1/stream` socket, and `SignerConnection`, the socket that takes an organization's sign requests. |

A consumer that only needs the wire types takes `metastreams-types` alone and pulls in no HTTP or WebSocket stack.

## Install

The crates are not on crates.io yet. Take them as a git dependency pinned to a tag:

```toml
[dependencies]
metastreams-sdk = { git = "https://github.com/metastreams/metastreams-sdk", tag = "v0.9.0" }
tokio           = { version = "1", features = ["rt-multi-thread", "macros"] }
```

Pin a `rev` instead of a `tag` to track a commit. The minimum supported Rust version is 1.93.

## Read

Every call sends the key as a bearer token and never retries. Get a key at <https://docs.metastreams.io/get-started/api-keys>.

```rust
use metastreams_sdk::types::token::TokensQuery;
use metastreams_sdk::{MetastreamsProvider, MultiChainAddress, SpotChain};

#[tokio::main]
async fn main() -> metastreams_sdk::Result<()> {
    let provider = MetastreamsProvider::new(std::env::var("METASTREAMS_API_KEY").unwrap())?;
    let usdc: MultiChainAddress = "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v".parse().unwrap();
    let query = TokensQuery::on(SpotChain::Solana, vec![usdc]);
    for token in provider.tokens(&query).await? {
        let card = &token.card;
        println!("{} ({}) has {} pools on {}", card.name, card.symbol, card.pools.len(), card.chain);
    }
    Ok(())
}
```

`chains()` lists each chain the API serves, with the newest block it has stored data from and when the chain produced that block. It drops a chain that this build of the SDK cannot read.

A read that names no chains sends every chain this build knows except Monad, Optimism and X Layer, because a server that hides one refuses it. Name `SpotChain::Monad`, `SpotChain::Optimism` or `SpotChain::Xlayer` to read it. `excludeWash` on the tokens, search, trending and discovery reads, and on a `spot.tokens` filter, leaves wash trades out of volumes and trade counts.

## Stream

One socket carries many subscriptions. Each subscription is a `futures::Stream` of `Event`s: an `Update` that matches the filter, or an `Exit` when something the subscription matched leaves it. The stream sends no snapshot, so read the REST view after the subscribe returns.

```rust
use futures::StreamExt;
use metastreams_sdk::types::filter::TradeFilter;
use metastreams_sdk::{Event, MetastreamsProvider, SpotChain};

#[tokio::main]
async fn main() -> metastreams_sdk::Result<()> {
    let provider = MetastreamsProvider::new(std::env::var("METASTREAMS_API_KEY").unwrap())?;
    let connection = provider.connect().await?;
    let filter = TradeFilter { chains: vec![SpotChain::Solana], ..Default::default() };
    let mut trades = connection.subscribe(&filter).await?;
    while let Some(event) = trades.next().await {
        match event? {
            Event::Update(trade) => println!("{:?} {} {}", trade.side, trade.amount, trade.symbol),
            Event::Exit(exit) => match exit {},
        }
    }
    Ok(())
}
```

`subscribe_throttled` asks the server to pace a `spot.trades`, `spot.candles` or `spot.tokens` subscription.

### Routes

`connect()` takes the direct route: a free `POST /v1/stream/connect`, then the socket on the direct stream URL it returns, with no proxy between. It falls back to the proxied route, `wss://api.metastreams.io/v1/stream`, when the server has no direct stream, the connect call fails, or the direct handshake fails or takes over 3 seconds. A `401`, `402` or `429` on the connect call returns at once, because the proxied route refuses it too.

To always take the proxied route:

```rust
let connection = provider.connect_via(StreamRoute::Proxied).await?;
```

Neither route is faster from every location. Measure both from where your client runs.

The SDK never reconnects. The server keeps no subscription across sockets and replays nothing, so a reconnect always leaves a gap that only the consumer can fill, from REST. `MetastreamsError::is_transient` says whether the same call can succeed later.

## Orders and signing

A trading key places orders with `order_create`, reads them with `orders`, and cancels one with `order_cancel`. Each placement names an idempotency key: send the same key again after a transport failure, and the order is never placed twice. The `spot.orders` channel sends an order's whole object each time it changes. For a key that cannot trade, every order path answers `NOT_FOUND`.

A `crossChainSwap` order sells a token on one chain and pays another token to a recipient on another chain. Its create body names the destination in `cross_chain`. `order_quote` prices that body and places nothing. Each swap of an order names its `leg` (deposit, release or refund), and `Order.cross_chain.settlement` says where the order stands. `signer_settings` lists the treasuries a deposit pays.

A `conditional` order swaps once a record of a market feed meets its condition. Its create body names a `Condition` in `condition`: the records it reads (each trade, or each update of a token's state), optional counters over a sliding window, and a `when` clause. The `metastreams_types::condition` module holds its types.

A strategy places a `strategySwap` order each time its `Condition` fires, once or again per token or per trade, within an optional budget. `strategy_create` places one with an idempotency key, as `order_create` does, `strategies` reads them, and `strategy_cancel` cancels one; the orders it placed stay. A strategy needs the signer to take its swaps: set `signs_strategies` with `signer_settings_set`, or the create answers `SIGNER_NOT_READY`. Each order and sign request of a strategy names it in `strategy`. The `metastreams_types::strategy` module holds its types.

The server sends each swap's unsigned transaction to the organization's signer: to its callback URL when `signer_settings_set` names one, or else to each open signer socket. `connect_signer` opens one:

```rust
use metastreams_sdk::SignerEvent;

let mut signer = provider.connect_signer().await?;
while let Some(event) = signer.next().await {
    if let SignerEvent::Request(request) = event {
        // Sign `request.tx` with the wallet's key, then answer with `signer.sign`,
        // or refuse with `signer.refuse(request.request_id)`.
    }
}
```

`metastreams-sdk/examples/` holds two programs. Run one with:

```sh
METASTREAMS_API_KEY=... cargo run -p metastreams-sdk --example token_details
```

## Errors

Every call returns `MetastreamsError`. A refused request carries the API's error envelope as `Api { status, error, .. }`; switch on `error.code`, never on its message. A 429 is `RateLimited` with the `Retry-After` wait. The codes are documented at <https://docs.metastreams.io/concepts/errors>.

## Docs

- API reference and guides: <https://docs.metastreams.io>
- Stream protocol and filters: <https://docs.metastreams.io/streams/overview>
- `cargo doc --open` for the crate docs

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in this work by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
