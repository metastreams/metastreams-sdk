//! Launchpad fee claims: the payouts wallets received, and one token's claimed totals
//! per recipient.

use serde::{Deserialize, Serialize};
use strum::{Display, EnumString};
use utoipa::openapi::schema::Object;
use utoipa::{IntoParams, ToSchema};

use crate::address::MultiChainAddress;
use crate::chain::SpotChain;
use crate::decimal::Decimal;
use crate::schema::{enum_values, open_enumeration};
use crate::time::UnixMilliseconds;

/// Claims per page when a query names no `limit`.
pub const FEE_CLAIMS_LIMIT_DEFAULT: u32 = 20;
/// Most claims one page holds.
pub const FEE_CLAIMS_LIMIT_MAX: u32 = 100;

/// How a claim paid out.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Display, EnumString, ToSchema,
)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum FeeClaimKind {
    /// A payout or credit attributable to one token.
    ///
    /// Some venues credit a recipient per token. The later withdrawal across tokens is a
    /// [`Self::Withdraw`].
    Distribute,
    /// A withdrawal from a creator-wide vault that names no token.
    ///
    /// Only a venue with no per-token credit emits its withdrawal as a collect.
    Collect,
    /// A withdrawal of money that earlier distributes credited. It spans every token that pays
    /// the account. Its recipient is that account.
    ///
    /// A sum of every claim must skip it, or it counts the same money twice.
    Withdraw,
    /// A trader's cashback: the part of the trading fees that the launchpad returns to the
    /// trader. It names no token.
    Cashback,
    /// A holder's payout from a holder rewards coin's creator fees.
    ///
    /// The server stores it as a distribute with no share, so only a read derives this kind.
    HolderReward,
    /// A kind this build does not name. The server never sends it, and a query cannot name it.
    #[serde(other, skip_serializing)]
    #[strum(disabled)]
    Unknown,
}

/// Query for `GET /v1/fee-claims`. It names `wallets`, `tokens` or both. Each address reads on
/// every chain in scope of its address family.
#[derive(Debug, Clone, Default, Serialize, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FeeClaimsQuery {
    /// Recipient wallet addresses, CSV; 1 to 100.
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
    #[param(value_type = Option<String>, example = "8SizZ9gzykXwuruL9rWS7oz4YJQL4gw4eEq3pvKXpump")]
    pub tokens: Option<Vec<MultiChainAddress>>,
    /// Chains to scope to, CSV of the chain slugs. Absent means every spot chain.
    #[serde(default, with = "crate::csv::chains", skip_serializing_if = "Option::is_none")]
    #[param(value_type = Option<String>, example = "solana,bsc")]
    pub chains: Option<Vec<SpotChain>>,
    /// Claim kinds to keep, CSV. Absent keeps what a wallet receives: `distribute`, `collect`,
    /// `cashback` and `holder_reward`.
    #[serde(default, with = "crate::csv", skip_serializing_if = "Option::is_none")]
    #[param(value_type = Option<String>, example = "distribute,collect")]
    pub kinds: Option<Vec<FeeClaimKind>>,
    /// Claims per page, 1 to 100; 20 when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[param(minimum = 1, maximum = 100)]
    pub limit: Option<u32>,
    /// Opaque cursor from the previous page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
}

impl FeeClaimsQuery {
    /// The page size after the default and the clamp.
    #[must_use]
    pub fn limit(&self) -> u32 {
        self.limit.unwrap_or(FEE_CLAIMS_LIMIT_DEFAULT).clamp(1, FEE_CLAIMS_LIMIT_MAX)
    }
}

/// Claimed fees in one quote asset.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiFeeClaimAmount {
    /// Asset the fees paid in. A native coin reads as its wrapped token, such as WSOL.
    pub quote_asset: String,
    /// Claimed amount in whole units of `quoteAsset`.
    pub amount: Decimal,
    /// USD value, each claim at its claim time.
    pub amount_usd: Decimal,
}

/// One launchpad fee payout a wallet received.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiFeeClaim {
    /// Chain the claim landed on.
    pub chain: SpotChain,
    /// Wallet that received the payout.
    pub recipient: String,
    /// Token whose fees the claim paid; `null` when the kind names no token.
    pub token: Option<String>,
    /// Asset the payout is in. A native coin reads as its wrapped token, such as WSOL.
    pub quote_asset: String,
    /// Payout in whole units of `quoteAsset`.
    pub amount: Decimal,
    /// USD value of the payout at claim time.
    pub amount_usd: Decimal,
    /// The fee share that applied to the payout, in basis points. `null` for a collect, a
    /// cashback or a holder reward.
    pub bps: Option<u16>,
    /// How the claim paid out.
    #[schema(schema_with = open_fee_claim_kind)]
    pub kind: FeeClaimKind,
    /// Signature of the claim's transaction.
    pub signature: String,
    /// On-chain time of the claim.
    pub timestamp: UnixMilliseconds,
}

/// What one wallet received in claims of one kind from one token.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiClaimTotal {
    /// Chain the claims landed on.
    pub chain: SpotChain,
    /// Wallet that received the claims.
    pub recipient: String,
    /// Token whose fees the claims paid; `null` when the kind names no token.
    pub token: Option<String>,
    /// How the claims paid out.
    #[schema(schema_with = open_fee_claim_kind)]
    pub kind: FeeClaimKind,
    /// Received amounts, one entry per quote asset.
    pub amounts: Vec<UiFeeClaimAmount>,
    /// USD value of `amounts`, each claim priced at its claim time.
    pub amount_usd: Decimal,
    /// Number of claims in the total.
    pub claim_count: u64,
    /// Time of the newest claim.
    pub last_claim_at: UnixMilliseconds,
}

/// One page of `GET /v1/fee-claims`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiFeeClaims {
    /// The claims, newest first.
    pub claims: Vec<UiFeeClaim>,
    /// Cursor for the next page; `null` on the last page.
    pub next_cursor: Option<String>,
    /// Whether a next page exists.
    pub has_more: bool,
    /// Per wallet, token and kind: what the wallet received, highest USD value first, at most 100.
    /// Only the first page of a read that names `wallets` and no `tokens` carries it.
    pub totals: Option<Vec<UiClaimTotal>>,
}

/// Query for `GET /v1/fee-claims/totals`. Each token reads on every chain in scope of its
/// address family.
#[derive(Debug, Clone, Serialize, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FeeClaimTotalsQuery {
    /// Token addresses, CSV; one to 10.
    #[serde(with = "crate::csv::tokens")]
    #[param(value_type = String, example = "8SizZ9gzykXwuruL9rWS7oz4YJQL4gw4eEq3pvKXpump")]
    pub tokens: Vec<MultiChainAddress>,
    /// Chains to scope to, CSV of the chain slugs. Absent means every spot chain.
    #[serde(default, with = "crate::csv::chains", skip_serializing_if = "Option::is_none")]
    #[param(value_type = Option<String>, example = "solana,bsc")]
    pub chains: Option<Vec<SpotChain>>,
}

/// The platform of a `social` fee-share recipient.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum UiSocialPlatform {
    /// pump.fun itself.
    Pump,
    /// X.
    X,
    /// GitHub.
    Github,
    /// A platform that the API does not name.
    Other,
}

/// The social-platform user that a `social` fee-share recipient pays. A client looks up the
/// user's profile by its id.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiFeeShareSocial {
    /// Platform the user is on.
    pub platform: UiSocialPlatform,
    /// The user's id on the platform, such as a numeric GitHub user id.
    #[schema(example = "46613979")]
    pub user_id: String,
}

/// One recipient of a token's creator fees, and what it claimed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiFeeClaimRecipient {
    /// Wallet that receives the fees.
    pub address: String,
    /// Known name of the wallet, such as an exchange.
    pub label: Option<String>,
    /// Claimed fees of this token, one entry per quote asset.
    pub claimed: Vec<UiFeeClaimAmount>,
    /// USD value of `claimed`.
    pub amount_usd: Decimal,
    /// Claims of this token.
    pub claim_count: u64,
    /// Time of the newest claim of this token; `null` before the first.
    pub last_claim_at: Option<UnixMilliseconds>,
    /// Claims that name no token. They span every token: a creator's collects and a social
    /// recipient's withdrawals. Only a fee-share recipient carries them.
    pub wallet_wide: Vec<UiFeeClaimAmount>,
    /// The user a `social` recipient pays; `null` for any other recipient.
    pub social: Option<UiFeeShareSocial>,
}

/// What a token's holders received from its holder rewards.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiHolderRewards {
    /// Fees paid to every holder, one entry per quote asset.
    pub claimed: Vec<UiFeeClaimAmount>,
    /// USD value of `claimed`.
    pub amount_usd: Decimal,
    /// Payout transactions. One transaction pays up to eight holders.
    pub claim_count: u64,
    /// Time of the newest payout; `null` before the first.
    pub last_claim_at: Option<UnixMilliseconds>,
    /// The holders paid the most in USD, most first.
    pub top_recipients: Vec<UiFeeClaimRecipient>,
}

/// One token's claimed creator fees, per recipient, on one chain.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiTokenFeeClaims {
    /// Chain the token trades on.
    pub chain: SpotChain,
    /// Token address.
    pub address: String,
    /// Fee recipients: the wallets the token pays its creator fee to, in config order, then
    /// every other claimer. A holder's payout counts only under `holders`.
    pub recipients: Vec<UiFeeClaimRecipient>,
    /// What the holders received; `null` when the token pays no holder fee.
    pub holders: Option<UiHolderRewards>,
}

/// The published `kind` schema. It is an open string, because launchpads add claim kinds.
fn open_fee_claim_kind() -> Object {
    open_enumeration(
        "How the claim paid out. This is an open enumeration: new kinds join, so keep a value \
         you do not recognize.",
        enum_values::<FeeClaimKind>(),
    )
}
