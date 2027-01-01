//! [`SpotChain`], the chain slugs on the wire, and the parse that refuses one the Metastreams way.
//!
//! A slug outside the set answers the typed `UNSUPPORTED_CHAIN`, not serde's own text.

use std::sync::atomic::{AtomicU32, Ordering};

use serde::{Deserialize, Serialize};
use strum::{Display, EnumIter, EnumString, IntoEnumIterator, IntoStaticStr};
use utoipa::ToSchema;

use crate::error::ErrorDetail;
use crate::time::UnixMilliseconds;

/// The chains that this process treats as chains that do not exist, one bit for each.
///
/// The API server sets it once at start. The SDK never sets it.
static HIDDEN: AtomicU32 = AtomicU32::new(0);

/// The chains the API serves spot data for. A process can hide one ([`SpotChain::is_served`]).
#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    Hash,
    Serialize,
    Deserialize,
    ToSchema,
    Display,
    EnumIter,
    EnumString,
    IntoStaticStr,
)]
#[serde(rename_all = "lowercase")]
#[strum(serialize_all = "lowercase")]
pub enum SpotChain {
    /// Solana mainnet.
    #[default]
    Solana,
    /// BNB Smart Chain (EVM).
    Bsc,
    /// Robinhood Chain mainnet (EVM L2).
    Robinhood,
    /// Elysium mainnet (Arbitrum Orbit L2 on HyperEVM). Native gas token is HYPE.
    Elysium,
    /// Ethereum mainnet (EVM L1).
    Ethereum,
    /// Base mainnet (OP Stack L2). Native gas token is ETH.
    Base,
    /// Starknet mainnet. Native gas token is STRK.
    Starknet,
    /// Arc mainnet (Circle's EVM L1). Native gas token is USDC.
    Arc,
    /// HyperEVM mainnet (EVM L1). Native gas token is HYPE.
    #[serde(rename = "hyper_evm")]
    #[strum(serialize = "hyper_evm")]
    HyperEvm,
    /// Ink mainnet (Kraken's OP Stack L2). Native gas token is ETH.
    Ink,
    /// Arbitrum One mainnet (EVM L2). Native gas token is ETH.
    Arbitrum,
    /// Avalanche C-Chain mainnet (EVM L1). Native gas token is AVAX.
    Avalanche,
    /// Monad mainnet (EVM L1). Native gas token is MON.
    Monad,
    /// Optimism mainnet (OP Stack L2). Native gas token is ETH.
    Optimism,
    /// X Layer mainnet (OKX's OP Stack L2). Native gas token is OKB.
    Xlayer,
}

impl SpotChain {
    /// Hides the chain for the rest of the process.
    pub fn hide(self) {
        HIDDEN.fetch_or(self.bit(), Ordering::Relaxed);
    }

    fn bit(self) -> u32 {
        1 << self as u32
    }

    /// Whether this process serves the chain. A hidden chain is an unknown chain.
    #[must_use]
    pub fn is_served(self) -> bool {
        HIDDEN.load(Ordering::Relaxed) & self.bit() == 0
    }

    /// Each chain this process serves.
    pub fn served() -> impl Iterator<Item = Self> {
        Self::iter().filter(|chain| chain.is_served())
    }

    /// The address family the chain's wallets and tokens use.
    #[must_use]
    pub fn address_family(&self) -> AddressFamily {
        match self {
            Self::Solana => AddressFamily::Solana,
            Self::Bsc
            | Self::Robinhood
            | Self::Elysium
            | Self::Ethereum
            | Self::Base
            | Self::Arc
            | Self::HyperEvm
            | Self::Ink
            | Self::Arbitrum
            | Self::Avalanche
            | Self::Monad
            | Self::Optimism
            | Self::Xlayer => AddressFamily::Evm,
            Self::Starknet => AddressFamily::Starknet,
        }
    }
}

/// One chain Metastreams serves, from `GET /v1/chains`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiChain {
    /// The chain's slug, as every `chain` and `chains` parameter takes it.
    pub chain: SpotChain,
    /// The chain's name for user-facing copy.
    pub display_name: String,
    /// The chain's `eth_chainId`. `null` on a chain outside the EVM.
    pub evm_chain_id: Option<u64>,
    /// The ticker of the chain's gas token.
    pub native_symbol: String,
    /// The newest block that the API has stored data from; on Solana, the slot.
    ///
    /// Data of that block and of earlier blocks can still be landing. So the value does not prove
    /// that any data, such as a wallet's balance, is complete up to that block. The value can lag
    /// the stored data by about 5 seconds, and it stands still while the API stops storing the
    /// chain's data. `lastProcessedBlockAt` shows its age. A later request can answer an earlier
    /// block, because servers can differ. `null` until the server first reads a block of the
    /// chain. On Solana, that first read needs a stored native SOL transfer from the last day.
    pub last_processed_block: Option<u64>,
    /// When the chain produced `lastProcessedBlock`. `null` exactly when that field is.
    pub last_processed_block_at: Option<UnixMilliseconds>,
}

/// The address scheme a chain's wallets and tokens share.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AddressFamily {
    /// Solana's ed25519 addresses.
    Solana,
    /// The secp256k1 addresses every EVM chain shares.
    Evm,
    /// Starknet's field-element addresses.
    Starknet,
}

/// The quote asset a token's deepest pool prices against.
#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    Serialize,
    Deserialize,
    ToSchema,
    Display,
    EnumIter,
    EnumString,
)]
#[serde(rename_all = "lowercase")]
#[strum(serialize_all = "lowercase")]
pub enum AnchorToken {
    /// The chain's gas asset.
    #[default]
    Native,
    /// USD Coin.
    Usdc,
    /// Tether USD.
    Usdt,
    /// World Liberty Financial USD.
    Usd1,
    /// Binance USD.
    Busd,
    /// four.meme's launchpad quote.
    Uusd,
    /// Global Dollar (USDG).
    Usdg,
    /// A quote asset this build does not name.
    #[serde(other)]
    Unknown,
}

/// The chain `slug` names. Case-sensitive, with no aliases, so one spelling names each chain.
/// A hidden chain is an unknown slug.
pub fn parse(slug: &str) -> Result<SpotChain, ErrorDetail> {
    slug.parse()
        .ok()
        .filter(|chain: &SpotChain| chain.is_served())
        .ok_or_else(|| ErrorDetail::unsupported_chain(slug))
}

/// `#[serde(deserialize_with)]` helpers that refuse an unknown slug with `UNSUPPORTED_CHAIN`.
pub mod de {
    use serde::de::Error as _;
    use serde::{Deserialize, Deserializer};

    use super::SpotChain;
    use crate::csv::split_csv;
    use crate::error::{ErrorDetail, FieldError};

    /// One slug.
    pub fn required<'de, D: Deserializer<'de>>(d: D) -> Result<SpotChain, D::Error> {
        parse(&String::deserialize(d)?)
    }

    /// One slug of an order body. An unknown slug is a `VALIDATION_ERROR` on its field.
    pub fn order_body<'de, D: Deserializer<'de>>(d: D) -> Result<SpotChain, D::Error> {
        let chain = SpotChain::deserialize(d)?;
        if chain.is_served() { Ok(chain) } else { Err(D::Error::custom("unknown chain")) }
    }

    /// An optional slug. Pair it with `#[serde(default)]`.
    pub fn optional<'de, D: Deserializer<'de>>(d: D) -> Result<Option<SpotChain>, D::Error> {
        Option::<String>::deserialize(d)?.map(|slug| parse(&slug)).transpose()
    }

    /// A list of slugs.
    pub fn list<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<SpotChain>, D::Error> {
        Vec::<String>::deserialize(d)?.iter().map(|slug| parse(slug)).collect()
    }

    /// A `?chains=` CSV of slugs, each kept once. Pair it with `#[serde(default)]`.
    ///
    /// A list that names nothing is refused: an empty scope would read as every chain.
    pub fn csv<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Vec<SpotChain>>, D::Error> {
        let Some(raw) = Option::<String>::deserialize(d)? else {
            return Ok(None);
        };
        let mut chains = Vec::new();
        for slug in split_csv(&raw) {
            let chain = parse(slug)?;
            if !chains.contains(&chain) {
                chains.push(chain);
            }
        }
        if chains.is_empty() {
            let field = FieldError::new("chains", "Name at least one chain.");
            return Err(ErrorDetail::validation(vec![field]).into_de_error());
        }
        Ok(Some(chains))
    }

    fn parse<E: serde::de::Error>(slug: &str) -> Result<SpotChain, E> {
        super::parse(slug).map_err(ErrorDetail::into_de_error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::error::ErrorCode;

    #[test]
    fn aliases_and_casing_variants_are_rejected() {
        for slug in ["sol", "eth", "mainnet", "56", "8453", "Solana", "SOLANA", "Bsc"] {
            let error = parse(slug).expect_err("not a supported slug");
            assert_eq!(error.code, ErrorCode::UnsupportedChain);
        }
    }
}
