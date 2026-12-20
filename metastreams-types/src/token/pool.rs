//! [`UiTokenPool`], one of the token's top pools, and the asset it quotes in.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::decimal::Decimal;
use crate::money::UiMoney;

/// One of a token's top pools.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiTokenPool {
    /// Pool address; the `pool` parameter of the candles endpoint.
    pub pool: String,
    /// Venue the pool trades on.
    pub dex: String,
    /// The asset the pool quotes the token in; `null` until a swap names it.
    pub quote: Option<UiPoolQuote>,
    /// Pool liquidity.
    pub liquidity: UiMoney,
    /// Trade volume over the trailing 24 hours. It is `null` when the pool has no measured volume.
    pub volume_24h: Option<UiMoney>,
    /// The pool's two reserves in USD; `None` without a reserve reading.
    #[serde(skip)]
    pub reserves: Option<UiPoolReserves>,
}

/// A pool's two reserves, each valued in USD.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiPoolReserves {
    /// The token reserve at the pool's USD price.
    pub token_usd: Decimal,
    /// The quote reserve in USD.
    pub quote_usd: Decimal,
}

/// The asset a pool quotes its token in.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiPoolQuote {
    /// Quote asset's address.
    pub address: String,
    /// Quote asset's display symbol; `null` where none is known.
    pub symbol: Option<String>,
}
