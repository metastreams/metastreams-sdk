//! The condition of a `conditional` order.
//! <https://docs.metastreams.io> documents the orders contract and its conditions.

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use utoipa::ToSchema;

use crate::chain::SpotChain;
use crate::decimal::Decimal;

/// Declares [`ConditionField`] from one row per field: its wire name, the kind of its value, how
/// a token record carries it, and whether a trade record does. The name is a `tt`, because utoipa
/// reads no renamed value from a `literal`.
macro_rules! condition_fields {
    ($($(#[$doc:meta])* $field:ident $name:tt $kind:ident $token:ident $trades:literal,)+) => {
        /// A value of a record that a condition can test. <https://docs.metastreams.io> says which
        /// source carries each one.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
        pub enum ConditionField {
            $($(#[$doc])* #[serde(rename = $name)] $field,)+
        }

        impl ConditionField {
            /// Every field.
            pub const ALL: &'static [Self] = &[$(Self::$field),+];

            /// The field's name on the wire.
            #[must_use]
            pub const fn name(self) -> &'static str {
                match self { $(Self::$field => $name,)+ }
            }

            /// How the field's value reads.
            #[must_use]
            pub const fn kind(self) -> FieldKind {
                match self { $(Self::$field => FieldKind::$kind,)+ }
            }

            /// How a record of `token` carries the field.
            #[must_use]
            pub const fn on_token(self) -> TokenCarry {
                match self { $(Self::$field => TokenCarry::$token,)+ }
            }

            /// Whether a record of `trades` carries the field.
            #[must_use]
            pub const fn on_trades(self) -> bool {
                match self { $(Self::$field => $trades,)+ }
            }
        }
    };
}

condition_fields! {
    /// Whether the trade bought or sold the token: `buy` or `sell`.
    Side "side" Side No true,
    /// The wallet that traded.
    WalletAddress "walletAddress" Address No true,
    /// The token.
    TokenAddress "tokenAddress" Address Row true,
    /// The pool the trade ran in.
    PoolAddress "poolAddress" Address No true,
    /// The key that signed an EVM trade for its wallet.
    OperatorAddress "operatorAddress" Address No true,
    /// The transaction of the trade.
    Signature "signature" Text No true,
    /// The chain slug.
    Chain "chain" Text No true,
    /// The token's name.
    Name "name" Text Row true,
    /// The token's symbol.
    Symbol "symbol" Text Row true,
    /// The launchpad that made the token.
    Protocol "protocol" Text Row true,
    /// The venue the trade ran on.
    Dex "dex" Text No true,
    /// The trading terminal that routed the trade.
    Platform "platform" Text No true,
    /// What named the wallet of an EVM trade.
    TraderSource "traderSource" Text No true,
    /// The quote asset, as an anchor slug.
    Anchor "anchor" Text Row true,
    /// The quote asset's address.
    AnchorAddress "anchorAddress" Address Row true,
    /// The quote asset's symbol.
    AnchorSymbol "anchorSymbol" Text Row false,
    /// The USD price of the quote asset. Unknown when it is the native coin or a dollar stablecoin.
    AnchorPriceUsd "anchorPriceUsd" Number No true,
    /// Whether the token fails the safety checks.
    Unsafe "unsafe" Flag No true,
    /// The price in USD. With a `window`, the price at the window's start.
    PriceUsd "priceUsd" Number RowOrWindow true,
    /// The price in the native coin. With a `window`, the price at the window's start.
    PriceNative "priceNative" Number RowOrWindow true,
    /// The market cap in USD. With a `window`, the market cap at the window's start.
    MarketCapUsd "marketCapUsd" Number RowOrWindow true,
    /// The market cap in the native coin. With a `window`, the market cap at the window's start.
    MarketCapNative "marketCapNative" Number RowOrWindow true,
    /// The liquidity in USD.
    LiquidityUsd "liquidityUsd" Number Row true,
    /// The liquidity in the native coin.
    LiquidityNative "liquidityNative" Number Row true,
    /// The circulating supply.
    Supply "supply" Number Row true,
    /// The chain's total supply.
    TotalSupply "totalSupply" Number Row false,
    /// How far the launchpad token is to its graduation, in percent.
    BondingCurvePct "bondingCurvePct" Number Row true,
    /// The price as a percent of the graduation price.
    GraduationMarketCapPct "graduationMarketCapPct" Number Row false,
    /// The trade's size in USD. On `token`, the volume of the `window`.
    VolumeUsd "volumeUsd" Number Window true,
    /// The trade's size in the native coin. On `token`, the volume of the `window`.
    VolumeNative "volumeNative" Number Window true,
    /// The tokens the trade moved, in whole tokens.
    Amount "amount" Number No true,
    /// The price the trade filled at, in USD.
    ExecutionPriceUsd "executionPriceUsd" Number No true,
    /// The price the trade filled at, in the native coin.
    ExecutionPriceNative "executionPriceNative" Number No true,
    /// The market cap at the fill price, in USD.
    ExecutionMarketCapUsd "executionMarketCapUsd" Number No true,
    /// The market cap at the fill price, in the native coin.
    ExecutionMarketCapNative "executionMarketCapNative" Number No true,
    /// The wallet's balance of the token after the trade.
    PostTokenBalance "postTokenBalance" Number No true,
    /// The wallet's balance of the quote asset after the trade.
    PostAnchorBalance "postAnchorBalance" Number No true,
    /// The wallet's native coin after the trade.
    PostNativeBalance "postNativeBalance" Number No true,
    /// What the trade adds to the wallet's realized PnL, in USD.
    RealizedPnlUsd "realizedPnlUsd" Number No true,
    /// What the trade adds to the wallet's realized PnL, in the native coin.
    RealizedPnlNative "realizedPnlNative" Number No true,
    /// The number of the token's top pools, at most 10.
    TopPoolsCount "topPoolsCount" Number No true,
    /// The trade's network fee in USD. On `token`, the all-time total.
    FeesTransactionUsd "feesTransactionUsd" Number Row true,
    /// The trade's network fee in the native coin. On `token`, the all-time total.
    FeesTransactionNative "feesTransactionNative" Number Row true,
    /// The trade's validator fee in USD. On `token`, the all-time total.
    FeesValidatorUsd "feesValidatorUsd" Number Row true,
    /// The trade's validator fee in the native coin. On `token`, the all-time total.
    FeesValidatorNative "feesValidatorNative" Number Row true,
    /// The trade's platform fee in USD. On `token`, the all-time total.
    FeesPlatformUsd "feesPlatformUsd" Number Row true,
    /// The trade's platform fee in the native coin. On `token`, the all-time total.
    FeesPlatformNative "feesPlatformNative" Number Row true,
    /// The trade's venue fee in USD. On `token`, the all-time total.
    FeesDexUsd "feesDexUsd" Number Row true,
    /// The trade's venue fee in the native coin. On `token`, the all-time total.
    FeesDexNative "feesDexNative" Number Row true,
    /// The token contract's cut of a buy, in basis points.
    BuyTaxBps "buyTaxBps" Number Row true,
    /// The token contract's cut of a sell, in basis points.
    SellTaxBps "sellTaxBps" Number Row true,
    /// The token contract's transfer fee, in basis points.
    TransferFeeBps "transferFeeBps" Number Row true,
    /// Whether minting is disabled.
    MintDisabled "mintDisabled" Flag Row true,
    /// Whether an authority can block transfers.
    TransferBlockable "transferBlockable" Flag Row true,
    /// Whether an authority can raise the transfer fee.
    TransferFeeRaisable "transferFeeRaisable" Flag Row true,
    /// The block, or the Solana slot, of the record.
    BlockNumber "blockNumber" Number Row true,
    /// When the trade ran, in Unix milliseconds.
    TradedAt "tradedAt" Number No true,
    /// What a buy pays in fees in total, in percent.
    TotalBuyFeePct "totalBuyFeePct" Number Row false,
    /// What a sell pays in fees in total, in percent.
    TotalSellFeePct "totalSellFeePct" Number Row false,
    /// What a buy pays in fees in total, in basis points.
    TotalBuyFeeBps "totalBuyFeeBps" Number Row false,
    /// What a sell pays in fees in total, in basis points.
    TotalSellFeeBps "totalSellFeeBps" Number Row false,
    /// The buy volume of the `window` in USD.
    BuyVolumeUsd "buyVolumeUsd" Number Window false,
    /// The buy volume of the `window` in the native coin.
    BuyVolumeNative "buyVolumeNative" Number Window false,
    /// The sell volume of the `window` in USD.
    SellVolumeUsd "sellVolumeUsd" Number Window false,
    /// The sell volume of the `window` in the native coin.
    SellVolumeNative "sellVolumeNative" Number Window false,
    /// The number of buys in the `window`.
    Buys "buys" Number Window false,
    /// The number of sells in the `window`.
    Sells "sells" Number Window false,
    /// The signed price change over the `window`, in percent.
    PriceChangePct "priceChangePct" Number Window false,
    /// The highest price of the `window` in USD.
    HighPriceUsd "highPriceUsd" Number Window false,
    /// The highest price of the `window` in the native coin.
    HighPriceNative "highPriceNative" Number Window false,
    /// The lowest price of the `window` in USD.
    LowPriceUsd "lowPriceUsd" Number Window false,
    /// The lowest price of the `window` in the native coin.
    LowPriceNative "lowPriceNative" Number Window false,
    /// The all-time volume in USD.
    TotalVolumeUsd "totalVolumeUsd" Number Row false,
    /// The all-time volume in the native coin.
    TotalVolumeNative "totalVolumeNative" Number Row false,
    /// The highest price ever in USD.
    AthPriceUsd "athPriceUsd" Number Row false,
    /// The highest price ever in the native coin.
    AthPriceNative "athPriceNative" Number Row false,
    /// When the price was highest, in Unix milliseconds.
    AthPriceAt "athPriceAt" Number Row false,
    /// The highest market cap ever in USD.
    AthMarketCapUsd "athMarketCapUsd" Number Row false,
    /// The highest market cap ever in the native coin.
    AthMarketCapNative "athMarketCapNative" Number Row false,
    /// When the market cap was highest, in Unix milliseconds.
    AthMarketCapAt "athMarketCapAt" Number Row false,
    /// The number of holders.
    HolderCount "holderCount" Number Row false,
    /// The percent of supply that the 10 largest holders hold.
    Top10HoldersPct "top10HoldersPct" Number Row false,
    /// The percent of supply that the creator holds.
    DevHoldingPct "devHoldingPct" Number Row false,
    /// The percent of supply that the token's own contract holds.
    TokenContractHoldingPct "tokenContractHoldingPct" Number Row false,
    /// The percent of supply that snipers hold.
    SnipersSupplyPct "snipersSupplyPct" Number Row false,
    /// The percent of supply that bundlers hold.
    BundlerSupplyPct "bundlerSupplyPct" Number Row false,
    /// The percent of supply that insiders hold.
    InsiderSupplyPct "insiderSupplyPct" Number Row false,
    /// The percent of supply that fresh wallets hold.
    FreshWalletSupplyPct "freshWalletSupplyPct" Number Row false,
    /// The percent of supply that fomo traders hold.
    FomoSupplyPct "fomoSupplyPct" Number Row false,
    /// The percent of supply that phishing wallets hold.
    PhishingSupplyPct "phishingSupplyPct" Number Row false,
    /// The percent of supply that pro traders hold.
    ProTraderSupplyPct "proTraderSupplyPct" Number Row false,
    /// The percent of holders that an exchange funded.
    FundedByCexPct "fundedByCexPct" Number Row false,
    /// The number of sniper wallets.
    SniperCount "sniperCount" Number Row false,
    /// The number of bundler wallets.
    BundlerCount "bundlerCount" Number Row false,
    /// The number of insider wallets.
    InsiderCount "insiderCount" Number Row false,
    /// The number of fresh wallets.
    FreshWalletCount "freshWalletCount" Number Row false,
    /// The number of fomo traders.
    FomoCount "fomoCount" Number Row false,
    /// The number of phishing wallets.
    PhishingCount "phishingCount" Number Row false,
    /// The number of pro traders.
    ProTraderCount "proTraderCount" Number Row false,
    /// The percent of the LP that is burnt or locked.
    LpBurntPct "lpBurntPct" Number Row false,
    /// Whether the token paid for a DEX Screener profile.
    DexPaid "dexPaid" Flag Row false,
    /// When the token paid for its profile, in Unix milliseconds.
    DexPaidAt "dexPaidAt" Number Row false,
    /// The viewers of the token's pages on other terminals.
    ViewerCount "viewerCount" Number Row false,
    /// The token's decimals.
    Decimals "decimals" Number Row false,
    /// When the token was created, in Unix milliseconds.
    CreatedAt "createdAt" Number Row false,
    /// When the token graduated, in Unix milliseconds.
    GraduatedAt "graduatedAt" Number Row false,
    /// The venue the token graduated to.
    GraduatedToDex "graduatedToDex" Text Row false,
    /// The pool the token graduated to.
    GraduatedToPoolAddress "graduatedToPoolAddress" Address Row false,
    /// The token's creator.
    DevAddress "devAddress" Address Row false,
    /// The tokens the creator made.
    DevTokensCreated "devTokensCreated" Number Row false,
    /// The creator's tokens that graduated.
    DevTokensMigrated "devTokensMigrated" Number Row false,
    /// What kind of wallet first funded the creator.
    DevFundingKind "devFundingKind" Text Row false,
    /// The name of the creator's funder.
    DevFundingLabel "devFundingLabel" Text Row false,
    /// The wallet that first funded the creator.
    DevFundingAddress "devFundingAddress" Address Row false,
    /// The creator's first funding, in the native coin.
    DevFundingAmount "devFundingAmount" Number Row false,
    /// When the creator was first funded, in Unix milliseconds.
    DevFundedAt "devFundedAt" Number Row false,
    /// The wallet that takes the creator fee.
    FeeRecipientAddress "feeRecipientAddress" Address Row false,
    /// Where the token's fee goes.
    FeeAllocation "feeAllocation" Text Row false,
    /// The asset that pays the holders.
    DividendTokenAddress "dividendTokenAddress" Address Row false,
    /// The tokens a wallet holds to get a payout.
    DividendMinHolding "dividendMinHolding" Number Row false,
    /// The token's website.
    Website "website" Text Row false,
    /// The token's X link.
    Twitter "twitter" Text Row false,
    /// The token's Telegram link.
    Telegram "telegram" Text Row false,
    /// The token's Discord link.
    Discord "discord" Text Row false,
    /// When the token last changed, in Unix milliseconds.
    UpdatedAt "updatedAt" Number Row false,
}

/// How a [`ConditionField`]'s value reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKind {
    /// A number. It takes every operator.
    Number,
    /// A text. It takes `eq` and `in`.
    Text,
    /// An address. It takes `eq` and `in`.
    Address,
    /// `true` or `false`. It takes `eq`.
    Flag,
    /// `buy` or `sell`. It takes `eq`.
    Side,
}

/// How a token record carries a [`ConditionField`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenCarry {
    /// It does not.
    No,
    /// As one value.
    Row,
    /// As one value per [`StatsWindow`].
    Window,
    /// As one value now, and one at the start of each [`StatsWindow`].
    RowOrWindow,
}

/// What a condition watches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum ConditionSource {
    /// Each trade, as `spot.trades` streams it.
    Trades,
    /// Each update of a token's state, as `spot.tokens` streams it.
    Token,
}

/// Which tokens' records a condition reads.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum ConditionTokens {
    /// The records of the order's token.
    #[default]
    Order,
    /// The records of every token.
    Any,
}

/// A trailing window that a token record holds statistics of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
pub enum StatsWindow {
    /// The last 5 minutes.
    #[serde(rename = "5m")]
    FiveMinutes,
    /// The last 30 minutes.
    #[serde(rename = "30m")]
    ThirtyMinutes,
    /// The last hour.
    #[serde(rename = "1h")]
    OneHour,
    /// The last 6 hours.
    #[serde(rename = "6h")]
    SixHours,
    /// The last 24 hours.
    #[serde(rename = "24h")]
    OneDay,
}

/// What fires a `conditional` order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Condition {
    /// The records the condition reads.
    pub source: ConditionSource,
    /// Which tokens' records it reads. Absent is `order`.
    #[serde(default)]
    pub tokens: ConditionTokens,
    /// The chains whose trades it reads. Absent is the order's chain. A `token` condition reads
    /// the order's chain only, and takes none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chains: Vec<SpotChain>,
    /// The counts over time that `when` reads, at most 15.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub counters: Vec<ConditionCounter>,
    /// What a record must meet to fire the order.
    pub when: ConditionClause,
}

/// A count, a sum or a distinct count over a sliding window of records.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConditionCounter {
    /// The name that a clause reads the counter by.
    pub name: String,
    /// Which records it counts. Absent counts every record. It cannot hold a `counter` clause.
    #[serde(default, rename = "where", skip_serializing_if = "Option::is_none")]
    pub filter: Option<ConditionClause>,
    /// The field that splits the records into groups with a count each. Absent is one group.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_by: Option<ConditionField>,
    /// What it measures.
    pub measure: ConditionMeasure,
    /// How far back it counts, from 60,000 to 21,600,000 milliseconds.
    pub window_ms: u64,
    /// The value at which the counter holds, above 0.
    #[schema(value_type = String)]
    pub at_least: Decimal,
}

/// What a counter measures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", tag = "kind", deny_unknown_fields)]
pub enum ConditionMeasure {
    /// The number of records.
    Count {},
    /// The sum of a number field.
    Sum {
        /// The field to add up.
        field: ConditionField,
    },
    /// The number of different values of a field.
    Distinct {
        /// The field to tell apart.
        field: ConditionField,
    },
}

/// How a comparison orders its two sides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum ConditionOp {
    /// Below.
    Lt,
    /// Below or equal.
    Lte,
    /// Equal.
    Eq,
    /// Above or equal.
    Gte,
    /// Above.
    Gt,
}

/// The value a comparison tests a field against.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(untagged)]
pub enum ConditionValue {
    /// The value of a flag.
    Flag(bool),
    /// A whole number, such as a count or an instant in Unix milliseconds.
    Integer(i64),
    /// A decimal number, a text or an address.
    Text(String),
}

/// A field a comparison reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConditionOperand {
    /// The field.
    pub field: ConditionField,
    /// The window of a statistic of `token`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<StatsWindow>,
}

/// One test of a condition. Its keys name its kind.
#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
#[serde(untagged)]
pub enum ConditionClause {
    /// Every clause holds.
    All(AllClause),
    /// At least one clause holds.
    Any(AnyClause),
    /// The clause does not hold. A test of an unknown value holds neither way.
    Not(NotClause),
    /// A field compares with a value.
    Value(ValueClause),
    /// A field compares with another field.
    Other(OtherClause),
    /// A field holds one of a list of texts.
    In(InClause),
    /// A counter reached its `atLeast`.
    Counter(CounterClause),
}

impl<'de> Deserialize<'de> for ConditionClause {
    /// Reads the kind that the clause's keys name, so a refusal names what is wrong inside it.
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let clause = Value::deserialize(d)?;
        let has = |key: &str| clause.get(key).is_some();
        let read = if has("all") {
            serde_json::from_value(clause).map(Self::All)
        } else if has("any") {
            serde_json::from_value(clause).map(Self::Any)
        } else if has("not") {
            serde_json::from_value(clause).map(Self::Not)
        } else if has("counter") {
            serde_json::from_value(clause).map(Self::Counter)
        } else if has("in") {
            serde_json::from_value(clause).map(Self::In)
        } else if has("other") {
            serde_json::from_value(clause).map(Self::Other)
        } else if has("field") {
            serde_json::from_value(clause).map(Self::Value)
        } else {
            return Err(D::Error::custom(
                "a clause names one of `all`, `any`, `not`, `field` or `counter`",
            ));
        };
        read.map_err(D::Error::custom)
    }
}

/// Holds when every clause holds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct AllClause {
    /// The clauses, at least one.
    #[schema(no_recursion)]
    pub all: Vec<ConditionClause>,
}

/// Holds when at least one clause holds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct AnyClause {
    /// The clauses, at least one.
    #[schema(no_recursion)]
    pub any: Vec<ConditionClause>,
}

/// Holds when its clause does not.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct NotClause {
    /// The clause. The API refuses a `counter` clause under an odd number of enclosing `not` clauses.
    #[schema(no_recursion)]
    pub not: Box<ConditionClause>,
}

/// Compares a field with a value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ValueClause {
    /// The field.
    pub field: ConditionField,
    /// The window of a statistic of `token`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<StatsWindow>,
    /// How the field compares.
    pub op: ConditionOp,
    /// What it compares with.
    pub value: ConditionValue,
}

/// Compares a number field with another number field of the same record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OtherClause {
    /// The field.
    pub field: ConditionField,
    /// The window of a statistic of `token`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<StatsWindow>,
    /// How the field compares.
    pub op: ConditionOp,
    /// The field it compares with.
    pub other: ConditionOperand,
}

/// Tests a text or address field against a list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InClause {
    /// The field.
    pub field: ConditionField,
    /// The values, from 1 to 256.
    #[serde(rename = "in")]
    pub values: Vec<String>,
}

/// Holds once a counter reached its `atLeast` on this record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CounterClause {
    /// The counter's name.
    pub counter: String,
}
