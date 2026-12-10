//! The order object, its create body and its read.
//! <https://docs.metastreams.io> documents the orders contract.

use serde::{Deserialize, Serialize};
use utoipa::openapi::Object;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::address::MultiChainAddress;
use crate::chain::SpotChain;
use crate::decimal::Decimal;
use crate::schema::{enum_values, open_enumeration};
use crate::time::UnixMilliseconds;

/// What fires an order, and on which side it trades.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum OrderType {
    /// Buys once the market cap rises to the trigger or above it.
    LimitBuyAbove,
    /// Buys once the market cap falls to the trigger or below it.
    LimitBuyBelow,
    /// Sells once the market cap rises to the trigger or above it.
    TakeProfit,
    /// Sells once the market cap falls to the trigger or below it.
    StopLoss,
    /// Swaps on a schedule.
    Dca,
    /// A type this build does not name. Read-only: the server never sends it.
    #[serde(other, skip_serializing)]
    Unknown,
}

/// Whether an order buys or sells its token.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum OrderSide {
    /// Spends the native coin on the token.
    Buy,
    /// Spends the token for the native coin.
    Sell,
}

/// How `amount.value` reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum AmountKind {
    /// The native coin one swap of a buy spends, in whole coins.
    Absolute,
    /// The share of the wallet's holding one swap of a sell sells, from 1 to 100.
    Percentage,
    /// The tokens one swap of a sell sells, in whole tokens.
    Tokens,
}

/// What one swap of an order trades.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OrderAmount {
    /// How `value` reads.
    pub kind: AmountKind,
    /// The amount.
    #[schema(value_type = String, examples("0.5"))]
    pub value: Decimal,
}

/// A DCA order's schedule, as a create names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DcaScheduleInput {
    /// How many swaps the order runs, from 1 to 100.
    pub total_swaps: u16,
    /// The time from one swap to the next, from 60,000 to 2,592,000,000 milliseconds.
    pub interval_ms: u64,
}

/// A DCA order's schedule, as the order object serves it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DcaSchedule {
    /// How many swaps the order runs.
    pub total_swaps: u16,
    /// The swaps not yet started.
    pub remaining_swaps: u16,
    /// The time from one swap to the next, in milliseconds.
    pub interval_ms: u64,
}

/// The body of `POST /v1/orders`, which places an order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreateOrder {
    /// What fires the order.
    pub order_type: OrderType,
    /// The side of a `dca`. A limit type names its own side and takes none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side: Option<OrderSide>,
    /// The chain the order trades on.
    pub chain: SpotChain,
    /// The wallet that trades and signs.
    #[schema(value_type = String)]
    pub wallet_address: MultiChainAddress,
    /// The token the order buys or sells against the chain's native coin.
    #[schema(value_type = String)]
    pub token_address: MultiChainAddress,
    /// What one swap trades.
    pub amount: OrderAmount,
    /// The market cap, in USD, that fires a limit type. A `dca` takes none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<String>)]
    pub trigger_market_cap_usd: Option<Decimal>,
    /// The schedule of a `dca`. A limit type takes none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule: Option<DcaScheduleInput>,
    /// The largest drop below its quote that a swap accepts, in basis points.
    pub slippage_bps: u16,
    /// The token price a limit type expects, in native coin per whole token.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<String>)]
    pub target_price_native: Option<Decimal>,
    /// The priority fee of each swap, in the native coin. Absent is `0`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<String>)]
    pub priority_fee_native: Option<Decimal>,
    /// The validator tip of each swap, in the native coin. Absent is `0.001` on Solana, and `0`
    /// on every other chain.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<String>)]
    pub validator_tip_native: Option<Decimal>,
    /// When an order that is still open closes as expired. Absent means it never expires.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<UnixMilliseconds>,
}

/// An order's status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum OrderStatus {
    /// The order can still fire.
    Open,
    /// Every swap the order planned filled.
    Filled,
    /// A swap the order planned did not fill.
    Failed,
    /// The organization cancelled the order, or an operator disabled its feature.
    Cancelled,
    /// `expiresAt` passed while the order was open.
    Expired,
    /// A status this build does not name. Read-only: the server never sends it.
    #[serde(other, skip_serializing)]
    Unknown,
}

/// Why a swap did not fill.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum FailureKind {
    /// No signer answered.
    SignerUnavailable,
    /// The signer refused the request.
    SignatureRefused,
    /// Metastreams refused the signed transaction.
    SignatureInvalid,
    /// No route trades the pair.
    NoRoute,
    /// The swap could not be priced or built.
    QuoteUnavailable,
    /// No engine took the signed swap, so nothing was sent.
    EngineUnavailable,
    /// The quote missed the order's target price.
    TargetPriceMissed,
    /// The swap would receive less than its slippage allows.
    SlippageExceeded,
    /// The wallet holds too little of what the swap spends.
    InsufficientBalance,
    /// The wallet holds too little of the native coin for the fees.
    InsufficientGas,
    /// The transaction landed and reverted.
    Reverted,
    /// The transaction was sent and did not confirm in time.
    Unconfirmed,
    /// Metastreams failed before it sent the swap.
    Internal,
    /// A kind this build does not name. Read-only: the server never sends it.
    #[serde(other, skip_serializing)]
    Unknown,
}

/// What a failed swap did on chain.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum FailureOutcome {
    /// No transaction reached the chain.
    NotSent,
    /// The transaction landed and reverted, so it traded nothing.
    Reverted,
    /// The transaction was sent, and its result is not known. It can still trade.
    Unknown,
    /// An outcome this build does not name. Read-only: the server never sends it.
    #[serde(other, skip_serializing)]
    Unnamed,
}

/// Why a swap did not fill, and what it did on chain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SwapFailure {
    /// Why the swap did not fill.
    #[schema(schema_with = open_failure_kind)]
    pub kind: FailureKind,
    /// What the swap did on chain.
    #[schema(schema_with = open_failure_outcome)]
    pub outcome: FailureOutcome,
    /// The reason in words.
    pub message: String,
}

/// A swap of an order that ended.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct OrderSwap {
    /// The swap's UUID, as each of its sign requests names it.
    #[schema(value_type = String, examples("5f0c1b9e-6c0b-5a43-9d6e-2f1f0a7f3c11"))]
    pub swap_id: Uuid,
    /// The transaction that was sent. `null` when none was.
    pub signature: Option<String>,
    /// What a filled swap paid. `null` on a swap that did not fill.
    #[schema(value_type = Option<String>)]
    pub amount_in: Option<Decimal>,
    /// What a filled swap received. `null` on a swap that did not fill.
    #[schema(value_type = Option<String>)]
    pub amount_out: Option<Decimal>,
    /// Why the swap did not fill. `null` on a filled swap.
    pub failure: Option<SwapFailure>,
    /// When the server learned the swap's result.
    pub ended_at: UnixMilliseconds,
}

/// The order object: one order and the swaps it ran.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Order {
    /// The order's UUID. The server derives it from the idempotency key.
    #[schema(value_type = String, examples("5f0c1b9e-6c0b-5a43-9d6e-2f1f0a7f3c11"))]
    pub id: Uuid,
    /// The chain the order trades on.
    pub chain: SpotChain,
    /// The wallet that trades.
    #[schema(value_type = String)]
    pub wallet_address: MultiChainAddress,
    /// The token the order buys or sells.
    #[schema(value_type = String)]
    pub token_address: MultiChainAddress,
    /// What fires the order.
    #[schema(schema_with = open_order_type)]
    pub order_type: OrderType,
    /// Whether the order buys or sells the token.
    pub side: OrderSide,
    /// What one swap trades.
    pub amount: OrderAmount,
    /// The market cap, in USD, that fires a limit order. `null` on a `dca`.
    #[schema(value_type = Option<String>)]
    pub trigger_market_cap_usd: Option<Decimal>,
    /// A `dca`'s schedule. `null` on every other type.
    pub schedule: Option<DcaSchedule>,
    /// The largest drop below its quote that a swap accepts, in basis points.
    pub slippage_bps: u16,
    /// The token price the order expects, in native coin per whole token. `null` when the order
    /// names none.
    #[schema(value_type = Option<String>)]
    pub target_price_native: Option<Decimal>,
    /// The priority fee of each swap, in the native coin.
    #[schema(value_type = String)]
    pub priority_fee_native: Decimal,
    /// The validator tip of each swap, in the native coin.
    #[schema(value_type = String)]
    pub validator_tip_native: Decimal,
    /// When an order that is still `open` closes as `expired`. `null` means it never expires.
    pub expires_at: Option<UnixMilliseconds>,
    /// The order's status.
    #[schema(schema_with = open_order_status)]
    pub status: OrderStatus,
    /// Each swap of the order that ended, oldest first.
    pub swaps: Vec<OrderSwap>,
    /// When the server took the order.
    pub created_at: UnixMilliseconds,
    /// When the order last changed.
    pub updated_at: UnixMilliseconds,
}

/// Which statuses `GET /v1/orders` reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum OrderLifecycle {
    /// The orders that can still fire.
    Open,
    /// The orders of every other status.
    Closed,
}

/// The query of `GET /v1/orders`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OrdersQuery {
    /// Order ids, CSV; 1 to 100.
    #[serde(default, with = "crate::csv", skip_serializing_if = "Option::is_none")]
    #[param(value_type = Option<String>)]
    pub orders: Option<Vec<Uuid>>,
    /// Wallet addresses, CSV; 1 to 100.
    #[serde(
        default,
        with = "crate::csv::optional::wallets",
        skip_serializing_if = "Option::is_none"
    )]
    #[param(value_type = Option<String>, example = "9xQeWvG816bUx9EPjHmaT23yvVM2ZWbrrpZb9PusVFin")]
    pub wallets: Option<Vec<MultiChainAddress>>,
    /// Token addresses, CSV; 1 to 100.
    #[serde(
        default,
        with = "crate::csv::optional::tokens",
        skip_serializing_if = "Option::is_none"
    )]
    #[param(value_type = Option<String>, example = "JUPyiwrYJFskUPiHa7hkeR8VUtAeFoSYbKedZNsDvCN")]
    pub tokens: Option<Vec<MultiChainAddress>>,
    /// `open`, or `closed` for every other status. Absent reads both.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lifecycle: Option<OrderLifecycle>,
    /// Orders per page, 1 to 100; 50 when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[param(minimum = 1, maximum = 100)]
    pub limit: Option<u32>,
    /// Opaque cursor from the previous page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
}

/// One page of `GET /v1/orders`, newest first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct OrderList {
    /// The orders on this page.
    pub orders: Vec<Order>,
    /// The cursor of the next page. `null` on the last page.
    pub next_cursor: Option<String>,
    /// Whether another page follows.
    pub has_more: bool,
}

fn open_order_type() -> Object {
    open_enumeration(
        "What fires the order. This is an open enumeration: keep a value you do not recognize.",
        enum_values::<OrderType>(),
    )
}

fn open_order_status() -> Object {
    open_enumeration(
        "The order's status. This is an open enumeration: keep a value you do not recognize.",
        enum_values::<OrderStatus>(),
    )
}

fn open_failure_kind() -> Object {
    open_enumeration(
        "Why the swap did not fill. This is an open enumeration: keep a value you do not \
         recognize.",
        enum_values::<FailureKind>(),
    )
}

fn open_failure_outcome() -> Object {
    open_enumeration(
        "What the swap did on chain. This is an open enumeration: keep a value you do not \
         recognize.",
        enum_values::<FailureOutcome>(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_create_reads_the_documented_body() {
        let body = r#"{
            "orderType": "limitBuyBelow",
            "chain": "solana",
            "walletAddress": "9xQeWvG816bUx9EPjHmaT23yvVM2ZWbrrpZb9PusVFin",
            "tokenAddress": "JUPyiwrYJFskUPiHa7hkeR8VUtAeFoSYbKedZNsDvCN",
            "amount": { "kind": "absolute", "value": "0.5" },
            "triggerMarketCapUsd": "2000000",
            "slippageBps": 300
        }"#;

        let create: CreateOrder = serde_json::from_str(body).expect("a create");

        assert_eq!(create.order_type, OrderType::LimitBuyBelow);
        assert_eq!(create.amount.kind, AmountKind::Absolute);
        assert_eq!(create.side, None);
        let unknown = body.replace("\"slippageBps\"", "\"remainingSwaps\": 1, \"slippageBps\"");
        assert!(serde_json::from_str::<CreateOrder>(&unknown).is_err(), "an unknown field");
    }

    #[test]
    fn a_reader_keeps_a_status_or_failure_it_does_not_know() {
        let status: OrderStatus = serde_json::from_str("\"paused\"").expect("an open enum");
        assert_eq!(status, OrderStatus::Unknown);
        let kind: FailureKind = serde_json::from_str("\"rugged\"").expect("an open enum");
        assert_eq!(kind, FailureKind::Unknown);
        assert_eq!(serde_json::to_string(&FailureOutcome::NotSent).expect("a name"), "\"notSent\"");
    }
}
