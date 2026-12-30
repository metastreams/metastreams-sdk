//! The WebSocket frames: `subscribe`, `modify`, `unsubscribe` and `ping` in; `ack`, `update`,
//! `exit`, `error` and `pong` out. Each channel's filter is here too, typed by [`Subscription`].
//! <https://docs.metastreams.io/streams/overview> documents the protocol.

use std::borrow::Cow;
use std::collections::BTreeMap;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use uuid::Uuid;

use crate::address::MultiChainAddress;
use crate::balance::UiWalletBalance;
use crate::candle::{CandleDenomination, CandleMetric, UiCandleUpdate, optional_camel_case_metric};
use crate::chain::{SpotChain, de};
use crate::decimal::Decimal;
use crate::discovery::{SpotPulseSubscriptionConfig, UiSpotPulseUpdate};
use crate::error::{ErrorDetail, FieldError};
use crate::fast_swap::{FastSwapsFilter, UiFastSwap};
use crate::filter::{CandleFilter, TokenFilter, TradeFilter, TransferFilter};
use crate::native_price::UiNativePrice;
use crate::order::Order;
use crate::position::UiSpotPosition;
use crate::thesis::{ThesisSourceFilter, UiTokenThesis};
use crate::time::UnixMilliseconds;
use crate::token::UiSpotToken;
use crate::token::holders::{HolderPeriod, UiSpotHolder};
use crate::trade::{UiSpotTrade, WalletFilter};
use crate::transfer::UiSpotTransfer;
use crate::trending::{SpotTrendingFilter, UiSpotTrendingDelta};
use crate::x::{UiXPost, XPostsFilter};

/// The subprotocol a browser offers beside its session token on the handshake, and the one the
/// server selects.
pub const SUBPROTOCOL: &str = "metastreams.v1";

/// The subprotocol a partner's browser offers in place of [`SUBPROTOCOL`], which names no one.
pub const NEUTRAL_SUBPROTOCOL: &str = "v1";

/// A channel's filter object, typed to the channel it opens and the payloads its frames carry.
pub trait Subscription: Serialize {
    /// The channel name.
    const CHANNEL: &'static str;
    /// The payload one update carries.
    type Update: DeserializeOwned;
    /// The payload of the channel's `exit` frame.
    type Exit: DeserializeOwned;
}

/// A channel that takes `throttleMs`.
pub trait Throttled: Subscription {}

/// The exit payload of a channel without `exit` frames. It has no value, so no payload reads as it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum NoExit {}

impl Subscription for TradeFilter {
    const CHANNEL: &'static str = "spot.trades";
    type Update = UiSpotTrade;
    type Exit = NoExit;
}

impl Throttled for TradeFilter {}

impl Subscription for TransferFilter {
    const CHANNEL: &'static str = "spot.transfers";
    type Update = UiSpotTransfer;
    type Exit = NoExit;
}

impl Subscription for CandleFilter {
    const CHANNEL: &'static str = "spot.candles";
    type Update = UiCandleUpdate;
    type Exit = NoExit;
}

impl Throttled for CandleFilter {}

impl Subscription for TokenFilter {
    const CHANNEL: &'static str = "spot.tokens";
    type Update = UiSpotToken;
    type Exit = UiTokenExit;
}

impl Throttled for TokenFilter {}

/// The token a `spot.tokens` `exit` frame names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiTokenExit {
    /// Chain the token trades on.
    pub chain: SpotChain,
    /// Token address.
    pub address: String,
}

/// `wallet.balances` filter: one or more wallets on one chain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WalletBalancesFilter {
    /// Chain the wallets hold balances on.
    #[serde(deserialize_with = "de::required")]
    pub chain: SpotChain,
    /// Wallet addresses on `chain`; the server also reads `wallet` with one address.
    #[serde(alias = "wallet", deserialize_with = "wallets")]
    pub wallets: Vec<MultiChainAddress>,
}

impl Subscription for WalletBalancesFilter {
    const CHANNEL: &'static str = "wallet.balances";
    type Update = UiWalletBalance;
    type Exit = NoExit;
}

/// `spot.positions` filter: one or more wallets on one chain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SpotPositionsFilter {
    /// Chain the positions are on.
    #[serde(deserialize_with = "de::required")]
    pub chain: SpotChain,
    /// Wallet addresses on `chain`; the server also reads `wallet` with one address.
    #[serde(alias = "wallet", deserialize_with = "wallets")]
    pub wallets: Vec<MultiChainAddress>,
}

impl Subscription for SpotPositionsFilter {
    const CHANNEL: &'static str = "spot.positions";
    type Update = UiSpotPosition;
    type Exit = NoExit;
}

/// `spot.holders` filter: one token on one chain at one period, optionally narrowed to wallet
/// classifications.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SpotHoldersFilter {
    /// Chain the token trades on.
    #[serde(deserialize_with = "de::required")]
    pub chain: SpotChain,
    /// Token address on `chain`.
    #[serde(deserialize_with = "token")]
    pub token: MultiChainAddress,
    /// Wallet classifications to keep, as the holders read's `flags`; empty keeps every holder.
    #[serde(default, deserialize_with = "flags", skip_serializing_if = "Vec::is_empty")]
    pub flags: Vec<WalletFilter>,
    /// The span each row's trading figures cover, as the holders read's `period`; `lifetime`
    /// when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub period: Option<HolderPeriod>,
}

impl Subscription for SpotHoldersFilter {
    const CHANNEL: &'static str = "spot.holders";
    type Update = UiSpotHolder;
    type Exit = NoExit;
}

/// `spot.theses` filter: one token on one chain, optionally narrowed as the theses read narrows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SpotThesesFilter {
    /// Chain the token trades on.
    #[serde(deserialize_with = "de::required")]
    pub chain: SpotChain,
    /// Token address on `chain`.
    #[serde(deserialize_with = "token")]
    pub token: MultiChainAddress,
    /// Apps to keep, as the theses read's `sources`; absent keeps every app.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sources: Option<Vec<ThesisSourceFilter>>,
    /// Author wallets to keep, as the theses read's `wallets`; absent keeps every author.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wallets: Option<Vec<MultiChainAddress>>,
    /// Author handles to keep, as the theses read's `handles`; absent keeps every author.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handles: Option<Vec<String>>,
    /// Smallest `positionUsd` kept, inclusive, as the theses read's `minPositionUsd`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_position_usd: Option<Decimal>,
    /// Largest `positionUsd` kept, inclusive, as the theses read's `maxPositionUsd`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_position_usd: Option<Decimal>,
    /// Verified or unverified authors only, as the theses read's `verified`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verified: Option<bool>,
    /// The token's deployer only, or every other author, as the theses read's `isDev`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_dev: Option<bool>,
}

/// The seed is the newest page as one update. Each later update is one new thesis.
impl Subscription for SpotThesesFilter {
    const CHANNEL: &'static str = "spot.theses";
    type Update = Vec<UiTokenThesis>;
    type Exit = NoExit;
}

/// `chain.nativePrices` filter: the chains whose gas asset prices to send.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativePricesFilter {
    /// Chains to keep; empty keeps every chain.
    #[serde(default, deserialize_with = "de::list", skip_serializing_if = "Vec::is_empty")]
    pub chains: Vec<SpotChain>,
}

impl Subscription for NativePricesFilter {
    const CHANNEL: &'static str = "chain.nativePrices";
    type Update = UiNativePrice;
    type Exit = NoExit;
}

impl Subscription for XPostsFilter {
    const CHANNEL: &'static str = "x.posts";
    type Update = UiXPost;
    type Exit = NoExit;
}

impl Subscription for FastSwapsFilter {
    const CHANNEL: &'static str = "spot.swaps";
    type Update = UiFastSwap;
    type Exit = NoExit;
}

impl Subscription for SpotTrendingFilter {
    const CHANNEL: &'static str = "spot.trending";
    type Update = Vec<UiSpotTrendingDelta>;
    type Exit = NoExit;
}

impl Subscription for SpotPulseSubscriptionConfig {
    const CHANNEL: &'static str = "spot.discovery";
    type Update = UiSpotPulseUpdate;
    type Exit = NoExit;
}

/// `spot.orders` filter: the organization's orders, narrowed by wallet and token. `{}` keeps every
/// order.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SpotOrdersFilter {
    /// Wallets to keep, 1 to 100; absent keeps every wallet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wallets: Option<Vec<MultiChainAddress>>,
    /// Tokens to keep, 1 to 100; absent keeps every token.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens: Option<Vec<MultiChainAddress>>,
}

/// Each update is one order's whole object after it changes.
impl Subscription for SpotOrdersFilter {
    const CHANNEL: &'static str = "spot.orders";
    type Update = Order;
    type Exit = NoExit;
}

/// Backend-assigned identity of one subscription, carried on every update.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SubscriptionId(Uuid);

impl SubscriptionId {
    /// A fresh, random identity.
    #[must_use]
    pub fn new() -> Self {
        Self(Uuid::new_v4())
    }
}

impl Default for SubscriptionId {
    fn default() -> Self {
        Self::new()
    }
}

/// A frame the client sends.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "lowercase", rename_all_fields = "camelCase")]
pub enum ClientMessage {
    /// Answered with `pong`.
    Ping,
    /// Open one subscription on `channel`.
    Subscribe {
        /// The channel name.
        channel: String,
        /// The channel's filter object.
        #[serde(default)]
        filters: serde_json::Value,
        /// Client-chosen request id; the ack or error answering this echoes it.
        #[serde(default)]
        id: Option<String>,
        /// What the subscribe asks beside its filter.
        #[serde(flatten)]
        options: SubscribeOptions,
    },
    /// Change the address lists of one open subscription.
    Modify {
        /// The channel name.
        channel: String,
        /// The subscription to change.
        subscription_id: SubscriptionId,
        /// Client-chosen request id; the ack or error answering this echoes it.
        #[serde(default)]
        id: Option<String>,
        /// The addresses to add and remove.
        #[serde(flatten)]
        change: AddressChange,
    },
    /// Close one subscription, or every one on `channel` when no id is named.
    Unsubscribe {
        /// The channel name.
        channel: String,
        /// The subscription to close.
        #[serde(default)]
        subscription_id: Option<SubscriptionId>,
    },
}

/// What a `modify` frame changes, by the filter key of each address list, such as `pools`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddressChange {
    /// Addresses to add to each list. An address in both `add` and `remove` stays on its list.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub add: BTreeMap<String, Vec<String>>,
    /// Addresses to remove from each list.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub remove: BTreeMap<String, Vec<String>>,
}

/// What a subscribe frame carries beside its filter. A channel refuses an option it does not take.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscribeOptions {
    /// The shortest gap between two updates of one series, in milliseconds; absent or 0 sends
    /// every update.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub throttle_ms: Option<u64>,
    /// Whether to send only finished `spot.candles` buckets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closed_only: Option<bool>,
    /// What `spot.candles` values measure; absent is `marketCap`.
    #[serde(
        default,
        deserialize_with = "optional_camel_case_metric",
        skip_serializing_if = "Option::is_none"
    )]
    pub metric: Option<CandleMetric>,
    /// What `spot.candles` values are denominated in; absent is `usd`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub denomination: Option<CandleDenomination>,
}

/// What a `GET /v1/stream` handshake asks for beside its credential.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamQuery {
    /// Whether each update frame on the socket carries its [`FrameTiming`].
    #[serde(default)]
    pub timing: bool,
}

/// When the API read an update's data, and when the server sent the update.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FrameTiming {
    /// When the API first read the data from its chain; absent when it holds no such time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub received_at: Option<UnixMilliseconds>,
    /// When the server began to write the frame.
    pub sent_at: UnixMilliseconds,
}

/// A frame the server sends.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase", rename_all_fields = "camelCase")]
pub enum ServerMessage {
    /// A subscribe, modify or unsubscribe succeeded.
    Ack {
        /// The channel the action named.
        channel: String,
        /// The subscription opened, changed or closed; absent when a whole channel was closed.
        #[serde(skip_serializing_if = "Option::is_none")]
        subscription_id: Option<SubscriptionId>,
        /// The subscribe or modify request's `id`, when it carried one.
        #[serde(skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        /// Always `success`; a failure is an `error` frame.
        status: AckStatus,
        /// What succeeded.
        message: String,
    },
    /// One payload for one subscription.
    Update {
        /// The channel the subscription is on.
        channel: Cow<'static, str>,
        /// The subscription this payload is for.
        subscription_id: SubscriptionId,
        /// The channel's payload shape.
        data: serde_json::Value,
        /// The update's timing, on a socket whose handshake asked for it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timing: Option<FrameTiming>,
    },
    /// Something the subscription matched stopped matching. Unbilled.
    Exit {
        /// The channel the subscription is on.
        channel: Cow<'static, str>,
        /// The subscription that no longer matches.
        subscription_id: SubscriptionId,
        /// What stopped matching, in the channel's exit shape.
        data: serde_json::Value,
    },
    /// A frame was refused; the REST error registry names why.
    Error {
        /// The subscribe or modify request's `id`, when it carried one.
        #[serde(skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        /// The subscription this error ends; absent when it ends none.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        subscription_id: Option<SubscriptionId>,
        /// The error, as the REST envelope carries it.
        #[serde(flatten)]
        error: ErrorDetail,
    },
    /// Answers `ping`.
    Pong,
    /// A frame type this build does not name. Read-only: the server never sends it.
    #[serde(other, skip_serializing)]
    Unknown,
}

/// The one ack status; a failure is an `error` frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AckStatus {
    /// The action took effect.
    Success,
}

/// One `wallets` address or a list of them, read as a list.
fn wallets<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<MultiChainAddress>, D::Error> {
    one_or_many(d, "wallets")
}

/// One `token` address. `parse_address` refuses a malformed one under `token`.
fn token<'de, D: Deserializer<'de>>(d: D) -> Result<MultiChainAddress, D::Error> {
    parse_address(&String::deserialize(d)?, "token")
}

/// The `flags` kinds, each kept once. Every row tests each kind, so a repeated kind adds only cost.
fn flags<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<WalletFilter>, D::Error> {
    let mut kinds = Vec::new();
    for kind in Vec::<WalletFilter>::deserialize(d)? {
        if !kinds.contains(&kind) {
            kinds.push(kind);
        }
    }
    Ok(kinds)
}

/// One address or a list of them, read as a list. A malformed one is refused under `field`.
fn one_or_many<'de, D: Deserializer<'de>>(
    d: D,
    field: &str,
) -> Result<Vec<MultiChainAddress>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum OneOrMany {
        One(String),
        Many(Vec<String>),
    }

    let raw = match OneOrMany::deserialize(d)? {
        OneOrMany::One(address) => vec![address],
        OneOrMany::Many(addresses) => addresses,
    };
    raw.iter().map(|address| parse_address(address, field)).collect()
}

/// Refuse a malformed address with a validation error that names `field`, so a subscriber
/// learns which filter field failed.
fn parse_address<E: serde::de::Error>(raw: &str, field: &str) -> Result<MultiChainAddress, E> {
    raw.parse().map_err(|_| {
        let error = FieldError::new(field, "The value is not a valid address.");
        ErrorDetail::validation(vec![error]).into_de_error()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorCode;

    /// An error that ends no subscription writes no `subscriptionId`; one that ends a
    /// subscription names it.
    #[test]
    fn an_error_frame_names_only_the_subscription_it_ends() {
        let error = ErrorDetail {
            code: ErrorCode::NotFound,
            message: "No such subscription.".to_owned(),
            details: None,
        };
        let refused =
            ServerMessage::Error { id: None, subscription_id: None, error: error.clone() };
        let subscription_id = SubscriptionId::new();
        let ended =
            ServerMessage::Error { id: None, subscription_id: Some(subscription_id), error };

        assert_eq!(
            serde_json::to_string(&refused).expect("serializes"),
            r#"{"type":"error","code":"NOT_FOUND","message":"No such subscription."}"#
        );
        let ended = serde_json::to_value(&ended).expect("serializes");
        assert_eq!(ended["subscriptionId"], serde_json::json!(subscription_id));
    }

    #[test]
    fn an_unknown_frame_type_reads_as_unknown() {
        let frame: ServerMessage =
            serde_json::from_str(r#"{"type":"notice","text":"Maintenance at noon."}"#)
                .expect("parses");
        assert_eq!(frame, ServerMessage::Unknown);
    }

    #[test]
    fn no_exit_refuses_every_payload() {
        for payload in [
            serde_json::json!(null),
            serde_json::json!("exit"),
            serde_json::json!(1),
            serde_json::json!([]),
            serde_json::json!({}),
            serde_json::json!({ "chain": "solana" }),
            serde_json::json!({ "chain": "solana", "address": "t1" }),
        ] {
            let read = serde_json::from_value::<NoExit>(payload.clone());
            assert!(read.is_err(), "{payload} reads as no exit");
        }
    }

    #[test]
    fn a_holders_filter_keeps_each_flag_once() {
        let token = "So11111111111111111111111111111111111111112";
        let repeated = ["fomo", "sniper"].repeat(1_000);
        let json = serde_json::json!({ "chain": "solana", "token": token, "flags": repeated });
        let filter: SpotHoldersFilter = serde_json::from_value(json).expect("parses");

        assert_eq!(filter.flags, [WalletFilter::Fomo, WalletFilter::Sniper]);
    }
}
