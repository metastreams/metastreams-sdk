//! Search — the kinds and sorts a query names, and the kind-tagged hits it returns.

use serde::{Deserialize, Serialize};
use strum::IntoStaticStr;
use utoipa::{IntoParams, ToSchema};

use crate::chain::{SpotChain, de};
use crate::token::UiSpotToken;
use crate::trade::UiWalletIdentity;

/// Hits returned when a search names no `limit`.
pub const SEARCH_LIMIT_DEFAULT: u32 = 10;

/// Most hits one search may return.
pub const SEARCH_LIMIT_MAX: u32 = 20;

/// Query params for `GET /v1/search`.
#[derive(Debug, Clone, Serialize, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AssetSearchQuery {
    /// Search text: a symbol, a name, a pasted token, pool or wallet address, or a wallet
    /// identity name. A leading `@` searches wallet names alone, unless `kind=spotToken`.
    pub q: String,
    /// Scope hits to one asset kind. Omit to search every kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[param(example = "spotToken")]
    pub kind: Option<SearchKind>,
    /// Scope hits to one chain. Omit to search every served chain.
    #[serde(default, deserialize_with = "de::optional", skip_serializing_if = "Option::is_none")]
    #[param(example = "bsc")]
    pub chain: Option<SpotChain>,
    /// Scope hits to these chains, CSV of the chain slugs. Omit to search every served
    /// chain. Combined with `chain` when both are set.
    #[serde(
        default,
        serialize_with = "crate::csv::serialize",
        deserialize_with = "de::csv",
        skip_serializing_if = "Option::is_none"
    )]
    #[param(value_type = Option<String>, example = "robinhood,bsc")]
    pub chains: Option<Vec<SpotChain>>,
    /// Hits returned, clamped to 1-20; 10 when absent. The wallets of a pasted address can
    /// exceed it.
    #[serde(default = "default_search_limit")]
    #[param(default = 10, minimum = 1, maximum = 20)]
    pub limit: u32,
    /// Scope hits to tokens that have left their launchpad (`true`) or have not (`false`).
    /// `false` also admits tokens that never launched through one. Needs `kind=spotToken`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub graduated: Option<bool>,
    /// Order hits by this attribute over the whole candidate set, instead of by relevance.
    /// An attribute other than `relevance` needs `kind=spotToken`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[param(example = "volume24h")]
    pub sort_by: Option<SearchSortField>,
    /// Direction for `sortBy`; `desc` when omitted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort_direction: Option<SearchSortDirection>,
    /// `true` leaves wash trades out of each token's volumes and trade counts. The ranking volume
    /// leaves them out too. `sortBy=volume24h` with `sortDirection=asc` still picks
    /// its page by whole volume.
    /// A wallet that trades a pool against itself makes wash trades. So does a transaction that
    /// buys and sells the same amount of a token. For known tokens and tokenized stocks, only a
    /// transaction that does so across pools counts. `false` when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[param(example = false)]
    pub exclude_wash: Option<bool>,
}

impl AssetSearchQuery {
    /// A search for `q` with every other parameter at its default.
    #[must_use]
    pub fn new(q: impl Into<String>) -> Self {
        Self {
            q: q.into(),
            kind: None,
            chain: None,
            chains: None,
            limit: SEARCH_LIMIT_DEFAULT,
            graduated: None,
            sort_by: None,
            sort_direction: None,
            exclude_wash: None,
        }
    }

    /// Hits returned, clamped to `1..=`[`SEARCH_LIMIT_MAX`].
    #[must_use]
    pub fn limit(&self) -> u32 {
        self.limit.clamp(1, SEARCH_LIMIT_MAX)
    }

    /// The chains in scope, from `chain` and `chains` together; empty means every chain.
    #[must_use]
    pub fn chains(&self) -> Vec<SpotChain> {
        let mut chains: Vec<SpotChain> = self.chain.into_iter().collect();
        for chain in self.chains.iter().flatten() {
            if !chains.contains(chain) {
                chains.push(*chain);
            }
        }
        chains
    }
}

/// The asset kinds a search can be scoped to. Metastreams is spot only, so both are spot kinds.
#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum SearchKind {
    /// A spot token.
    SpotToken,
    /// A wallet.
    SpotWallet,
}

/// Sort field for search results.
#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq, IntoStaticStr, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum SearchSortField {
    /// Relevance to the text, the default.
    Relevance,
    /// 24h trading volume in USD.
    Volume24h,
    /// Market cap in USD.
    MarketCap,
    /// Pool liquidity in USD.
    Liquidity,
    /// Creation time.
    CreatedAt,
}

/// Sort direction.
#[derive(
    Debug, Default, Serialize, Deserialize, Clone, Copy, PartialEq, Eq, IntoStaticStr, ToSchema,
)]
#[serde(rename_all = "lowercase")]
#[strum(serialize_all = "lowercase")]
pub enum SearchSortDirection {
    /// Smallest first.
    Asc,
    /// Largest first.
    #[default]
    Desc,
}

/// One search hit. `GET /v1/search` answers an array of them. Tokens keep the order of
/// `sortBy`, or of relevance when it is absent.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum UiAssetSearchHit {
    /// A spot token in the shape of `GET /v1/tokens`, with the same fill for a wrapped gas token.
    SpotToken(Box<UiSpotToken>),
    /// A wallet.
    SpotWallet(UiSpotSearchWallet),
    /// A hit kind this build does not name. Read-only: the server never sends it.
    #[serde(other, skip_serializing)]
    Unknown,
}

/// One wallet hit — the same identity a holders row carries.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiSpotSearchWallet {
    /// Chain the wallet lives on.
    pub chain: SpotChain,
    /// Wallet address on `chain`.
    pub address: String,
    /// Who the wallet is, one entry per source that named it; empty when no source did.
    pub identities: Vec<UiWalletIdentity>,
}

const fn default_search_limit() -> u32 {
    SEARCH_LIMIT_DEFAULT
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(json: serde_json::Value) -> AssetSearchQuery {
        serde_json::from_value(json).expect("deserializes")
    }

    #[test]
    fn chain_and_chains_combine_without_repeats() {
        let query = query(
            serde_json::json!({ "q": "bonk", "chain": "elysium", "chains": "robinhood, elysium" }),
        );

        assert_eq!(query.chains(), [SpotChain::Elysium, SpotChain::Robinhood]);
    }

    #[test]
    fn an_unknown_hit_kind_reads_as_unknown() {
        let hit: UiAssetSearchHit =
            serde_json::from_str(r#"{"kind":"perpsMarket","symbol":"BTC"}"#).expect("parses");
        assert!(matches!(hit, UiAssetSearchHit::Unknown));
    }
}
