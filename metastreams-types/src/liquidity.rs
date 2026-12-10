//! The liquidity object: `UiSpotLiquidity`, one pool liquidity add or remove, and the query of
//! `GET /v1/liquidity`.

use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use crate::address::MultiChainAddress;
use crate::chain::SpotChain;
use crate::decimal::Decimal;
use crate::money::UiMoney;
use crate::time::UnixMilliseconds;

/// Events per token when a read names no `limit`.
pub const LIQUIDITY_LIMIT_DEFAULT: u32 = 20;

/// Most events one token's page holds.
pub const LIQUIDITY_LIMIT_MAX: u32 = 100;

/// Query for `GET /v1/liquidity`.
#[derive(Debug, Clone, Serialize, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LiquiditySeriesQuery {
    /// Token addresses, CSV; 1 to 10. Each reads on every chain in scope of its address family.
    #[serde(with = "crate::csv::tokens")]
    #[param(value_type = String, example = "So11111111111111111111111111111111111111112")]
    pub tokens: Vec<MultiChainAddress>,
    /// Chains to scope to, CSV of the chain slugs. Absent means every spot chain.
    #[serde(default, with = "crate::csv::chains", skip_serializing_if = "Option::is_none")]
    #[param(value_type = Option<String>, example = "solana,bsc")]
    pub chains: Option<Vec<SpotChain>>,
    /// Keep one liquidity provider's events. Its address must share the format of every token.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[param(value_type = Option<String>, example = "9xQeWvG816bUx9EPjHmaT23yvVM2ZWbrrpZb9PusVFin")]
    pub provider: Option<MultiChainAddress>,
    /// Events per token, clamped to 1-100; 20 when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[param(minimum = 1, maximum = 100)]
    pub limit: Option<u32>,
    /// A series' `nextCursor`, to read its next page. `tokens` names that series' token. `chains`
    /// names its chain when the token's address family spans several.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
}

impl LiquiditySeriesQuery {
    /// Events per token, clamped to `1..=`[`LIQUIDITY_LIMIT_MAX`].
    #[must_use]
    pub fn limit(&self) -> u32 {
        self.limit.unwrap_or(LIQUIDITY_LIMIT_DEFAULT).clamp(1, LIQUIDITY_LIMIT_MAX)
    }
}

/// Whether liquidity entered or left a pool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum LiquidityKind {
    /// Liquidity added to the pool.
    Add,
    /// Liquidity removed from the pool.
    Remove,
}

/// One liquidity add or remove on a token's pool.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiSpotLiquidity {
    /// Stable identity for this event, opaque to the caller. One transaction can hold several
    /// events, so it is not a transaction hash.
    pub id: String,
    /// Chain the event landed on.
    pub chain: SpotChain,
    /// The token the query named.
    pub token: String,
    /// Wallet that added or removed the liquidity.
    pub provider: String,
    /// On-chain transaction hash.
    pub transaction_hash: String,
    /// Add or remove.
    pub side: LiquidityKind,
    /// Pool the reserves moved in.
    pub pool: String,
    /// DEX venue the pool trades on.
    pub dex: String,
    /// Token units moved. Unsigned: `side` carries the direction.
    #[schema(value_type = Decimal, examples("1250.5"))]
    pub amount: Decimal,
    /// Value of those units when the event landed.
    pub volume: UiMoney,
    /// When the event landed on chain.
    pub timestamp: UnixMilliseconds,
}

/// One token's liquidity events on one chain, newest first, an element of the
/// `GET /v1/liquidity` response.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiLiquiditySeries {
    /// Chain the token trades on.
    pub chain: SpotChain,
    /// Token address.
    pub address: String,
    /// Events on this page, newest first.
    pub events: Vec<UiSpotLiquidity>,
    /// The cursor of this series' next page when `hasMore` is `true`; `null` on its last page.
    pub next_cursor: Option<String>,
    /// Whether this series has another page.
    pub has_more: bool,
}
