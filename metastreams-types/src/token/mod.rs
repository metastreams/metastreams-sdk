//! The token object — the platform's most-consumed schema. One object carries a token's
//! identity, its pools, its pricing and liquidity, and its windowed stats.

pub mod annotation;
pub mod fees;
pub mod funding;
pub mod graduation;
pub mod holders;
pub mod platform;
pub mod pool;
pub mod traders;

use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use crate::address::MultiChainAddress;
use crate::chain::SpotChain;
use crate::decimal::Decimal;
use crate::money::UiMoney;
use crate::time::UnixMilliseconds;
use crate::token::annotation::TokenAnnotation;
use crate::token::fees::UiTokenTradeFees;
use crate::token::funding::{FundingSourceKind, FundingStatus};
use crate::token::platform::UiPlatform;
use crate::token::pool::UiTokenPool;

/// Query for `GET /v1/tokens`.
#[derive(Debug, Clone, Serialize, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TokensQuery {
    /// Token addresses, CSV; one to 100. Each reads on every chain in scope of its address family.
    #[serde(with = "crate::csv::tokens")]
    #[param(value_type = String, example = "So11111111111111111111111111111111111111112")]
    pub tokens: Vec<MultiChainAddress>,
    /// Chains to scope to, CSV of the chain slugs. Absent means every spot chain.
    #[serde(default, with = "crate::csv::chains", skip_serializing_if = "Option::is_none")]
    #[param(value_type = Option<String>, example = "solana,bsc")]
    pub chains: Option<Vec<SpotChain>>,
    /// `true` leaves wash trades out of `stats` and out of each pool's 24-hour volume. A wallet
    /// that trades a pool against itself makes wash trades. So does a transaction that buys and
    /// sells the same amount of a token. Across pools, such a transaction leaves `stats` but not
    /// the pools. So the pools can add up to more than `stats`. For known tokens and tokenized
    /// stocks, only these transactions across pools leave. Prices, holders and `totals` never
    /// change. `false` when absent.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[param(example = false)]
    pub exclude_wash: Option<bool>,
}

impl TokensQuery {
    /// The query for `tokens` on `chain` alone, with whole volumes.
    #[must_use]
    pub fn on(chain: SpotChain, tokens: Vec<MultiChainAddress>) -> Self {
        Self { tokens, chains: Some(vec![chain]), exclude_wash: None }
    }
}

/// One token: its market state, decimals and supply. `GET /v1/tokens` answers an array of them.
///
/// `GET /v1/tokens`, `GET /v1/search` and `spot.tokens` fill some figures that the stored row of a
/// wrapped gas token leaves empty. Wrapped SOL is such a token. `POST /v1/trending` and
/// `GET /v1/rwa` send the stored row, and `POST /v1/discovery` sends a card cut from it. None of
/// them fills a figure.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiSpotToken {
    /// The token's market state.
    #[serde(flatten)]
    pub card: UiSpotPulseToken,
    /// Token decimals.
    pub decimals: u8,
    /// Circulating supply: total supply minus burn-sink balances. A token whose supply no
    /// reading backs yet shows its first supply plus its mints, less its burns and the tokens
    /// sent to a burn sink. Market cap and every stored holder percent use it. `0` is unknown.
    /// `GET /v1/tokens` answers SOL's own circulating supply for wrapped SOL. Any other wrapped
    /// gas token answers its wrapper contract's supply.
    #[schema(value_type = Decimal, examples("300000000"))]
    pub supply: Decimal,
    /// Total supply as the token's `totalSupply()` states it, burn sinks included. While that
    /// is unknown or zero, the circulating `supply` instead; `null` only while that is zero too.
    /// `GET /v1/tokens` answers SOL's own total supply for wrapped SOL, and `null` while its
    /// source gives none.
    #[schema(value_type = Option<Decimal>, examples("1000000000"))]
    pub total_supply: Option<Decimal>,
    /// Fully diluted value: price × `totalSupply`. `null` only while `totalSupply` is `null`,
    /// or when the product overflows.
    pub fdv: Option<UiMoney>,
}

/// A token's market state, without its decimals and supply. A discovery column serves it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiSpotPulseToken {
    /// Chain the token trades on.
    pub chain: SpotChain,
    /// Token address.
    pub address: String,
    /// Token name.
    pub name: String,
    /// Token symbol.
    pub symbol: String,
    /// Token artwork on the image CDN.
    pub logo: UiTokenLogo,
    /// Creator address.
    pub creator: String,
    /// The creator wallet's first inbound funding. Always present; its status says whether the
    /// lookup has settled.
    pub dev_funding: UiDevFunding,
    /// Tokens the creator has launched. `null` when no source has counted them.
    pub dev_tokens_created: Option<u32>,
    /// Tokens of the creator that migrated (graduated) off their launchpad. `null` when no
    /// source has counted them.
    pub dev_tokens_migrated: Option<u32>,
    /// Creation timestamp; `0` while unknown.
    pub created_at: UnixMilliseconds,
    /// Launchpad the token launched through; `null` for non-launchpad tokens.
    pub launchpad: Option<String>,
    /// Pool the launchpad pool migrated into; `null` until graduation.
    pub graduated_to_pool: Option<String>,
    /// Venue the graduation pool trades on; `null` until graduation.
    pub graduated_to_dex: Option<String>,
    /// When the token graduated off its launchpad; `null` until graduation.
    pub graduated_at: Option<UnixMilliseconds>,
    /// Bonding-curve completion, 0-100; `null` off launchpad curves.
    #[schema(value_type = Option<Decimal>, examples("87.5"))]
    pub bonding_curve_pct: Option<Decimal>,
    /// Venues the token's top pools trade on, deepest first.
    #[schema(example = json!(["pumpswap", "raydium"]))]
    pub dexes: Vec<String>,
    /// The token's top pools by liquidity, deepest first.
    #[serde(default)]
    pub pools: Vec<UiTokenPool>,

    /// Address of the quote asset in the token's deepest pool; `null` where it is not known.
    pub anchor_address: Option<String>,
    /// Display symbol of that quote asset, on `anchorAddress`'s terms.
    pub anchor_symbol: Option<String>,
    /// Current price.
    pub price: UiMoney,
    /// Current market cap: price × circulating supply; `0` while unknown. `GET /v1/tokens` uses
    /// SOL's own supply for wrapped SOL, and the wrapper contract's for any other wrapped gas token.
    pub market_cap: UiMoney,
    /// Current liquidity; `0` while unknown. For a wrapped gas token whose row holds no pool figure,
    /// `GET /v1/tokens` sums the listed `pools`: up to 25 of the deepest that hold it on either side.
    /// On some chains, it leaves out a pool whose trades do not support its stated depth.
    pub liquidity: UiMoney,
    /// All-time-high price and market cap.
    pub ath: UiTokenAth,

    /// Trailing-window stats, one key per rolling window.
    pub stats: UiTokenStats,
    /// All-time volume and fee totals.
    pub totals: UiTokenTotals,
    /// Holder-risk breakdown.
    pub holders: UiTokenHolders,
    /// On-chain security flags.
    pub security: UiTokenSecurity,
    /// What a trade costs here and where the tax goes; absent where no source states either.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fees: Option<UiTokenTradeFees>,
    /// Off-chain project metadata.
    pub metadata: UiTokenMetadata,
    /// The token's external-platform listings.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub platforms: Vec<UiPlatform>,
    /// Platform-scoped quirk flags the launch carried.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schema(example = json!([{"kind": "mayhem_mode"}]))]
    pub annotations: Vec<TokenAnnotation>,

    /// Last update timestamp; `0` while unknown. Where a wrapped gas token's row holds none,
    /// `GET /v1/tokens` answers when its native coin's USD price was last observed.
    pub updated_at: UnixMilliseconds,
}

/// A token's artwork on the image CDN, one URL per size. Each answers 404 while the CDN holds no
/// artwork for the token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct UiTokenLogo {
    /// 16×16 pixels, for inline icons.
    #[schema(examples(
        "https://cdn.example.com/So11111111111111111111111111111111111111112_16x16.webp"
    ))]
    pub small: String,
    /// 60×60 pixels, for list rows.
    #[schema(examples(
        "https://cdn.example.com/So11111111111111111111111111111111111111112_60x60.webp"
    ))]
    pub medium: String,
    /// The artwork at full size.
    #[schema(examples(
        "https://cdn.example.com/So11111111111111111111111111111111111111112.webp"
    ))]
    pub large: String,
}

/// The creator wallet's first inbound funding.
///
/// `status` separates a lookup still in flight from one that settled on a wallet with no
/// funder to name. Every other field is `null` in both cases.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiDevFunding {
    /// Whether the lookup has settled.
    pub status: FundingStatus,
    /// Funder wallet or exchange address.
    pub address: Option<String>,
    /// What the funder is (exchange, bridge, wallet, …).
    pub source_kind: Option<FundingSourceKind>,
    /// Display label for the funder, e.g. an exchange name.
    pub source_label: Option<String>,
    /// Amount the first funding moved, in the chain's native asset.
    #[schema(value_type = Option<Decimal>, examples("2.5"))]
    pub amount: Option<Decimal>,
    /// When the first funding executed.
    pub funded_at: Option<UnixMilliseconds>,
}

/// All-time-high price and market cap, each with the timestamp it was set. `0` is unknown.
/// Where a wrapped gas token's row holds no high, `GET /v1/tokens` answers its native coin's
/// highest `price`, with a `priceAt` of `0`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiTokenAth {
    /// All-time-high price.
    pub price: UiMoney,
    /// When the all-time-high price was set.
    pub price_at: UnixMilliseconds,
    /// All-time-high market cap.
    pub market_cap: UiMoney,
    /// When the all-time-high market cap was set.
    pub market_cap_at: UnixMilliseconds,
}

/// Trade stats over a trailing window that ends now, not a calendar bucket.
///
/// For a wrapped gas token whose row holds no pool figure, `GET /v1/tokens` counts its pools
/// against the chain's USDC, USDT and DAI, in every window but `30m`. Where the chain's list of
/// these coins is empty, each of these windows sums up to 25 of the token's top pools.
/// On another chain, only `24h.volume` holds that sum while no pair pool is read.
/// When a read holds pair pools, but none pairs the token, `24h.volume` is `0`. A figure of `0`
/// can be unknown.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct UiTokenStats {
    /// Trailing 5 minutes.
    #[serde(rename = "5m")]
    pub m5: UiTokenWindowStats,
    /// Trailing 30 minutes.
    #[serde(rename = "30m")]
    pub m30: UiTokenWindowStats,
    /// Trailing 1 hour.
    #[serde(rename = "1h")]
    pub h1: UiTokenWindowStats,
    /// Trailing 6 hours.
    #[serde(rename = "6h")]
    pub h6: UiTokenWindowStats,
    /// Trailing 24 hours.
    #[serde(rename = "24h")]
    pub h24: UiTokenWindowStats,
}

/// Trade activity over one trailing window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiTokenWindowStats {
    /// Price change over the window, percent.
    #[schema(value_type = Decimal, examples("-3.4"))]
    pub price_change_pct: Decimal,
    /// Trade volume over the window.
    pub volume: UiMoney,
    /// Buy-side trade count.
    pub buy_count: u64,
    /// Sell-side trade count.
    pub sell_count: u64,
    /// Buy-side volume.
    pub buy_volume: UiMoney,
    /// Sell-side volume.
    pub sell_volume: UiMoney,
    // The three window prices are specific to Metastreams. <https://docs.metastreams.io> gives
    // their rules.
    /// The open of the window's oldest live bucket; `null` while unknown.
    pub open_price: Option<UiMoney>,
    /// The highest accepted mark over the window's buckets, which the open can exceed; `null` while unknown.
    pub high_price: Option<UiMoney>,
    /// The lowest accepted mark over the window's buckets, which the open can be below; `null` while unknown.
    pub low_price: Option<UiMoney>,
}

/// All-time trade volume and fee totals.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiTokenTotals {
    /// All-time trade volume.
    pub volume: UiMoney,
    /// All-time fee totals by kind.
    pub fees: UiTokenFees,
}

/// All-time fee totals by kind.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiTokenFees {
    /// Transaction fees. On some older Solana trades, this also holds the venue fee.
    pub transaction: UiMoney,
    /// Validator fees.
    pub validator: UiMoney,
    /// Platform fees.
    pub platform: UiMoney,
    /// Venue fees: what traders paid the pools and launchpads.
    #[serde(default)]
    pub dex: UiMoney,
}

/// Holder-risk breakdown. Every `*Pct` field is a percent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiTokenHolders {
    /// Current holder count.
    pub count: u64,
    /// Whether the tracked balances sum to the verified supply, so `count` is every holder.
    #[serde(default)]
    pub count_proven: bool,
    /// Share of supply held by the top 10 current holders.
    #[schema(value_type = Decimal, examples("34.5"))]
    pub top10_pct: Decimal,
    /// Dev wallet's share of supply.
    #[schema(value_type = Decimal, examples("2.1"))]
    pub dev_pct: Decimal,
    /// Share of supply that the token's own contract holds. `null` until it is read, for a
    /// Solana token, and for a share above the supply. The contract is no holder, so `count`
    /// and `top10Pct` leave it out.
    #[schema(value_type = Option<Decimal>, examples("80"))]
    pub token_contract_pct: Option<Decimal>,
    /// Sniper wallets' share of supply.
    #[schema(value_type = Decimal, examples("1.2"))]
    pub sniper_pct: Decimal,
    /// Sniper wallet count.
    pub sniper_count: u64,
    /// Bundler wallets' share of supply.
    #[schema(value_type = Decimal, examples("0.8"))]
    pub bundler_pct: Decimal,
    /// Bundler wallet count.
    pub bundler_count: u64,
    /// Insider wallets' share of supply.
    #[schema(value_type = Decimal, examples("0.5"))]
    pub insider_pct: Decimal,
    /// Insider wallet count.
    pub insider_count: u64,
    /// Share of supply held by wallets a security source labels malicious, rug pullers included, 0-100.
    #[schema(value_type = Decimal, examples("0.1"))]
    pub phishing_pct: Decimal,
    /// Wallets that ever traded this token while carrying a malicious-actor label. The count
    /// never falls, unlike `phishingPct`.
    pub phishing_count: u64,
    /// Fresh-wallet share of supply.
    #[schema(value_type = Decimal, examples("5.0"))]
    pub fresh_wallet_pct: Decimal,
    /// Fresh wallet count.
    pub fresh_wallet_count: u64,
    /// fomo.family wallets' share of supply.
    #[schema(value_type = Decimal, examples("1.1"))]
    pub fomo_pct: Decimal,
    /// fomo.family wallet count.
    pub fomo_count: u64,
    /// Pro-trader wallets' share of supply.
    #[schema(value_type = Decimal, examples("3.2"))]
    pub pro_trader_pct: Decimal,
    /// Pro-trader wallet count.
    pub pro_trader_count: u64,
    /// Share of current holders a known exchange funded, 0-100. Counted against every holder,
    /// so a token with funding lookups still in flight reads low rather than absent.
    #[schema(value_type = Decimal, examples("18.0"))]
    pub funded_by_cex_pct: Decimal,
}

/// Contract-security flags. Solana reads them on-chain; a contract scan reads them on the EVM
/// chains.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiTokenSecurity {
    /// Mint authority revoked.
    pub mint_disabled: bool,
    /// Freeze authority present.
    pub transfer_blockable: bool,
    /// LP permanently unavailable (burnt + locked), 0-100. Metastreams reads LP burn on Solana
    /// only, so it is `null` on EVM chains.
    #[schema(value_type = Option<Decimal>, examples("100"))]
    pub lp_burnt_pct: Option<Decimal>,
    /// Transfer fee the token's own contract charges, in basis points — `250` is 2.50%.
    /// `null` when no source has scored the contract.
    #[schema(value_type = Option<u16>, example = 250)]
    pub transfer_fee_bps: Option<u16>,
    /// What a buy costs in total, in basis points — every fee layer the token's venue charges,
    /// summed. `null` when no source states a rate, or when the pool's fee is not known.
    #[schema(value_type = Option<u16>, example = 100)]
    pub total_buy_bps: Option<u16>,
    /// What a sell costs in total, in basis points; see `totalBuyBps`.
    #[schema(value_type = Option<u16>, example = 200)]
    pub total_sell_bps: Option<u16>,
    /// The token contract's own cut of a buy, in basis points; one layer of `totalBuyBps`.
    /// `null` when the launchpad states no rate.
    #[schema(value_type = Option<u16>, example = 100)]
    pub buy_tax_bps: Option<u16>,
    /// The token contract's own cut of a sell, in basis points; see `buyTaxBps`.
    #[schema(value_type = Option<u16>, example = 200)]
    pub sell_tax_bps: Option<u16>,
    /// Address of the asset the token pays its tax back to holders in.
    /// `null` where no holder payout is known; it does not prove the token pays none.
    #[schema(value_type = Option<String>)]
    pub dividend_token: Option<String>,
    /// Balance of this token a wallet holds to qualify for a payout, in whole tokens.
    #[schema(value_type = Option<Decimal>, examples("10000"))]
    pub dividend_min_holding: Option<Decimal>,
    /// Share of supply held by wallets a security source labels malicious, rug pullers included, 0-100.
    #[schema(value_type = Decimal, examples("2.0"))]
    pub rug_pct: Decimal,
    /// Whether the flags prove a scam: an EVM honeypot, or a sell cut of 100%.
    /// `false` does not prove the token is safe.
    pub is_scam: bool,
}

/// Off-chain project metadata; every field nullable.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiTokenMetadata {
    /// Project description.
    pub description: Option<String>,
    /// Project website.
    pub website: Option<String>,
    /// Project Twitter/X handle or URL.
    pub twitter: Option<String>,
    /// Project Telegram handle or URL.
    pub telegram: Option<String>,
    /// Project Discord invite URL.
    pub discord: Option<String>,
    /// How many other tokens have claimed the same Twitter/X account; above zero, the handle
    /// is recycled. Not yet counted, so always `0`.
    // The token view stores the handle but never counts its reuse.
    pub twitter_reuse_count: u64,
}
