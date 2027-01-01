//! The order object, its create body and its read.
//! <https://docs.metastreams.io> documents the orders contract.

use serde::{Deserialize, Serialize};
use utoipa::openapi::Object;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::address::MultiChainAddress;
use crate::chain::{SpotChain, de};
use crate::condition::Condition;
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
    /// Swaps once a record of a market feed meets its condition.
    Conditional,
    /// Sells a token on one chain, and pays another token to a recipient on another chain.
    CrossChainSwap,
    /// Swaps once, at once. A strategy places it, and a create never names it.
    StrategySwap,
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
    #[serde(deserialize_with = "de::order_body")]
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
    /// The destination of a `crossChainSwap`. Every other type takes none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cross_chain: Option<CrossChainInput>,
    /// What fires a `conditional`. Every other type takes none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub condition: Option<Condition>,
}

/// The destination of a `crossChainSwap`, as a create names it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CrossChainInput {
    /// The chain the recipient receives on. It is not the order's `chain`.
    #[serde(deserialize_with = "de::order_body")]
    pub destination_chain: SpotChain,
    /// The token the recipient receives.
    #[schema(value_type = String)]
    pub destination_token_address: MultiChainAddress,
    /// The wallet that receives the token.
    #[schema(value_type = String)]
    pub recipient_address: MultiChainAddress,
    /// The least of the token the recipient accepts, in whole units. Absent: the quote's
    /// `estimatedOut` less `slippageBps`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<String>)]
    pub min_out: Option<Decimal>,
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
    /// A treasury limit stopped a release.
    ReleaseRefused,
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

/// What a swap is to its order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum SwapLeg {
    /// The swap of a spot order.
    Swap,
    /// The organization's wallet pays the origin treasury.
    Deposit,
    /// The destination treasury pays the recipient.
    Release,
    /// The origin treasury pays the landed deposit back to the wallet.
    Refund,
    /// A leg this build does not name. Read-only: the server never sends it.
    #[serde(other, skip_serializing)]
    Unknown,
}

/// A swap of an order that ended.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct OrderSwap {
    /// The swap's UUID, as each of its sign requests names it.
    #[schema(value_type = String, examples("5f0c1b9e-6c0b-5a43-9d6e-2f1f0a7f3c11"))]
    pub swap_id: Uuid,
    /// What the swap is to its order.
    #[schema(schema_with = open_swap_leg)]
    pub leg: SwapLeg,
    /// The chain the swap ran on. It is the order's `chain`.
    pub chain: SpotChain,
    /// The transaction that was sent. `null` when none was.
    pub signature: Option<String>,
    /// What a filled swap paid. `null` on a swap that did not fill.
    #[schema(value_type = Option<String>)]
    pub amount_in: Option<Decimal>,
    /// What a filled swap received. When the engine cannot prove the fill, it can be the quoted
    /// output or the output of one leg. `null` on a swap that did not fill.
    #[schema(value_type = Option<String>)]
    pub amount_out: Option<Decimal>,
    /// Why the swap did not fill. `null` on a filled swap.
    pub failure: Option<SwapFailure>,
    /// When the swap ended.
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
    /// What fires a `conditional`, as it was placed. `null` on every other type.
    pub condition: Option<Condition>,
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
    /// The destination side of a `crossChainSwap`. `null` on every other type.
    pub cross_chain: Option<CrossChain>,
    /// What fired a `strategySwap`. `null` on every other type.
    pub strategy: Option<OrderStrategy>,
    /// When the order was placed.
    pub created_at: UnixMilliseconds,
    /// When the order last changed.
    pub updated_at: UnixMilliseconds,
}

/// What fired an order that a strategy placed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct OrderStrategy {
    /// The strategy's UUID.
    #[schema(value_type = String, examples("8c1d2e3f-4a5b-5c6d-9e7f-0a1b2c3d4e5f"))]
    pub strategy_id: Uuid,
    /// The transaction of the trade that met the condition. `null` when a token update met it.
    pub matched_signature: Option<String>,
}

/// Where a cross-chain order stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum Settlement {
    /// The deposit has not ended, moved nothing, or never started.
    Depositing,
    /// The deposit landed, and the release is under way.
    Releasing,
    /// The release filled.
    Released,
    /// The release moved nothing, and the refund is under way.
    Refunding,
    /// The refund filled.
    Refunded,
    /// Metastreams holds the deposit for an operator.
    Held,
    /// A settlement this build does not name. Read-only: the server never sends it.
    #[serde(other, skip_serializing)]
    Unknown,
}

/// The destination side of a `crossChainSwap`, as the order object serves it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrossChain {
    /// The chain the recipient receives on.
    pub destination_chain: SpotChain,
    /// The token the recipient receives.
    #[schema(value_type = String)]
    pub destination_token_address: MultiChainAddress,
    /// The wallet that receives the token.
    #[schema(value_type = String)]
    pub recipient_address: MultiChainAddress,
    /// The least of the token the release accepts, in whole units.
    #[schema(value_type = String)]
    pub min_out: Decimal,
    /// The fee the order pays, in basis points.
    pub fee_bps: u16,
    /// Where the order stands.
    #[schema(schema_with = open_settlement)]
    pub settlement: Settlement,
}

/// The answer of `POST /v1/orders/quote`, which prices a cross-chain swap. Its body is a
/// [`CreateOrder`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrossChainQuote {
    /// What the deposit pays the origin treasury.
    pub deposit: QuotedDeposit,
    /// What the release spends from the destination treasury.
    pub release: QuotedRelease,
    /// The destination token the recipient receives at the quote's price, after every fee.
    #[schema(value_type = String)]
    pub estimated_out: Decimal,
    /// The least the recipient receives, as `crossChain.minOut`.
    #[schema(value_type = String)]
    pub min_out: Decimal,
    /// The fee, in basis points.
    pub fee_bps: u16,
    /// When the server priced the quote.
    pub quoted_at: UnixMilliseconds,
}

/// The deposit of a quoted cross-chain swap.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct QuotedDeposit {
    /// The origin chain.
    pub chain: SpotChain,
    /// The origin treasury asset.
    #[schema(value_type = String)]
    pub token_address: MultiChainAddress,
    /// The least of the asset the deposit pays the treasury.
    #[schema(value_type = String)]
    pub min_amount: Decimal,
}

/// The release of a quoted cross-chain swap.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct QuotedRelease {
    /// The destination chain.
    pub chain: SpotChain,
    /// The destination treasury asset.
    #[schema(value_type = String)]
    pub token_address: MultiChainAddress,
    /// What the release spends when the deposit lands at its least amount.
    #[schema(value_type = String)]
    pub amount: Decimal,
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
    /// Orders per page, clamped to 1-100; 50 when absent.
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

fn open_swap_leg() -> Object {
    open_enumeration(
        "What the swap is to its order. This is an open enumeration: keep a value you do not \
         recognize.",
        enum_values::<SwapLeg>(),
    )
}

fn open_settlement() -> Object {
    open_enumeration(
        "Where the cross-chain order stands. This is an open enumeration: keep a value you do \
         not recognize.",
        enum_values::<Settlement>(),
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

    use serde_json::json;

    #[test]
    fn a_reader_keeps_a_status_or_failure_it_does_not_know() {
        let status: OrderStatus = serde_json::from_str("\"paused\"").expect("an open enum");
        assert_eq!(status, OrderStatus::Unknown);
        let kind: FailureKind = serde_json::from_str("\"rugged\"").expect("an open enum");
        assert_eq!(kind, FailureKind::Unknown);
        assert_eq!(serde_json::to_string(&FailureOutcome::NotSent).expect("a name"), "\"notSent\"");
        let leg: SwapLeg = serde_json::from_str("\"bridge\"").expect("an open enum");
        assert_eq!(leg, SwapLeg::Unknown);
        let settlement: Settlement = serde_json::from_str("\"paused\"").expect("an open enum");
        assert_eq!(settlement, Settlement::Unknown);
        let refused = serde_json::to_string(&FailureKind::ReleaseRefused).expect("a name");
        assert_eq!(refused, "\"releaseRefused\"");
    }

    /// The cross-chain create the orders guide at <https://docs.metastreams.io> shows.
    fn cross_chain_create() -> serde_json::Value {
        json!({
          "orderType": "crossChainSwap",
          "chain": "bsc",
          "walletAddress": "0x9f2c4b0e1d7a3c5e8b6f0a1d2c3e4f5a6b7c8d9e",
          "tokenAddress": "0x55d398326f99059ff775485246999027b3197955",
          "amount": { "kind": "tokens", "value": "100" },
          "crossChain": {
            "destinationChain": "solana",
            "destinationTokenAddress": "So11111111111111111111111111111111111111112",
            "recipientAddress": "9xQeWvG816bUx9EPjHmaT23yvVM2ZWbrrpZb9PusVFin"
          },
          "slippageBps": 100
        })
    }

    #[test]
    fn a_cross_chain_create_reads_as_the_guide_shows_it_and_refuses_the_fields_it_sets() {
        let create: CreateOrder =
            serde_json::from_value(cross_chain_create()).expect("the guide's create");
        assert_eq!(create.order_type, OrderType::CrossChainSwap);
        let destination = create.cross_chain.as_ref().expect("a destination");
        assert_eq!(destination.destination_chain, SpotChain::Solana);
        assert_eq!(destination.min_out, None);
        assert_eq!(serde_json::to_value(&create).expect("a body"), cross_chain_create());

        for set in ["feeBps", "settlement"] {
            let mut body = cross_chain_create();
            body["crossChain"][set] = json!(30);
            assert!(serde_json::from_value::<CreateOrder>(body).is_err(), "{set}");
        }
    }

    #[test]
    fn a_cross_chain_order_and_its_legs_read_and_write_as_the_guide_shows_them() {
        let cross_chain = json!({
          "destinationChain": "solana",
          "destinationTokenAddress": "So11111111111111111111111111111111111111112",
          "recipientAddress": "9xQeWvG816bUx9EPjHmaT23yvVM2ZWbrrpZb9PusVFin",
          "minOut": "0.6248",
          "feeBps": 30,
          "settlement": "released"
        });
        let read: CrossChain = serde_json::from_value(cross_chain.clone()).expect("the guide's");
        assert_eq!(read.settlement, Settlement::Released);
        assert_eq!(serde_json::to_value(&read).expect("a view"), cross_chain);

        let swaps = json!([
          { "swapId": "7d1c0f0e-2b0f-5c0a-8a55-0c9e3f6b1d22", "leg": "deposit", "chain": "bsc",
            "signature": "0xabc", "amountIn": "100", "amountOut": "99.2", "failure": null,
            "endedAt": 1_795_000_060_000_u64 },
          { "swapId": "a3f9b1c4-6e2d-5b7f-9c10-4d8e2a7b6c33", "leg": "release", "chain": "solana",
            "signature": "5Uf", "amountIn": "98.902400", "amountOut": "0.6301", "failure": null,
            "endedAt": 1_795_000_075_000_u64 }
        ]);
        let read: Vec<OrderSwap> = serde_json::from_value(swaps.clone()).expect("the guide's");
        assert_eq!((read[0].leg, read[0].chain), (SwapLeg::Deposit, SpotChain::Bsc));
        assert_eq!((read[1].leg, read[1].chain), (SwapLeg::Release, SpotChain::Solana));
        assert_eq!(serde_json::to_value(&read).expect("the legs"), swaps);
    }

    #[test]
    fn a_quote_reads_and_writes_as_the_guide_shows_it() {
        let quote = json!({
          "deposit": { "chain": "bsc", "tokenAddress": "0x8ac76a51cc950d9822d68b83fe1ad97b32cd580d", "minAmount": "99.2" },
          "release": { "chain": "solana", "tokenAddress": "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v", "amount": "98.902400" },
          "estimatedOut": "0.6312",
          "minOut": "0.6248",
          "feeBps": 30,
          "quotedAt": 1_795_000_000_000_u64
        });
        let read: CrossChainQuote = serde_json::from_value(quote.clone()).expect("the guide's");
        assert_eq!(read.release.chain, SpotChain::Solana);
        assert_eq!(serde_json::to_value(&read).expect("a quote"), quote);
    }
}
