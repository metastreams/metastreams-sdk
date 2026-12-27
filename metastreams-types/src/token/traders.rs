//! The token traders read: its query, its window, and the ranked rows. The shape is Metastreams'
//! own. Its field names follow [`UiSpotHolder`](crate::token::holders::UiSpotHolder), with a `Usd`
//! suffix on USD figures.

use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use crate::address::MultiChainAddress;
use crate::chain::SpotChain;
use crate::decimal::Decimal;
use crate::time::UnixMilliseconds;
use crate::trade::WalletFlag;

/// Traders returned when a read names no `limit`.
pub const TRADERS_LIMIT_DEFAULT: u32 = 30;

/// Most traders one read may return.
pub const TRADERS_LIMIT_MAX: u32 = 150;

/// Query for `GET /v1/traders`.
#[derive(Debug, Clone, Serialize, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TraderSeriesQuery {
    /// One token address. It reads on every chain in scope of its address family.
    #[serde(with = "crate::csv::tokens")]
    #[param(value_type = String, example = "DezXAZ8z7PnrnRJjz3wXBoRgixCa6xjnB7YaB1pPB263")]
    pub tokens: Vec<MultiChainAddress>,
    /// Chains to scope to, CSV of the chain slugs. Absent means every spot chain.
    #[serde(default, with = "crate::csv::chains", skip_serializing_if = "Option::is_none")]
    #[param(value_type = Option<String>, example = "solana,bsc")]
    pub chains: Option<Vec<SpotChain>>,
    /// Window the ranking and the figures cover: `1d`, `7d` or `30d`.
    pub window: TraderWindow,
    /// Traders per page, clamped to 1-150; 30 when absent.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[param(minimum = 1, maximum = 150)]
    pub limit: Option<u32>,
    /// A series' `nextCursor`, to read its next page. The request names that series' token in
    /// `tokens`. When the token's address family spans several chains, `chains` names the series'
    /// chain.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
}

impl TraderSeriesQuery {
    /// Rows per page, clamped to `1..=`[`TRADERS_LIMIT_MAX`].
    #[must_use]
    pub fn limit(&self) -> u32 {
        self.limit.unwrap_or(TRADERS_LIMIT_DEFAULT).clamp(1, TRADERS_LIMIT_MAX)
    }
}

/// Window a traders read covers. It ends at the time of the request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub enum TraderWindow {
    /// The last 24 hours.
    #[serde(rename = "1d")]
    OneDay,
    /// The last 7 days.
    #[serde(rename = "7d")]
    SevenDays,
    /// The last 30 days.
    #[serde(rename = "30d")]
    ThirtyDays,
}

/// One wallet's trades of one token in the window, with the profit they realized.
///
/// `tokensSold`, `sellVolumeUsd` and `realizedPnlUsd` count only tokens the wallet bought.
/// A wallet can have lifetime sales above its lifetime buys. These figures then count the bought
/// share.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiSpotTrader {
    /// 1-based rank by `realizedPnlUsd`, largest first.
    pub rank: u64,
    /// Wallet address.
    pub address: String,
    /// Buy trades in the window.
    pub buy_count: u64,
    /// Sell trades in the window, each counted whole; 0 for a wallet that never bought the token.
    pub sell_count: u64,
    /// Token units bought in the window, including any sold since.
    #[schema(value_type = Decimal, examples("500000"))]
    pub tokens_bought: Decimal,
    /// Token units sold in the window.
    #[schema(value_type = Decimal, examples("250000"))]
    pub tokens_sold: Decimal,
    /// USD spent on buys in the window.
    #[schema(value_type = Decimal, examples("1200.50"))]
    pub buy_volume_usd: Decimal,
    /// USD received from sells in the window.
    #[schema(value_type = Decimal, examples("1834.02"))]
    pub sell_volume_usd: Decimal,
    /// USD profit the wallet locked in by selling in the window.
    #[schema(value_type = Decimal, examples("633.52"))]
    pub realized_pnl_usd: Decimal,
    /// The wallet's first buy of this token, at any time; `null` when none is known.
    pub first_purchase_at: Option<UnixMilliseconds>,
    /// Classification flags for this wallet.
    #[serde(
        default,
        deserialize_with = "crate::trade::known_flags",
        skip_serializing_if = "Vec::is_empty"
    )]
    #[schema(schema_with = crate::trade::open_wallet_flags)]
    pub flags: Vec<WalletFlag>,
}

/// One token's traders on one chain, an element of the `GET /v1/traders` response.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiTraderSeries {
    /// Chain the token trades on.
    pub chain: SpotChain,
    /// Token address.
    pub address: String,
    /// Window the figures cover.
    pub window: TraderWindow,
    /// Whether the chain's history holds every figure of this token in the window. When `false`,
    /// `traders` is empty, and that says nothing about the token's traders.
    /// The check uses the token's stored launch time.
    pub window_covered: bool,
    /// Traders on this page, largest realized profit first.
    pub traders: Vec<UiSpotTrader>,
    /// The cursor of this series' next page when `hasMore` is `true`; `null` on its last page.
    pub next_cursor: Option<String>,
    /// Whether this series has another page. The pages end at rank 1000.
    pub has_more: bool,
}
