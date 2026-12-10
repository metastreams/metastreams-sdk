//! The fast swap object: one swap, decoded from its log before the API processes its block.
//! <https://docs.metastreams.io/streams/overview> documents the `spot.swaps` channel.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::address::MultiChainAddress;
use crate::chain::{SpotChain, de};
use crate::decimal::Decimal;
use crate::money::UiMoney;
use crate::time::UnixMilliseconds;
use crate::trade::TradeDirection;

/// `spot.swaps` filter: the swaps to send. Every key narrows the set.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FastSwapsFilter {
    /// Chains to keep; empty keeps every spot chain.
    #[serde(default, deserialize_with = "de::list", skip_serializing_if = "Vec::is_empty")]
    pub chains: Vec<SpotChain>,
    /// Pool contracts to keep; empty keeps every pool.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pools: Vec<MultiChainAddress>,
    /// Tokens to keep, on either side of the pair; empty keeps every token.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tokens: Vec<MultiChainAddress>,
}

/// One swap, decoded from its log before the API processes its block.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiFastSwap {
    /// Chain the swap is on.
    pub chain: SpotChain,
    /// Block that holds the swap; on Solana, its slot.
    pub block_number: u64,
    /// Hash of that block; on Solana, whose row carries none, the transaction's signature.
    pub block_hash: String,
    /// Transaction that holds the swap.
    pub tx_hash: String,
    /// The transaction's position in its block.
    pub tx_index: u64,
    /// The swap's log position in its block; on Solana, its place in the transaction.
    pub log_index: u64,
    /// `true` when a reorg removed the swap's block, so the swap did not happen.
    /// Always `false` on Solana.
    pub removed: bool,
    /// The pool contract, or the singleton manager that holds the pool.
    pub pool: String,
    /// The pool's id inside its manager; `null` for a pool that is its own contract.
    pub pool_id: Option<String>,
    /// The venue that deployed the pool; `null` when the API has no record of it.
    pub dex: Option<String>,
    /// Whether the API proved the pool belongs to `dex`. A new pool's first swaps are `false`.
    pub proven: bool,
    /// The pair's first token; `null` until the API has read the pool.
    /// On EVM, the zero address is the gas asset.
    pub token0: Option<String>,
    /// The pair's second token.
    pub token1: Option<String>,
    /// The pool's net change of `token0`, in raw units. Positive means the pool received it.
    /// On Solana, the trader's leg, which a fee taken in transit makes differ from the pool's change.
    #[schema(value_type = String, examples("-1000000000000000000"))]
    pub amount0_raw: String,
    /// The pool's net change of `token1`, in raw units; see `amount0Raw`.
    #[schema(value_type = String, examples("2500000"))]
    pub amount1_raw: String,
    /// The account that called the pool; on Solana, the trader.
    pub sender: String,
    /// The account the output went to; `null` when the log names none.
    pub recipient: Option<String>,
    /// The pool's price after the swap, as a Q64.96 square root; `null` on a constant-product pair.
    pub sqrt_price_x96: Option<String>,
    /// The pool's tick after the swap; `null` on a constant-product pair.
    pub tick: Option<i32>,
    /// The swap as a trade; `null` until the API knows the pool's tokens and their decimals.
    pub trade: Option<UiFastSwapTrade>,
    /// When the API first saw the swap: its EVM log, or its Solana transaction.
    pub observed_at: UnixMilliseconds,
}

/// A fast swap read as a trade of its base token, priced from the swap's own rate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiFastSwapTrade {
    /// The token the swap prices. The pair's other token is the quote.
    pub base_token: String,
    /// Whether the trader bought or sold the base token.
    pub side: TradeDirection,
    /// `token0`'s decimals.
    pub decimals0: u8,
    /// `token1`'s decimals.
    pub decimals1: u8,
    /// `amount0Raw` in whole tokens.
    #[schema(value_type = Decimal)]
    pub amount0: Decimal,
    /// `amount1Raw` in whole tokens.
    #[schema(value_type = Decimal)]
    pub amount1: Decimal,
    /// The base token the swap moved, in whole tokens.
    #[schema(value_type = Decimal)]
    pub base_amount: Decimal,
    /// One whole base token, in the quote token; `null` when the swap moved none.
    #[schema(value_type = Option<Decimal>)]
    pub price_quote: Option<Decimal>,
    /// One whole base token; `null` while the quote has no price in the gas asset.
    pub price: Option<UiMoney>,
    /// The swap's value; `null` while the quote has no price in the gas asset.
    pub value: Option<UiMoney>,
    /// One whole `token0`; `null` while it is unpriced.
    pub token0_price: Option<UiMoney>,
    /// One whole `token1`; `null` while it is unpriced.
    pub token1_price: Option<UiMoney>,
    /// One whole `token0` in USD at the pool's price after the swap; `null` on an EVM
    /// constant-product pair, or while the quote has no USD price.
    #[schema(value_type = Option<Decimal>)]
    pub token0_pool_price_usd: Option<Decimal>,
    /// One whole `token1` in USD at the pool's price after the swap.
    #[schema(value_type = Option<Decimal>)]
    pub token1_pool_price_usd: Option<Decimal>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_filter_refuses_an_unknown_chain_or_key_and_takes_an_empty_object() {
        for json in [serde_json::json!({ "chains": ["eth"] }), serde_json::json!({ "wallets": [] })]
        {
            assert!(serde_json::from_value::<FastSwapsFilter>(json.clone()).is_err(), "{json}");
        }
        let every = serde_json::from_value::<FastSwapsFilter>(serde_json::json!({}));
        assert_eq!(every.expect("{} keeps every swap"), FastSwapsFilter::default());
    }
}
