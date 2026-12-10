//! The RWA read: each real-world asset with every token and HIP-3 perp market that tracks it.
//! <https://docs.metastreams.io> documents `GET /v1/rwa`.

use serde::{Deserialize, Serialize};
use strum::{Display, EnumString};
use utoipa::{IntoParams, ToSchema};

use crate::chain::SpotChain;
use crate::perps::UiHyperliquidFundingRate;
use crate::token::UiSpotToken;

/// Underlyings per page when a read names no `limit`.
pub const RWA_LIMIT_DEFAULT: u32 = 20;
/// The largest page, and the most underlyings one read names.
pub const RWA_LIMIT_MAX: u32 = 50;

/// Query for `GET /v1/rwa`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RwaQuery {
    /// Underlyings to read, CSV, 1 to 50, in any letter case. When absent, the read pages through every
    /// underlying.
    #[serde(default, with = "crate::csv", skip_serializing_if = "Option::is_none")]
    #[param(value_type = Option<String>, example = "TSLA,SP500")]
    pub underlyings: Option<Vec<String>>,
    /// Asset classes to keep, CSV. Absent keeps every class.
    #[serde(default, with = "crate::csv", skip_serializing_if = "Option::is_none")]
    #[param(value_type = Option<String>, example = "stock,etf")]
    pub asset_classes: Option<Vec<AssetClass>>,
    /// Issuers whose tokens to keep, CSV, such as `xStocks,Ondo`. Absent keeps every issuer.
    #[serde(default, with = "crate::csv", skip_serializing_if = "Option::is_none")]
    #[param(value_type = Option<String>, example = "xStocks,Ondo")]
    pub issuers: Option<Vec<String>>,
    /// Chains whose tokens to keep, CSV of the chain slugs. Absent means every spot chain.
    #[serde(default, with = "crate::csv::chains", skip_serializing_if = "Option::is_none")]
    #[param(value_type = Option<String>, example = "solana,bsc")]
    pub chains: Option<Vec<SpotChain>>,
    /// Lists to fill, CSV: `tokens`, `perps`. Absent fills both.
    #[serde(default, with = "crate::csv", skip_serializing_if = "Option::is_none")]
    #[param(value_type = Option<String>, example = "tokens,perps")]
    pub include: Option<Vec<RwaInclude>>,
    /// Underlyings per page, clamped to 1-50; 20 when absent.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[param(minimum = 1, maximum = 50)]
    pub limit: Option<u32>,
    /// Opaque cursor from the previous page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
}

impl RwaQuery {
    /// Underlyings per page, clamped to `1..=`[`RWA_LIMIT_MAX`].
    #[must_use]
    pub fn limit(&self) -> u32 {
        self.limit.unwrap_or(RWA_LIMIT_DEFAULT).clamp(1, RWA_LIMIT_MAX)
    }

    /// Whether the read fills `list`.
    #[must_use]
    pub fn includes(&self, list: RwaInclude) -> bool {
        self.include.as_ref().is_none_or(|lists| lists.contains(&list))
    }
}

/// A list of an underlying that the `include` parameter names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Display, EnumString, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[strum(serialize_all = "lowercase")]
pub enum RwaInclude {
    /// The tokens of every issuer.
    Tokens,
    /// The HIP-3 perp markets.
    Perps,
}

/// The kind of real-world asset an underlying is.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, Display, EnumString,
)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum AssetClass {
    /// A share of one company that an exchange lists.
    Stock,
    /// An exchange-traded fund, leveraged ones included.
    Etf,
    /// A market index or a basket of shares, such as the S&P 500.
    Index,
    /// A raw material or its price, such as gold, crude oil or GPU rent.
    Commodity,
    /// A currency against the US dollar.
    Fx,
    /// An interest rate or a government bond.
    Rate,
    /// A share of a company that no exchange lists.
    Private,
}

/// A page of real-world assets (`GET /v1/rwa`).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiRwaPage {
    /// The underlyings on this page. They follow request order when the read names them, else
    /// alphabetical order.
    pub underlyings: Vec<UiRwaUnderlying>,
    /// Cursor for the next page; `null` on the last page.
    pub next_cursor: Option<String>,
    /// Whether a next page exists.
    pub has_more: bool,
}

/// One real-world asset, with every token and HIP-3 perp market that tracks it.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiRwaUnderlying {
    /// The asset, in upper case. A share's ticker, such as `NVDA`, or a name, such as `SP500`.
    pub underlying: String,
    /// The kind of asset.
    pub asset_class: AssetClass,
    /// Each issuer's token on each chain in scope. Empty when `include` leaves out `tokens`.
    pub tokens: Vec<UiRwaToken>,
    /// Each HIP-3 perp market on the asset. Empty when `include` leaves out `perps`.
    pub perps: Vec<UiHyperliquidFundingRate>,
}

/// One issuer's token of an underlying on one chain.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiRwaToken {
    /// The chain the token lives on.
    pub chain: SpotChain,
    /// The token's address: lower case on EVM, base58 on Solana.
    pub address: String,
    /// The issuer that mints the token, such as `xStocks` or `Ondo`.
    pub issuer: String,
    /// The token as `GET /v1/tokens` serves it; `null` when no data on it exists yet.
    pub token: Option<UiSpotToken>,
}
