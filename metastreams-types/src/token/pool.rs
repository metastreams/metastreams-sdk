//! [`UiTokenPool`], one of the token's top pools, and the asset it quotes in.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::decimal::Decimal;
use crate::money::UiMoney;

/// One of a token's top pools.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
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
    /// The USD value of the quote asset the pool holds; never on the wire, so a pool the SDK reads holds `None`.
    #[serde(skip)]
    pub held_quote_usd: Option<Decimal>,
    /// Whether the pool has no price, so its token reserve has no USD value; never on the wire.
    #[serde(skip)]
    pub unpriced: bool,
    /// The pool's own price of the token; never on the wire, so a pool the SDK reads holds `None`.
    #[serde(skip)]
    pub price: Option<UiMoney>,
}

/// Equality leaves out `price`, `unpriced` and `held_quote_usd`, which no wire carries.
/// A change to one of them alone therefore sends no stream update.
impl PartialEq for UiTokenPool {
    fn eq(&self, other: &Self) -> bool {
        let Self {
            pool,
            dex,
            quote,
            liquidity,
            volume_24h,
            reserves,
            held_quote_usd: _,
            unpriced: _,
            price: _,
        } = self;
        *pool == other.pool
            && *dex == other.dex
            && *quote == other.quote
            && *liquidity == other.liquidity
            && *volume_24h == other.volume_24h
            && *reserves == other.reserves
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The pool price is off the wire. The JSON omits it, and equality ignores it.
    #[test]
    fn the_pool_price_reaches_no_wire_and_no_comparison() {
        let plain = UiTokenPool {
            pool: "pool".to_owned(),
            dex: "raydium".to_owned(),
            quote: None,
            liquidity: UiMoney::priced(Decimal::ONE, Decimal::ONE),
            volume_24h: None,
            reserves: None,
            held_quote_usd: None,
            unpriced: false,
            price: None,
        };
        let priced = UiTokenPool {
            price: Some(UiMoney::priced(Decimal::ONE, Decimal::ONE)),
            ..plain.clone()
        };

        assert_eq!(priced, plain);
        assert_eq!(
            serde_json::to_string(&priced).expect("serializes"),
            serde_json::to_string(&plain).expect("serializes")
        );
    }
}
