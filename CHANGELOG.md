# Changelog

All notable changes to the two crates in this repository. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and both crates share one version.

## 0.9.0 - 2027-01-01

### Breaking

- `SpotChain::Optimism` (`optimism`, gas token ETH) and `SpotChain::Xlayer` (`xlayer`, gas token OKB), both in the EVM address family. A `match` on `SpotChain` needs the new arms.
- `OrderType::StrategySwap` (`strategySwap`): an order that a strategy places, which swaps once, at once. A create never names it. A `match` on `OrderType` needs the new arm.
- `Order.strategy`, an `Option<OrderStrategy>` that names the strategy and the trade that fired a `strategySwap`, `None` on every other type. A struct literal of `Order` needs the new field.
- `SignerSettings.signs_strategies`, whether the signer takes a strategy's swaps, and `SetSigner.signs_strategies`, an `Option<bool>` that keeps the setting when `None`. A struct literal of either needs the new field.
- `SignRequest.strategy`, set only on a strategy's swap. A struct literal of `SignRequest` needs the new field.
- `SignPurpose::Strategy`, the purpose of a strategy's swap. A `match` on `SignPurpose` needs the new arm.
- `ErrorCode::SignerNotReady` (`SIGNER_NOT_READY`): a strategy create before the signer settings say `signsStrategies`. A `match` on `ErrorCode` needs the new arm.

- `OrderType::Conditional` (`conditional`): an order that swaps once a record of a market feed meets its condition. A `match` on `OrderType` needs the new arm.
- `CreateOrder.condition` and `Order.condition`, an `Option<Condition>` that fires a `conditional` and is `None` on every other type. A struct literal of either needs the new field.
- `ClientMessage::Modify`, the `modify` frame that adds and removes addresses on the address lists of one open subscription, by filter key, with an `AddressChange`. A `match` on `ClientMessage` needs the new arm.
- `UiTokenPool.held_quote_usd`, the USD value of the quote asset the pool holds. It is never on the wire, so a pool the SDK reads holds `None`. A struct literal of `UiTokenPool` needs the new field.

- `SpotChain::Monad` (`monad`, gas token MON), in the EVM address family. A `match` on `SpotChain` needs the new arm.
- `exclude_wash: Option<bool>` on `TokensQuery`, `AssetSearchQuery`, `SpotTrendingFilter`, `SpotPulseSubscriptionConfig` and `TokenFilter`. `Some(true)` leaves wash trades out of the volumes and trade counts the read filters on, ranks by and shows. A wash trade is a wallet trading a pool against itself, or a transaction that buys and sells the same amount of a token. For known tokens and tokenized stocks, only such a transaction across pools counts. On `TokensQuery`, a cross-pool transaction leaves `stats` but not the pools, so the pools can add up to more than `stats`. A struct literal of each needs the new field; `TokensQuery::on` builds the common tokens query.
- `TokenFilter::validate` refuses `excludeWash` on a token filter that another channel nests, such as the `token` of a `TradeFilter`. Only `spot.tokens` takes it.

- `SpotChain::Ink` (`ink`, gas token ETH), `SpotChain::Arbitrum` (`arbitrum`, gas token ETH) and `SpotChain::Avalanche` (`avalanche`, gas token AVAX), all in the EVM address family. A `match` on `SpotChain` needs the new arms.
- `DepositAsset::Avax` (`AVAX`), Avalanche C-Chain's gas token. A `match` on `DepositAsset` needs the new arm.
- `UiTokenWindowStats.open_price`, `high_price` and `low_price`, the window's open, highest accepted mark and lowest accepted mark as `UiMoney`. Each is `null` while unknown, and a window without them reads as `None`. The open can sit above the high or below the low. A struct literal of `UiTokenWindowStats` needs the new fields.
- `UiCandle.buy_volume` and `UiCandle.sell_volume`, the candle's buy and sell volume as `UiMoney` in both units, whatever the requested denomination. Both are `null` when the bucket holds no measured buy/sell split, and a candle without them reads as `None`. A struct literal of `UiCandle` needs the new fields.
- `UiCandle.buys` and `UiCandle.sells`, the candle's buy and sell trade counts, and `UiCandle.liquidity_usd`, the token's USD liquidity at the candle's close (`null` for a pool's candle or when unknown). A struct literal of `UiCandle` needs the new fields.
- `UiTokenSecurity.is_scam`: whether the flags prove a scam, an EVM honeypot or a sell cut of 100%. `false` does not prove the token safe. A struct literal of `UiTokenSecurity` needs the new field.
- `UiSpotPulseToken.dev_tokens_created` and `dev_tokens_migrated`, the tokens the creator launched and the ones that migrated off their launchpad, each `null` when uncounted. A struct literal of `UiSpotPulseToken` needs the new fields.
- `UiPlatform::PumpApp` (`pumpApp`, `platform_name` `pump`): trades placed in the pump.fun app, not on its launchpad. A `match` on `UiPlatform` needs the new arm.
- `UiTokenPool.unpriced` and `UiTokenPool.price`, the pool's own price of the token. Neither is on the wire, so a pool the SDK reads holds `false` and `None`. A struct literal of `UiTokenPool` needs both fields.
- `DepositAsset::Mon` (`MON`), Monad's gas token. A `match` on `DepositAsset` needs the new arm.
- `DepositAsset::Okb` (`OKB`), X Layer's gas token. A `match` on `DepositAsset` needs the new arm.
- `UiChain.last_processed_block` and `last_processed_block_at`: the newest block (on Solana, the slot) the API has stored data from, and when the chain produced it. Both are `null` until the server first reads a block of the chain, and a chain without them reads as `None`. The block does not prove that any data is complete up to it. A struct literal of `UiChain` needs the new fields.

### Added

- The `condition` module in `metastreams-types`: `Condition`, what fires a `conditional` order. It names its `ConditionSource` (`trades` or `token`), its `ConditionTokens`, its chains, up to 15 `ConditionCounter`s with their `ConditionMeasure`, and a `when` clause. A `ConditionClause` is `all`, `any`, `not`, a field compared with a value or another field, an `in` list, or a counter. `ConditionField` lists every testable field with its `FieldKind` and the sources that carry it, and `StatsWindow` names a token statistic's window.
- `AddressChange`, the `add` and `remove` address lists of a `modify` frame. `StreamConnection` sends no `modify` frame yet.
- `TradeFilter` is `Throttled`, so `StreamConnection::subscribe_throttled` paces a `spot.trades` subscription.
- `MetastreamsProvider::chains` (`GET /v1/chains`) lists each chain the API serves as a `UiChain`. It drops, and logs a warning for, a chain that this build cannot read, such as one a newer server adds.
- `MetastreamsProvider::traders` (`GET /v1/traders`) reads one token's traders over `1d`, `7d` or `30d`, largest realized profit first, as `UiTraderSeries` pages of `UiSpotTrader`. The new `token::traders` module holds `TraderSeriesQuery`, `TraderWindow` and the response types.
- `TokensQuery::on(chain, tokens)`, the tokens query for one chain with whole volumes.
- `SpotChain::is_served`, `SpotChain::served` and `SpotChain::hide`, which let a server process hide a chain. A hidden chain parses as an unknown slug. The SDK never hides one.
- The `strategy` module in `metastreams-types`: `CreateStrategy`, the body of `POST /v1/strategies`, with its `StrategyAmount` (`fixed`, `ofTrade` or `percentage`), its `Condition` and an optional `StrategyRepeat` per `RepeatPer`; `Strategy`, with its `StrategyStatus` and the `StrategySkips` it counts; `StrategiesQuery` and the `StrategyList` page.
- `MetastreamsProvider::strategy_create` (`POST /v1/strategies`, with an idempotency key as on `order_create`), `MetastreamsProvider::strategies` (`GET /v1/strategies`) and `MetastreamsProvider::strategy_cancel` (`DELETE /v1/strategies/{id}`). A strategy places `strategySwap` orders each time its condition fires, and the orders stay when it is cancelled.
- `OrderStrategy`, the strategy id and the matched trade signature of a `strategySwap`.
- `chain::de::order_body`, the parse of an order body's chain: a hidden chain is a `VALIDATION_ERROR` on its field.
- The `perps` module in `metastreams-types`: the wire types of the Hyperliquid perps reads under `/v1/perps`. It holds the queries (`PerpsFundingBiasQuery`, `PerpsMarketContextQuery`, `PerpsFundingHistoryQuery`, `PerpsFillsQuery`, `PerpsWalletFillsQuery`, `PerpsLiquidationsQuery`, `PerpsLiquidationSummaryQuery`, `PerpsLiquidationSeriesQuery`), their windows and sides, and the responses: market trades, wallet fills, liquidations and their summary, daily history and series, the funding bias, the funding heatmap and the market context. `MetastreamsProvider` has no method for these reads yet.
- `TokenFilter::MAX_VENUE_NAMES` (1000), the bound of a launchpad or venue list (`protocols`, `launchpads`, `dexes`, `graduatedToDexes`) in a stream filter.

### Changed

- `UiTokenPool` equality ignores `unpriced`, `price` and `held_quote_usd`.
- The `ack` and `error` frames document that they also answer a `modify` frame, and echo its `id`.
- A REST read that names no chains now sends `ink`, `arbitrum` and `avalanche` too: it names every chain the build knows except `monad`, `optimism` and `xlayer`, because a server that hides one refuses it. Name the chain to read it.
- `IDEMPOTENCY_KEY_REUSED` now covers a strategy create as well as an order create, `ORDER_LIMIT_REACHED` counts open strategies beside open orders, and `ORGANIZATION_HAS_ORDERS` also answers for an organization that holds strategies.
- `UiNativePrice.observed_at` documents that it is the last time Metastreams read the price while it was still its source's current one, so an unchanged price gets a new time at each read.
- `OrderSwap.amount_out` documents that, when the fill cannot be proven, it can be the quoted output or the output of one leg.
- `order_create` documents that an order is charged once; a repeat with the same key and body answers the order as it stands.
- A stream filter takes up to 1000 launchpad or venue names per list, up from 100. Every other list keeps its bound of 100.
- `UNSUPPORTED_CHAIN` lists only the chains the process serves.
- `PortfolioQuery.hide_low_liquidity` and `PositionsQuery.hide_low_liquidity` document that they never drop a position in the chain's wrapped gas token. `PositionsQuery` also drops a position whose liquidity is not known.
- `UiTokenTradeFees.total_buy_bps` and `UiTokenSecurity.total_buy_bps` document that `null` beside a stated tax means the pool's fee is not known, never that a buy is free.
- `UiTokenStats` documents the wrapped gas token's window sums on a chain with no listed stablecoins.
- `OrdersQuery.limit` documents that the server clamps it to 1-100.
- `TraderSource::NetPayer` documents that it also marks the owner the venue's log states for an order another account fills. `TraderSource::NetReceiver` documents that it also marks the receiver the venue's log states for an order a contract owns and another account fills.
- `UiSpotTrade` documents the new netting rule: on EVM chains, a route from one non-quote token to another now nets into two trades, a sell of the start token and a buy of the end token, each missing when its price is unknown. On Starknet such a route still gives no trade, and a route that ends in its start token does not net.
- `UiCandle` documents that `buys` and `sells` count trade legs, and that they are `0` or partial in a bucket without a measured buy/sell split.
- `UiCandleSeries.has_more` documents that older candles can exist when it is `true`, so the next page can be empty.
- `UiSpotToken` documents the figures that `GET /v1/tokens`, `GET /v1/search` and `spot.tokens` fill for a wrapped gas token, such as wrapped SOL, whose stored row leaves them empty: supply, total supply, market cap, liquidity, the all-time high, the window stats and the update time. `POST /v1/trending`, `GET /v1/rwa` and `POST /v1/discovery` fill none of them. It also documents which figures read `0` while unknown.
- The signer socket's docs say it opens with the provider's key, not a trading key.

## 0.8.0 - 2026-12-18

### Breaking

- `SpotChain::Arc` (`arc`, gas token USDC) and `SpotChain::HyperEvm` (`hyper_evm`, gas token HYPE), both in the EVM address family. A `match` on `SpotChain` needs the new arms.
- `OrderType::CrossChainSwap` and `FailureKind::ReleaseRefused`. A `match` on either enum needs the new arm.
- `CreateOrder.cross_chain`, the destination of a `crossChainSwap`, and `Order.cross_chain`, its destination side and `settlement`. A struct literal of either needs the new field.
- `OrderSwap.leg`, a `SwapLeg` (`swap`, `deposit`, `release` or `refund`), and `OrderSwap.chain`, the chain the swap ran on. A struct literal of `OrderSwap` needs both.
- `SignerSettings.treasuries`, the `ListedTreasury` list a cross-chain deposit pays. A struct literal of `SignerSettings` needs the new field.
- `SignRequest.purpose`, `treasury_address`, `treasury_asset_address` and `cross_chain`, set only on a cross-chain deposit. A struct literal of `SignRequest` needs the new fields.
- `ErrorCode` gains `NoRoute`, `OrderTooSmall`, `OrderOverLimit`, `MinOutUnreachable`, `CrossChainUnsupported`, `CrossChainUnavailable`, `TreasuryInsufficient`, `WalletsAlreadySetUp` and `WalletsNotSetUp`. A `match` on `ErrorCode` needs the new arms.
- `AssetClass::FundShare` and `AssetClass::VaultShare`. A `match` on `AssetClass` needs the new arms.
- `UiTokenHolders.count_proven`: whether the tracked balances sum to the verified supply, so `count` is every holder. It reads as `false` when absent. A struct literal of `UiTokenHolders` needs the new field.
- `TokenFilter::validate` refuses a `symbolOrName` keyword over 256 characters, in the filter and in `exclude`. `TradeFilter`, `TransferFilter` and `CandleFilter` refuse the same in their `token`. The bound counts characters, not bytes, and the schema states it as `maxLength`.
- `UiTokenPool.reserves`, an `Option<UiPoolReserves>` with the pool's token and quote reserves in USD. It is never on the wire, so a pool the SDK reads holds `None`. A struct literal of `UiTokenPool` needs the new field.

### Added

- `MetastreamsProvider::order_quote` (`POST /v1/orders/quote`) prices a `crossChainSwap` create body and places nothing. It answers a `CrossChainQuote` with its `QuotedDeposit` and `QuotedRelease`.
- The `order` types `CrossChainInput`, `CrossChain`, `Settlement`, `SwapLeg`, `CrossChainQuote`, `QuotedDeposit` and `QuotedRelease`, and the `signer` types `ListedTreasury`, `SignPurpose` and `DepositDestination`.
- `UiChain`, one chain of `GET /v1/chains` with its display name, EVM chain id and gas token ticker.
- `trade::trades_limit` is public: the page size a `limit` reads as, clamped to the allowed range.
- `TokenFilter::MAX_KEYWORD_CHARS`, the most characters a `symbolOrName` keyword holds.
- `token::pool::UiPoolReserves`, a pool's token reserve and quote reserve, each valued in USD.

### Changed

- `TradeSearch` with `filter.tokens` and an `asc` `timestamp` order reads oldest first, from the tokens' first trade, and pages forward. `UiSpotTrades` lists its trades in the order the read asks for.
- `order_cancel` on a `crossChainSwap` whose deposit started answers `ORDER_IN_FLIGHT`, and the cancel does not hold: the order runs its legs to their end.
- An address keyword in `SpotTokenFilters.symbol_or_name` or `exclude_symbol_or_name` matches the token address instead of the symbol or name.
- The sockets log a close flush that fails, a close the peer does not echo in time, and an answer whose receiver is gone, instead of dropping each silently.

## 0.7.0 - 2026-12-12

### Breaking

- `MetastreamsProvider::trades` takes a `TradeSearch` and calls `POST /v1/trades`: the trades a `spot.trades` filter keeps, newest first or ranked by `sort_by`. Its `filter.chains` names every chain this build knows when empty. `TradesQuery` remains, but `GET /v1/trades` is deprecated.
- `TradeFilter.identities` keeps the trades of the listed notable-wallet feeds (`kol`, `fomo`), so a struct literal of `TradeFilter` needs the new field. It replaces `TradesQuery.identity` for an identity feed.
- The `liquidity`, `fee_claim` and `perps` modules of `metastreams-types` are gone, with the reads they described. `UiHyperliquidFundingRate`, an RWA underlying's HIP-3 perp market, now lives in `rwa`.
- `AssetClass::Crypto`, a coin that trades against the US dollar, such as `BTC`, and `AssetClass::Unknown`, which reads a class this build does not name. A `match` on `AssetClass` needs the new arms. An underlying's name can now name two underlyings of different classes, such as `SUI`, so the name and `asset_class` together identify one.
- `TokenAnnotation::Rwa` gains `asset_class`, the kind of asset the underlying is, so a pattern or literal naming every field needs it.
- `TraderSource::DrivenHolder`: the holding contract the transaction's signer drove is the trader. A `match` on `TraderSource` needs the new arm.
- `PortfolioInclude::Trading` asks `GET /v1/portfolio` for `include=trading`, so a `match` on `PortfolioInclude` needs the new arm.
- `UiPortfolioResponse.trading` and `UiWalletDescriptor.trading`, each an `Option<UiPortfolioTrading>` present only under `include=trading`. A struct literal of either needs the new field.

### Added

- The `launchpad` module: `LaunchpadsQuery`, `LaunchpadPeriod`, `UiLaunchpads`, `UiLaunchpad` and `UiLaunchpadBar`, the types of `GET /v1/launchpads`, with launches, graduations and USD volume per launchpad.
- `MetastreamsProvider::launchpads` (`GET /v1/launchpads`), `MetastreamsProvider::rwa` (`GET /v1/rwa`) and `MetastreamsProvider::x_posts` (`GET /v1/x`). Absent `chains` on the first two names every chain this build knows.
- `UiPortfolioTrading`: the trades over the trailing day, 7 days and 30 days, each a `UiTradingWindow` with its start, the USD PnL realized inside it, its buy and sell volume, its trade counts, and the tokens traded and in profit.

### Changed

- The `fomo` trader classification in `flags` also keeps, or in `exclude.flags` also drops, the trades routed through the fomo.family terminal.
- `TraderSource::SafeModule` is deprecated. The API no longer emits it, but old trades still carry it.

## 0.6.0 - 2026-12-10

### Breaking

- `SpotChain::Base` and `SpotChain::Starknet`, and `AddressFamily::Starknet`. The API serves Base and Starknet, so a `match` on either enum needs the new arms.
- `MultiChainAddress` reads a Starknet felt: `0x` and 41 to 64 hex digits, written back as 64 lowercase digits. Such text used to fail to parse. `UiWalletAddresses` gains `starknet`.
- `CloseReason::PlanExcluded`: the server closes the socket with `4403` because the organization's plan sells no streams. It is not transient.
- `GET /v1/search` answers a bare list of hits, and a token hit is the full `UiSpotToken`. `UiAssetSearchResponse` and `UiSpotSearchToken` are gone. A wallet hit carries its `identities`.
- `holders` pages: `HolderSeriesQuery.cursor`, and `UiHolderSeries.next_cursor` and `has_more`. `UiHolderSeries.top10` is an `Option`, `null` on every page after the first. `UiHolderSeries::of` is gone.
- `ohlcv` pages: `CandleSeriesQuery.cursor` and `pool`, and `UiCandleSeries.next_cursor` and `has_more`.
- `SpotHoldersFilter.period` picks the span each holder row's trading figures cover.
- `ServerMessage::Update` carries `timing`, a `FrameTiming`, on a socket whose handshake asked for it.
- `UiSpotToken.supply` is the circulating supply. `total_supply` and `fdv` are new, and `UiTokenHolders.token_contract_pct` is the share the token's own contract holds.
- `UiSpotPortfolioChain` gains `native_observed` and `stables_observed`, and `UiWalletDescriptor` gains `identities`, who the wallet is on each chain.
- New variants of open enums: `BalanceTrigger::AccountClose`; the `WalletFlag` values `Proxima`, `TokenContract` and `Boost`; `IdentitySource::Registry`; ten `TraderSource` values; and the `ErrorCode` values the order paths and other new routes answer, such as `IDEMPOTENCY_KEY_REUSED`, `ORDER_LIMIT_REACHED` and `ORDER_IN_FLIGHT`.
- `SpotTokenFilters` takes the creator's token counts and the tax filters: `dev_tokens_created`, `dev_tokens_migrated`, `tax_percent`, `exclude_high_sell_tax` and the `tax_to_*_percent` split.
- `TokenAnnotation::Rwa { issuer, underlying }` marks a tokenized real-world asset, so a `match` on `TokenAnnotation` needs the new arm. `SpotTokenFilters.exclude_annotations` refuses it, because a filter names a kind alone.
- `SpotSortField::ViewerCount` sorts a discovery column by active viewers, and `SpotTokenFilters.viewer_count` filters on them. A `match` on `SpotSortField` and a `SpotTokenFilters` struct literal need the new arm and field.
- `UiTokenPool.volume_24h`, a pool's trade volume over the trailing 24 hours, and `UiPositionToken.liquidity`, the token's current liquidity. A struct literal of either needs the new field.

### Added

- Orders: `order_create` (`POST /v1/orders`, with an idempotency key), `orders` (`GET /v1/orders`) and `order_cancel` (`DELETE /v1/orders/{id}`), the `order` module, and the `spot.orders` channel through `SpotOrdersFilter`.
- Signing: `connect_signer` opens the `/v1/signer/stream` socket as a `SignerConnection`, which yields `SignerEvent`s and answers through `SignerAnswers`. `signer_settings` and `signer_settings_set` read and set the callback URL. The `signer` module holds the sign request, the unsigned and signed transactions, and the socket frames.
- `asset_search` (`GET /v1/search`).
- The `spot.swaps` channel through `FastSwapsFilter`: each swap as soon as its log is decoded, before its block is processed.
- `TradeSearch` and `TradeSortField`, the body of `POST /v1/trades`, and the `liquidity`, `fee_claim` and `perps` modules with the queries and responses of their reads. The SDK has no method for these reads yet.
- `UiPlatform::tag` and `UiPlatform::platform_name`.
- `stream::NEUTRAL_SUBPROTOCOL` and `stream::StreamQuery`.
- `Uuid` re-exported at the crate root.
- The `rwa` module: `RwaQuery`, `UiRwaPage` and each `UiRwaUnderlying` with its tokens and HIP-3 perp markets, the types of `GET /v1/rwa`. The SDK has no method for this read yet.
- The `x` module: `XQuery`, `UiXPosts` and `UiXPost`, the types of `GET /v1/x`, and the `x.posts` channel through `XPostsFilter`. The SDK has no method for `GET /v1/x` yet; `subscribe` opens the channel.

### Changed

- `metastreams-types` depends on `alloy-primitives` for the EVM fields of a sign request, and re-exports its `Address`, `Bytes` and `U256` from `signer`.
- A list of malformed wallets or tokens is refused as "a Solana, EVM or Starknet address".
- A holder's `avg_entry_price` reads the open position's cost basis for the `cycle` period. For `lifetime`, it reads the cost basis of an open position whose cost is known, and averages every buy otherwise.

## 0.5.0 - 2026-11-23

### Breaking

- `SpotChain::Ethereum`. The API serves Ethereum mainnet, so a `match` on `SpotChain` needs the new arm. Before this, every Ethereum payload, such as an Ethereum `chain.nativePrices` update, failed to decode.

## 0.4.0 - 2026-11-23

### Added

- `StreamRoute` picks the path the stream socket takes. The frames, limits and billing are the same on both.
  - `Direct` sends a free `POST /v1/stream/connect` and opens the socket on the direct stream URL it returns, with no proxy between. It falls back to `Proxied` when the server has no direct stream, the connect call fails, or the direct handshake fails or takes over 3 seconds. A `401`, `402` or `429` on the connect call returns at once.
  - `Proxied` opens `/v1/stream` on the base URL, through the proxy in front of the API, with no connect call.
- `connect_via(route)` opens the socket on a route. `connect()` takes `StreamRoute::Direct`.
- `types::connect::UiStreamConnection`, the answer of `POST /v1/stream/connect`.

## 0.3.0 - 2026-11-19

The API moved to one collection endpoint per resource. Each takes a list of addresses and reads every chain in scope of each address.

### Breaking

- `token_details` is `tokens` (`GET /v1/tokens`), and answers one `UiSpotToken` per token and chain.
- `token_ohlcv` is `ohlcv` (`GET /v1/ohlcv`), and answers one `UiCandleSeries` per token and chain.
- `token_holders` is `holders` (`GET /v1/holders`), and answers one `UiHolderSeries` per token and chain.
- `token_trades` and `identity_trades` are `trades` (`GET /v1/trades`). `TradesQuery` takes `tokens`, `wallets` or `identity`.
- `native_prices`, `discovery_board` and `trending_board` answer a bare list, and `UiWalletBalances` wraps one. `UiNativePrices` and `UiSpotPulseResponse` are gone.
- A `spot.trending` update is a bare list of deltas.
- `SpotChain::Base` and `SpotChain::Arc` are gone. The API no longer serves them.

### Added

- `wallet_portfolio` (`GET /v1/portfolio`): the summed spot holdings of up to 100 wallets, with optional stats, and the `portfolio` module.
- `CloseReason::Failed`: the server ended one subscription with an `error` frame that names it. It is transient only for an internal or unavailable error.

## 0.2.0 - 2026-11-10

### Breaking

- The fomo.family identity is spelled `fomo` everywhere. `IdentityFeed::Fomo` and the trade `flags` filter no longer read `fomoscan`.
- `TradeFlag` is now `WalletFilter`, and `TradeFilter.flags` and `TransferFilter.flags` take it.
- A `spot.discovery` column serves `UiSpotPulseToken`, the token's market state without `decimals` and `supply`. `UiSpotToken` flattens it into `card` and adds those two fields, so Rust code reads `token.card.name`; the JSON shape is unchanged.
- `SpotTokenFilters` refuses an unknown key.

### metastreams-types

- `thesis`: a token's theses, social posts with their author and reported position, and their query.
- `native_price`: each chain's gas asset priced in USD, over REST and the `chain.nativePrices` channel.
- `trending`: the trending board over REST and the `spot.trending` channel, with the `TrendingWindow` sizes.
- `spot.discovery` streams the Pulse columns, as a whole column first and then only the changed rows.
- `UiTokenLogo` on the token object, one CDN URL per size, and `logoUrl` on the position token.
- `SpotChain::Elysium`.
- The creator's funding amount and time on the token, the `TaxVault` and `DexProtocolFee` fee kinds, and the `Hype` deposit asset.

### metastreams-sdk

- `token_theses`, `native_prices` and `trending_board` on `MetastreamsProvider`.
- `TrendingWindow` re-exported at the crate root.
- `tests/live.rs`: ignored checks of every REST operation and every stream channel against the live API. They run with `METASTREAMS_API_KEY` set and `--ignored`.

### Fixed

- The `token_details` example and the README read USDC. The API does not serve wSOL as a token.
- The README and the manifests point at `github.com/metastreams/metastreams-sdk`.

## 0.1.0 - 2026-10-11

The first release.

### metastreams-types

- Every request and response of the `/v1` REST surface: tokens, OHLCV candles, trades, holders, identity trades, wallet balances, positions, the discovery board and session tokens.
- The `/v1/stream` frames, each channel's filter, and the update and exit payloads of `spot.trades`, `spot.transfers`, `spot.candles`, `spot.tokens`, `spot.holders`, `spot.positions` and `wallet.balances`.
- The error envelope and `ErrorCode`.

### metastreams-sdk

- `MetastreamsProvider`: one method per `/v1` operation, against production or a custom base URL.
- `StreamConnection` and `SubscriptionStream`: typed subscriptions over one socket, with throttled and candle subscribe variants, and a `CloseReason` for every way a subscription ends.
- `MetastreamsError`, with `is_transient` for retry decisions.
