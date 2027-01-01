//! The Hyperliquid perps reads: each market's funding, open interest and fills, each wallet's
//! fills, and the liquidations.

use serde::{Deserialize, Serialize};
use strum::EnumString;
use utoipa::{IntoParams, ToSchema};

use crate::address::MultiChainAddress;
use crate::decimal::Decimal;
use crate::rwa::UiHyperliquidFundingRate;
use crate::time::UnixMilliseconds;

/// Fills returned when a read names no `limit`.
const FILLS_LIMIT_DEFAULT: u32 = 20;

/// Most fills one page may carry.
const FILLS_LIMIT_MAX: u32 = 100;

/// Liquidations returned when a read names no `limit`.
const LIQUIDATIONS_LIMIT_DEFAULT: u32 = 50;

/// Most liquidations one page may carry.
const LIQUIDATIONS_LIMIT_MAX: u32 = 200;

/// Direction of a perpetual-futures trade.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum PerpsSide {
    /// A buy.
    Buy,
    /// A sell.
    Sell,
}

/// The direction of a perpetual-futures position.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum PerpsDirection {
    /// A long position.
    Long,
    /// A short position.
    Short,
}

/// How Hyperliquid closed a liquidated position.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, EnumString, ToSchema)]
#[serde(rename_all = "lowercase")]
#[strum(serialize_all = "lowercase")]
pub enum PerpsLiquidationMethod {
    /// Market orders on the book closed it.
    Market,
    /// The liquidator vault took it over.
    Backstop,
}

/// The span the funding bias averages over.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub enum FundingBiasWindow {
    /// The last complete hour.
    #[serde(rename = "1h")]
    OneHour,
    /// The last 4 complete hours.
    #[serde(rename = "4h")]
    FourHour,
    /// The last 24 complete hours.
    #[serde(rename = "24h")]
    TwentyFourHour,
}

impl FundingBiasWindow {
    /// The window's length in hours.
    #[must_use]
    pub const fn hours(self) -> u32 {
        match self {
            Self::OneHour => 1,
            Self::FourHour => 4,
            Self::TwentyFourHour => 24,
        }
    }
}

/// The span a liquidation summary or series covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub enum LiquidationsWindow {
    /// The last hour, in 5-minute steps on a series.
    #[serde(rename = "1h")]
    OneHour,
    /// The last 4 hours, in 15-minute steps on a series.
    #[serde(rename = "4h")]
    FourHour,
    /// The last 12 hours, in 1-hour steps on a series.
    #[serde(rename = "12h")]
    TwelveHour,
    /// The last 24 hours, in 1-hour steps on a series.
    #[serde(rename = "24h")]
    TwentyFourHour,
}

impl LiquidationsWindow {
    /// The window's length in hours.
    #[must_use]
    pub const fn hours(self) -> u32 {
        match self {
            Self::OneHour => 1,
            Self::FourHour => 4,
            Self::TwelveHour => 12,
            Self::TwentyFourHour => 24,
        }
    }

    /// The width of one series step, in milliseconds.
    #[must_use]
    pub const fn bucket_ms(self) -> u64 {
        match self {
            Self::OneHour => 300_000,
            Self::FourHour => 900_000,
            Self::TwelveHour | Self::TwentyFourHour => 3_600_000,
        }
    }

    /// The number of steps in a series.
    #[must_use]
    pub const fn bucket_count(self) -> u64 {
        match self {
            Self::OneHour | Self::TwelveHour => 12,
            Self::FourHour => 16,
            Self::TwentyFourHour => 24,
        }
    }
}

/// The liquidated positions a series counts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum LiquidationSideScope {
    /// Long and short positions.
    #[default]
    Both,
    /// Long positions only.
    Long,
    /// Short positions only.
    Short,
}

/// The span the funding heatmap covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub enum FundingHistoryWindow {
    /// One day in 24 cells of 1 hour.
    #[serde(rename = "1d")]
    OneDay,
    /// One week in 42 cells of 4 hours.
    #[serde(rename = "1w")]
    OneWeek,
    /// About one month in 60 cells of 12 hours.
    #[serde(rename = "1mo")]
    OneMonth,
    /// About six months in 180 cells of 1 day.
    #[serde(rename = "6mo")]
    SixMonths,
}

impl FundingHistoryWindow {
    /// The number of cells in the window.
    #[must_use]
    pub const fn bucket_count(self) -> u32 {
        match self {
            Self::OneDay => 24,
            Self::OneWeek => 42,
            Self::OneMonth => 60,
            Self::SixMonths => 180,
        }
    }

    /// The width of one cell, in seconds.
    #[must_use]
    pub const fn bucket_seconds(self) -> i64 {
        match self {
            Self::OneDay => 3_600,
            Self::OneWeek => 14_400,
            Self::OneMonth => 43_200,
            Self::SixMonths => 86_400,
        }
    }
}

/// Query for `GET /v1/perps/markets/funding-bias`.
#[derive(Debug, Clone, Serialize, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PerpsFundingBiasQuery {
    /// The span to average over.
    #[param(example = "1h")]
    pub window: FundingBiasWindow,
}

/// Query for `GET /v1/perps/markets/context`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PerpsMarketContextQuery {
    /// One builder-deployed perp dex. Absent means the main perp dex.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[param(example = "xyz")]
    pub dex: Option<String>,
    /// Read every perp dex. A request sets `dex` or `allDexes`, never both.
    #[serde(default)]
    pub all_dexes: bool,
    /// Bare tickers, CSV, at most 50, matched on every dex in scope. Absent means every market.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[param(example = "BTC,ETH")]
    pub coins: Option<String>,
}

/// Query for `GET /v1/perps/markets/funding-history`.
#[derive(Debug, Clone, Serialize, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PerpsFundingHistoryQuery {
    /// The span the heatmap covers.
    #[param(example = "1mo")]
    pub window: FundingHistoryWindow,
    /// One builder-deployed perp dex. Absent means the main perp dex.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[param(example = "xyz")]
    pub dex: Option<String>,
    /// Read every perp dex. A request sets `dex` or `allDexes`, never both.
    #[serde(default)]
    pub all_dexes: bool,
    /// Most markets to return, after the open-interest ranking. Absent means every market.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[param(example = 20)]
    pub limit: Option<u32>,
}

/// Query for `GET /v1/perps/markets/fills`.
#[derive(Debug, Clone, Serialize, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PerpsFillsQuery {
    /// The market id: a bare ticker, or `dex:ticker` on a builder-deployed dex.
    #[param(example = "BTC")]
    pub market: String,
    /// Page size. A value outside 1-100 clamps to the nearest bound; 20 when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[param(minimum = 1, maximum = 100)]
    pub limit: Option<u32>,
    /// Opaque cursor from the previous page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
}

impl PerpsFillsQuery {
    /// The page size this query asks for.
    #[must_use]
    pub fn limit(&self) -> u32 {
        self.limit.unwrap_or(FILLS_LIMIT_DEFAULT).clamp(1, FILLS_LIMIT_MAX)
    }
}

/// Query for `GET /v1/perps/fills`.
#[derive(Debug, Clone, Serialize, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PerpsWalletFillsQuery {
    /// EVM wallet addresses, CSV; one to 100.
    #[serde(with = "crate::csv::wallets")]
    #[param(value_type = String, example = "0x4e60e3a4a32d63d245aa4e4ce304b4254b088f95")]
    pub wallets: Vec<MultiChainAddress>,
    /// Keep one market: a bare ticker, or `dex:ticker` on a builder-deployed dex.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[param(example = "BTC")]
    pub market: Option<String>,
    /// Inclusive range start, Unix milliseconds. Absent means 24 hours before `toAt`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[param(example = 1_797_724_800_000_i64)]
    pub from_at: Option<UnixMilliseconds>,
    /// Inclusive range end, Unix milliseconds. Absent means now. A range spans at most 30 days.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[param(example = 1_797_811_200_000_i64)]
    pub to_at: Option<UnixMilliseconds>,
    /// Page size. A value outside 1-100 clamps to the nearest bound; 20 when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[param(minimum = 1, maximum = 100)]
    pub limit: Option<u32>,
    /// Opaque cursor from the previous page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
}

impl PerpsWalletFillsQuery {
    /// The page size this query asks for.
    #[must_use]
    pub fn limit(&self) -> u32 {
        self.limit.unwrap_or(FILLS_LIMIT_DEFAULT).clamp(1, FILLS_LIMIT_MAX)
    }
}

/// Query for `GET /v1/perps/liquidations`.
#[derive(Debug, Clone, Serialize, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PerpsLiquidationsQuery {
    /// Keep one market: a bare ticker, or `dex:ticker` on a builder-deployed dex.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[param(example = "BTC")]
    pub market: Option<String>,
    /// Keep the liquidations of these EVM wallets, CSV; one to 100. Absent means every wallet.
    #[serde(
        default,
        with = "crate::csv::optional::wallets",
        skip_serializing_if = "Option::is_none"
    )]
    #[param(value_type = Option<String>)]
    pub wallets: Option<Vec<MultiChainAddress>>,
    /// Inclusive range start, Unix milliseconds. Absent means 24 hours before `toAt`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[param(example = 1_797_724_800_000_i64)]
    pub from_at: Option<UnixMilliseconds>,
    /// Inclusive range end, Unix milliseconds. Absent means now. A range spans at most 30 days.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[param(example = 1_797_811_200_000_i64)]
    pub to_at: Option<UnixMilliseconds>,
    /// Page size. A value outside 1-200 clamps to the nearest bound; 50 when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// Opaque cursor from the previous page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
}

impl PerpsLiquidationsQuery {
    /// The page size this query asks for.
    #[must_use]
    pub fn limit(&self) -> u32 {
        self.limit.unwrap_or(LIQUIDATIONS_LIMIT_DEFAULT).clamp(1, LIQUIDATIONS_LIMIT_MAX)
    }
}

/// Query for `GET /v1/perps/liquidations/summary`.
#[derive(Debug, Clone, Serialize, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PerpsLiquidationSummaryQuery {
    /// The span to sum over.
    #[param(example = "4h")]
    pub window: LiquidationsWindow,
}

/// Query for `GET /v1/perps/liquidations/series`.
#[derive(Debug, Clone, Serialize, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PerpsLiquidationSeriesQuery {
    /// The span the series covers.
    #[param(example = "4h")]
    pub window: LiquidationsWindow,
    /// The liquidated positions to count; `both` when absent.
    #[serde(default)]
    pub side: LiquidationSideScope,
    /// Market ids, CSV, at most 50, such as `BTC,xyz:GOLD`. Absent means every market.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[param(example = "BTC,xyz:GOLD")]
    pub markets: Option<String>,
}

/// One executed perpetual-futures trade, with the wallets on both sides.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiHyperliquidTrade {
    /// Stable id of the trade, unique within its market.
    pub id: String,
    /// Market id, such as `BTC` or `xyz:GOLD`.
    pub market: String,
    /// Which way the taker traded; `null` when the wallets are unknown.
    pub side: Option<PerpsSide>,
    /// Size traded, in the market's base asset.
    pub size: Decimal,
    /// Price the trade filled at.
    pub price: Decimal,
    /// The wallet that bought, lowercase. `null` on a trade older than 90 days, or for a moment
    /// after a new trade.
    pub buyer: Option<String>,
    /// The wallet that sold, lowercase. `null` in the same cases as `buyer`.
    pub seller: Option<String>,
    /// When the trade filled.
    pub timestamp: UnixMilliseconds,
}

/// The liquidation a fill was part of.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiPerpsFillLiquidation {
    /// Mark price at the liquidation.
    pub mark_price: Decimal,
    /// How Hyperliquid closed the position; `null` for a method this API does not know.
    pub method: Option<PerpsLiquidationMethod>,
}

/// One wallet's side of one perpetual-futures fill.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiPerpsWalletFill {
    /// Id of the trade. Both of its wallets' fills carry it, and it is unique within its market.
    pub trade_id: String,
    /// The wallet, lowercase.
    pub wallet: String,
    /// Market id, such as `BTC` or `xyz:GOLD`.
    pub market: String,
    /// Which way the wallet traded.
    pub side: PerpsSide,
    /// How the fill changed the position, such as `Open Long`, in Hyperliquid's own words.
    pub dir: String,
    /// Size filled, in the market's base asset.
    pub size: Decimal,
    /// Price of the fill.
    pub price: Decimal,
    /// The wallet's position before the fill, in the base asset; negative when short.
    pub start_position: Decimal,
    /// Profit the fill realized in USD, before fees; `0` on a fill that only opens.
    pub closed_pnl_usd: Decimal,
    /// Total fee the wallet paid, in `feeToken`; negative for a rebate.
    pub fee: Decimal,
    /// Token of the fee, such as `USDC`.
    pub fee_token: String,
    /// Whether the wallet was the taker.
    pub is_taker: bool,
    /// Hyperliquid's id of the wallet's order.
    pub order_id: String,
    /// Transaction hash; all zeros on a TWAP slice.
    pub transaction_hash: String,
    /// Set only when the fill liquidated this wallet; `null` for its counterparty.
    pub liquidation: Option<UiPerpsFillLiquidation>,
    /// When the fill happened.
    pub timestamp: UnixMilliseconds,
}

/// One liquidated order: a wallet's position the exchange closed because its margin ran out.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiPerpsLiquidation {
    /// Stable id of the order. A later read can return the same id with a larger size.
    pub id: String,
    /// Market id, such as `BTC` or `xyz:GOLD`.
    pub market: String,
    /// The liquidated wallet, lowercase.
    pub wallet: String,
    /// Side of the position the liquidation closed.
    pub side: PerpsDirection,
    /// Size the liquidation closed, summed over the order's fills.
    pub size: Decimal,
    /// Value the liquidation closed in USD, summed over the order's fills.
    pub value_usd: Decimal,
    /// Size-weighted average price of the fills.
    pub price: Decimal,
    /// Mark price at the order's last fill that reports one; `null` when none does.
    pub mark_price: Option<Decimal>,
    /// How Hyperliquid closed the position; `null` for a method this API does not know.
    pub method: Option<PerpsLiquidationMethod>,
    /// When the order's last fill happened.
    pub timestamp: UnixMilliseconds,
}

/// The open interest that leans long or short, across every market, for one window.
///
/// Each market-hour with funding, open interest and a mark price adds `openInterest × mark` USD.
/// Positive funding counts it as long. Negative funding counts it as short.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiHyperliquidFundingBias {
    /// The requested window.
    pub window: FundingBiasWindow,
    /// Average USD open interest of markets with positive funding.
    pub long_oi_usd: Decimal,
    /// Average USD open interest of markets with negative funding.
    pub short_oi_usd: Decimal,
    /// `longOiUsd / (longOiUsd + shortOiUsd) × 100`.
    pub long_share_pct: Decimal,
    /// `shortOiUsd / (longOiUsd + shortOiUsd) × 100`.
    pub short_share_pct: Decimal,
    /// The newest hour observed, or now when the window has none.
    pub as_of: UnixMilliseconds,
    /// Markets counted in the newest hour observed.
    pub eligible_market_count: u32,
    /// Hours in the window with at least one counted market.
    pub available_hourly_samples: u32,
    /// Hours in the window.
    pub expected_hourly_samples: u32,
    /// `availableHourlySamples / expectedHourlySamples × 100`.
    pub coverage_pct: Decimal,
}

/// One page of a market's trades, newest first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiHyperliquidFillsPage {
    /// The trades, newest first.
    pub fills: Vec<UiHyperliquidTrade>,
    /// Cursor for the next page; `null` on the last page.
    pub next_cursor: Option<String>,
    /// Whether a next page exists.
    pub has_more: bool,
}

/// One page of the named wallets' fills in a time range, newest first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiPerpsWalletFillsPage {
    /// The fills, newest first.
    pub fills: Vec<UiPerpsWalletFill>,
    /// Cursor for the next page; `null` on the last page.
    pub next_cursor: Option<String>,
    /// Whether a next page exists.
    pub has_more: bool,
}

/// One page of the liquidations in a time range, newest first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiPerpsLiquidationsPage {
    /// The liquidations, newest first.
    pub liquidations: Vec<UiPerpsLiquidation>,
    /// Cursor for the next page; `null` on the last page.
    pub next_cursor: Option<String>,
    /// Whether a next page exists.
    pub has_more: bool,
}

/// The newest funding, open interest and mark of each market in scope.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiHyperliquidMarketContextResponse {
    /// One entry per market.
    pub markets: Vec<UiHyperliquidFundingRate>,
    /// The newest observation among the markets, or now when there are none.
    pub as_of: UnixMilliseconds,
}

/// One market's row of the funding heatmap.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiHyperliquidFundingHistoryMarket {
    /// Market id, unique across dexes, such as `BTC` or `xyz:GOLD`.
    pub market: String,
    /// Bare ticker of the market; not unique when `allDexes=true`.
    pub coin: String,
    /// Summed hourly funding per cell, in percent, aligned to `bucketStartsAt`. `null` means no
    /// funding seen.
    pub funding_pct: Vec<Option<Decimal>>,
}

/// Each market's funding over a window, in equal cells: the funding heatmap.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiHyperliquidFundingHistory {
    /// The requested window.
    pub window: FundingHistoryWindow,
    /// Width of one cell, in milliseconds.
    pub bucket_duration_ms: u64,
    /// Start of each cell, ascending, aligned by index to each market's `fundingPct`.
    pub bucket_starts_at: Vec<UnixMilliseconds>,
    /// Markets with at least one cell, by current USD open interest, highest first.
    ///
    /// A market with no open interest comes last, and ties sort by `market`. A builder-deployed
    /// dex can quote in a token other than USDC, so the order across dexes is approximate.
    pub markets: Vec<UiHyperliquidFundingHistoryMarket>,
    /// Exclusive end of the window: the start of the cell in progress.
    pub as_of: UnixMilliseconds,
}

/// The largest single liquidation in a window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiHyperliquidLargestLiquidation {
    /// Market id, such as `BTC` or `xyz:GOLD`.
    pub market: String,
    /// Side of the position the liquidation closed.
    pub side: PerpsDirection,
    /// Value the liquidation closed, in USD.
    pub value_usd: Decimal,
    /// Size-weighted average price of the closing fills.
    pub price: Decimal,
    /// When the last closing fill happened.
    pub timestamp: UnixMilliseconds,
}

/// The USD of liquidated positions across every market, for one window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiHyperliquidLiquidationSummary {
    /// The requested window.
    pub window: LiquidationsWindow,
    /// `longUsd + shortUsd`.
    pub total_usd: Decimal,
    /// Notional of liquidated long positions.
    pub long_usd: Decimal,
    /// Notional of liquidated short positions.
    pub short_usd: Decimal,
    /// `longUsd / shortUsd`; `null` when `shortUsd` is zero.
    pub long_short_ratio: Option<Decimal>,
    /// The largest liquidation in the window; `null` when the window has none.
    pub largest: Option<UiHyperliquidLargestLiquidation>,
    /// Time of the newest liquidation record in the window, or now when there is none.
    pub as_of: UnixMilliseconds,
}

/// One UTC day of liquidated USD across every market.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiHyperliquidLiquidationHistoryBucket {
    /// Start of the UTC day.
    pub bucket_start_at: UnixMilliseconds,
    /// Notional of liquidated long positions that day.
    pub long_usd: Decimal,
    /// Notional of liquidated short positions that day.
    pub short_usd: Decimal,
}

/// 30 UTC days of liquidated USD, ending with today so far.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiHyperliquidLiquidationHistory {
    /// Width of one day, in milliseconds.
    pub bucket_duration_ms: u64,
    /// Exactly 30 days, ascending; a day without liquidations holds zeros.
    pub buckets: Vec<UiHyperliquidLiquidationHistoryBucket>,
    /// Time of the newest liquidation record, or now when there is none.
    pub as_of: UnixMilliseconds,
}

/// One market's liquidated USD in one series step.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiHyperliquidLiquidationSeriesMarket {
    /// Market id, such as `BTC` or `xyz:GOLD`.
    pub market: String,
    /// Value liquidated in the requested side scope, in USD.
    pub value_usd: Decimal,
}

/// One step of a liquidation series.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiHyperliquidLiquidationSeriesBucket {
    /// Start of the step.
    pub bucket_start_at: UnixMilliseconds,
    /// Notional of liquidated long positions in the step.
    pub long_usd: Decimal,
    /// Notional of liquidated short positions in the step.
    pub short_usd: Decimal,
    /// Up to three markets with the most liquidated notional in the step.
    pub top_markets: Vec<UiHyperliquidLiquidationSeriesMarket>,
    /// The rest past `topMarkets`, so the markets sum to the step's total.
    pub other_usd: Decimal,
}

/// Liquidated USD over a window in equal steps, with totals summed from the same steps.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiHyperliquidLiquidationSeries {
    /// The requested window.
    pub window: LiquidationsWindow,
    /// The requested side scope.
    pub side: LiquidationSideScope,
    /// Width of one step, in milliseconds.
    pub bucket_duration_ms: u64,
    /// `longUsd + shortUsd` over the window.
    pub total_usd: Decimal,
    /// Notional of liquidated long positions over the window.
    pub long_usd: Decimal,
    /// Notional of liquidated short positions over the window.
    pub short_usd: Decimal,
    /// `longUsd / shortUsd`; `null` when `shortUsd` is zero.
    pub long_short_ratio: Option<Decimal>,
    /// The largest liquidation in the window; `null` when the window has none.
    pub largest: Option<UiHyperliquidLargestLiquidation>,
    /// Every step of the window, ascending; a step without liquidations holds zeros.
    pub buckets: Vec<UiHyperliquidLiquidationSeriesBucket>,
    /// Time of the newest liquidation record in the window, or now when there is none.
    pub as_of: UnixMilliseconds,
    /// Time of the oldest liquidation held. A step before it has no data, not zero liquidations.
    pub coverage_start_at: Option<UnixMilliseconds>,
}
