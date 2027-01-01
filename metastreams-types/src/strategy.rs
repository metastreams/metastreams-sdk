//! The strategy object, its create body and its read.
//! <https://docs.metastreams.io> documents the strategies contract.

use serde::{Deserialize, Serialize};
use utoipa::openapi::Object;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::address::MultiChainAddress;
use crate::chain::{SpotChain, de};
use crate::condition::Condition;
use crate::decimal::Decimal;
use crate::order::{OrderLifecycle, OrderSide};
use crate::schema::{enum_values, open_enumeration};
use crate::time::UnixMilliseconds;

/// The body of `POST /v1/strategies`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreateStrategy {
    /// The chain its orders trade on.
    #[serde(deserialize_with = "de::order_body")]
    pub chain: SpotChain,
    /// The wallet that trades and signs.
    #[schema(value_type = String)]
    pub wallet_address: MultiChainAddress,
    /// Whether its orders buy or sell.
    pub side: OrderSide,
    /// The token its orders trade. Absent trades the token of the record that met the condition.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<String>)]
    pub token_address: Option<MultiChainAddress>,
    /// What each order trades.
    pub amount: StrategyAmount,
    /// What fires it.
    pub condition: Condition,
    /// How it fires again. Absent fires once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat: Option<StrategyRepeat>,
    /// The largest drop below its quote that a swap accepts, in basis points.
    pub slippage_bps: u16,
    /// The priority fee of each swap, in the native coin. Absent is `0`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<String>)]
    pub priority_fee_native: Option<Decimal>,
    /// The validator tip of each swap, in the native coin. Absent is `0.001` on Solana, and `0`
    /// on every other chain.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<String>)]
    pub validator_tip_native: Option<Decimal>,
    /// When a strategy that is still open closes as expired. Absent means it never expires.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<UnixMilliseconds>,
}

/// What each order of a strategy trades.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum StrategyAmount {
    /// A buy spends the same amount each time.
    Fixed {
        /// The native coin it spends, in whole coins.
        #[schema(value_type = String, examples("0.1"))]
        native: Decimal,
    },
    /// A buy spends a share of the trade that met the condition. Only `trades` states one.
    #[serde(rename_all = "camelCase")]
    OfTrade {
        /// The share of the trade's native amount, in percent, above 0 and at most 1,000.
        #[schema(value_type = String, examples("50"))]
        pct: Decimal,
        /// The least it spends, in whole native coins.
        #[schema(value_type = String, examples("0.1"))]
        min_native: Decimal,
        /// The most it spends, in whole native coins.
        #[schema(value_type = String, examples("2"))]
        max_native: Decimal,
    },
    /// A sell sells a share of the wallet's holding.
    Percentage {
        /// The share, in percent, from 1 to 100.
        #[schema(value_type = String, examples("100"))]
        pct: Decimal,
    },
}

/// How a strategy fires again.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StrategyRepeat {
    /// What fires it at most once.
    pub per: RepeatPer,
    /// The most that its buys spend together, in the native coin. Required on a buy, and refused on
    /// a sell.
    #[serde(default)]
    #[schema(value_type = Option<String>)]
    pub total_budget_native: Option<Decimal>,
    /// The most that its buys of one token spend together, in the native coin.
    #[serde(default)]
    #[schema(value_type = Option<String>)]
    pub max_per_token_native: Option<Decimal>,
}

/// What fires a strategy at most once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum RepeatPer {
    /// Each token that a record names.
    Token,
    /// Each trade. Only `trades` states one.
    Trade,
}

/// A strategy's status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum StrategyStatus {
    /// The strategy can still fire.
    Open,
    /// The strategy fires once, and it fired.
    Completed,
    /// The organization cancelled the strategy, or an operator disabled its feature.
    Cancelled,
    /// `expiresAt` passed while the strategy was open.
    Expired,
    /// A status this build does not name. Read-only: the server never sends it.
    #[serde(other, skip_serializing)]
    Unknown,
}

/// How many fires a strategy skipped, by reason. A skipped fire places no order.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct StrategySkips {
    /// The buy did not fit `totalBudgetNative`.
    pub budget: u64,
    /// The buy did not fit `maxPerTokenNative`.
    pub max_per_token: u64,
    /// The strategy held 50 open orders, or the fire was over 50 in one second.
    pub in_flight_limit: u64,
}

/// The strategy object.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Strategy {
    /// The strategy's UUID. The server derives it from the idempotency key.
    #[schema(value_type = String, examples("8c1d2e3f-4a5b-5c6d-9e7f-0a1b2c3d4e5f"))]
    pub id: Uuid,
    /// The chain its orders trade on.
    pub chain: SpotChain,
    /// The wallet that trades.
    #[schema(value_type = String)]
    pub wallet_address: MultiChainAddress,
    /// Whether its orders buy or sell.
    pub side: OrderSide,
    /// The token its orders trade. `null` trades the token of the record that met the condition.
    #[schema(value_type = Option<String>)]
    pub token_address: Option<MultiChainAddress>,
    /// What each order trades.
    pub amount: StrategyAmount,
    /// What fires it, as it was placed.
    pub condition: Condition,
    /// How it fires again. `null` fires once.
    pub repeat: Option<StrategyRepeat>,
    /// The largest drop below its quote that a swap accepts, in basis points.
    pub slippage_bps: u16,
    /// The priority fee of each swap, in the native coin.
    #[schema(value_type = String)]
    pub priority_fee_native: Decimal,
    /// The validator tip of each swap, in the native coin.
    #[schema(value_type = String)]
    pub validator_tip_native: Decimal,
    /// When a strategy that is still `open` closes as `expired`. `null` means it never expires.
    pub expires_at: Option<UnixMilliseconds>,
    /// The strategy's status.
    #[schema(schema_with = open_strategy_status)]
    pub status: StrategyStatus,
    /// The fires it skipped.
    pub skips: StrategySkips,
    /// When the strategy was placed.
    pub created_at: UnixMilliseconds,
    /// When its status last changed.
    pub updated_at: UnixMilliseconds,
}

/// The query of `GET /v1/strategies`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StrategiesQuery {
    /// Strategy ids, CSV; 1 to 100.
    #[serde(default, with = "crate::csv", skip_serializing_if = "Option::is_none")]
    #[param(value_type = Option<String>)]
    pub strategies: Option<Vec<Uuid>>,
    /// `open`, or `closed` for every other status. Absent reads both.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lifecycle: Option<OrderLifecycle>,
    /// Strategies per page, clamped to 1-100; 50 when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[param(minimum = 1, maximum = 100)]
    pub limit: Option<u32>,
    /// Opaque cursor from the previous page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
}

/// One page of `GET /v1/strategies`, newest first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct StrategyList {
    /// The strategies on this page.
    pub strategies: Vec<Strategy>,
    /// The cursor of the next page. `null` on the last page.
    pub next_cursor: Option<String>,
    /// Whether another page follows.
    pub has_more: bool,
}

fn open_strategy_status() -> Object {
    open_enumeration(
        "The strategy's status. This is an open enumeration: keep a value you do not recognize.",
        enum_values::<StrategyStatus>(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    use serde_json::json;

    #[test]
    fn each_amount_reads_and_writes_as_the_guide_shows_it() {
        for amount in [
            json!({ "kind": "fixed", "native": "0.1" }),
            json!({ "kind": "ofTrade", "pct": "50", "minNative": "0.1", "maxNative": "2" }),
            json!({ "kind": "percentage", "pct": "100" }),
        ] {
            let read: StrategyAmount = serde_json::from_value(amount.clone()).expect("an amount");
            assert_eq!(serde_json::to_value(read).expect("it writes"), amount);
        }
        let extra = json!({ "kind": "fixed", "native": "0.1", "pct": "5" });
        assert!(serde_json::from_value::<StrategyAmount>(extra).is_err());
        let status: StrategyStatus = serde_json::from_str("\"paused\"").expect("an open enum");
        assert_eq!(status, StrategyStatus::Unknown);
    }
}
