//! [`MultiChainAddress`], a wallet or token address on any spot chain.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize, Serializer};
use thiserror::Error;
use utoipa::openapi::RefOr;
use utoipa::openapi::schema::{ObjectBuilder, Schema, Type};
use utoipa::{PartialSchema, ToSchema};

use crate::chain::AddressFamily;

/// Longest base58 text a 32-byte Solana address encodes to.
const MAX_BASE58_LEN: usize = 44;

/// Bytes in a Solana address.
const SOLANA_ADDRESS_BYTES: usize = 32;

/// Hex digits in an EVM address, after its `0x`.
const EVM_HEX_DIGITS: usize = 40;

/// A Starknet felt has at most 64 hex digits after the `0x`.
const FELT_HEX_DIGITS: usize = 64;

/// The Stark prime as 64 lowercase hex digits. A felt is below it.
const STARK_PRIME_HEX: &str = "0800000000000011000000000000000000000000000000000000000000000001";

/// The EVM zero address, in [`MultiChainAddress`]'s canonical text.
const EVM_ZERO_ADDRESS: &str = "0x0000000000000000000000000000000000000000";

/// A wallet or token address on any spot chain.
///
/// The text is canonical. Solana is base58. EVM is lowercase `0x`-hex. Starknet is `0x` and 64
/// lowercase hex digits. So casing and felt padding do not affect equality or hashing.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Deserialize)]
#[serde(try_from = "String")]
pub struct MultiChainAddress {
    family: AddressFamily,
    text: String,
}

impl MultiChainAddress {
    /// The address family this address belongs to.
    #[must_use]
    pub fn family(&self) -> AddressFamily {
        self.family
    }

    /// Whether this is the EVM zero address, which names no pool.
    #[must_use]
    pub fn is_zero(&self) -> bool {
        self.text == EVM_ZERO_ADDRESS
    }
}

impl FromStr for MultiChainAddress {
    type Err = AddressParseError;

    /// Text that starts with `0x` or `0X` is an EVM or Starknet candidate. 40 hex digits are EVM.
    /// 41 to 64 hex digits are a felt. Shorter text fails. Any other text is a Solana candidate,
    /// so bare hex cannot pass as either.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let address = match s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
            Some(hex) if hex.len() > EVM_HEX_DIGITS => felt_hex(hex).map(|digits| Self {
                family: AddressFamily::Starknet,
                text: format!("0x{digits}"),
            }),
            Some(hex) => is_evm_hex(hex).then(|| Self {
                family: AddressFamily::Evm,
                text: format!("0x{}", hex.to_ascii_lowercase()),
            }),
            None => is_solana_base58(s)
                .then(|| Self { family: AddressFamily::Solana, text: s.to_owned() }),
        };
        address.ok_or_else(|| AddressParseError(s.to_owned()))
    }
}

impl TryFrom<String> for MultiChainAddress {
    type Error = AddressParseError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        value.parse()
    }
}

impl fmt::Display for MultiChainAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

impl Serialize for MultiChainAddress {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl PartialSchema for MultiChainAddress {
    /// An address is its canonical text on the wire.
    fn schema() -> RefOr<Schema> {
        ObjectBuilder::new()
            .schema_type(Type::String)
            .description(Some(
                "An address: base58 on Solana, `0x`-hex on EVM, a `0x` felt on Starknet, 64 digits on output.",
            ))
            .examples(["So11111111111111111111111111111111111111112"])
            .into()
    }
}

impl ToSchema for MultiChainAddress {}

/// The refusal of a string that is not a Solana pubkey, EVM address or Starknet felt.
#[derive(Debug, Error)]
#[error("invalid token address {0:?}: expected a Solana pubkey, EVM address or Starknet felt")]
pub struct AddressParseError(String);

/// Whether `hex` is the 40 hex digits of an EVM address, in any case.
fn is_evm_hex(hex: &str) -> bool {
    hex.len() == EVM_HEX_DIGITS && hex.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Pads the felt `hex` to 64 lowercase digits.
/// Returns `None` for non-hex text, more than 64 digits, or a value of the Stark prime or above.
fn felt_hex(hex: &str) -> Option<String> {
    if hex.len() > FELT_HEX_DIGITS || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let digits = format!("{:0>FELT_HEX_DIGITS$}", hex.to_ascii_lowercase());
    // Lowercase hex of equal length compares like the number it spells.
    (digits.as_str() < STARK_PRIME_HEX).then_some(digits)
}

/// Whether `text` is base58 that decodes to exactly the 32 bytes of a Solana address.
fn is_solana_base58(text: &str) -> bool {
    let mut bytes = [0; SOLANA_ADDRESS_BYTES];
    text.len() <= MAX_BASE58_LEN
        && bs58::decode(text).onto(&mut bytes).is_ok_and(|len| len == SOLANA_ADDRESS_BYTES)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOL_MINT: &str = "So11111111111111111111111111111111111111112";
    const EVM_ADDR: &str = "0xbb4cdb9cbd36b01bd1cbaebf2de08d9173bc095c";
    const STRK_PADDED: &str = "0x04718f5a0fc34cc1af16a1cdee98ffb20c31f5cd61d6ab07201858f4287c938d";
    const STRK_SHORT: &str = "0x4718f5a0fc34cc1af16a1cdee98ffb20c31f5cd61d6ab07201858f4287c938d";

    #[test]
    fn an_address_reads_and_writes_its_canonical_text() {
        for s in [SOL_MINT, EVM_ADDR, STRK_PADDED] {
            let address: MultiChainAddress = s.parse().expect("parses");
            assert_eq!(address.to_string(), s);
            assert_eq!(serde_json::to_value(&address).expect("serializes"), s);
            let read: MultiChainAddress = serde_json::from_value(s.into()).expect("deserializes");
            assert_eq!(read, address);
        }
    }

    #[test]
    fn evm_casing_normalizes_under_either_prefix() {
        for s in [
            "0xBB4CDb9CBd36B01bD1cBaEBF2De08d9173bc095c",
            "0XBB4CDb9CBd36B01bD1cBaEBF2De08d9173bc095c",
        ] {
            let address: MultiChainAddress = s.parse().expect("parses");
            assert_eq!(address.to_string(), EVM_ADDR);
            assert_eq!(address.family(), AddressFamily::Evm);
        }
    }

    #[test]
    fn a_felt_reads_from_41_digits_and_pads_to_64() {
        let padded: MultiChainAddress = STRK_PADDED.parse().expect("64 digits");
        let short: MultiChainAddress = STRK_SHORT.parse().expect("63 digits");
        assert_eq!(padded, short);
        assert_eq!(padded.family(), AddressFamily::Starknet);
        assert_eq!(short.to_string(), STRK_PADDED);
        let upper = format!("0X{}", STRK_PADDED[2..].to_uppercase());
        assert_eq!(upper.parse::<MultiChainAddress>().expect("upper case"), padded);
        let felt_41: MultiChainAddress =
            format!("0x1{}", "0".repeat(40)).parse().expect("41 digits");
        assert_eq!(felt_41.to_string(), format!("0x{:0>64}", format!("1{}", "0".repeat(40))));
    }

    #[test]
    fn a_felt_at_or_above_the_prime_is_refused() {
        let below = "0x0800000000000011000000000000000000000000000000000000000000000000";
        let prime = "0x0800000000000011000000000000000000000000000000000000000000000001";
        assert!(below.parse::<MultiChainAddress>().is_ok());
        assert!(prime.parse::<MultiChainAddress>().is_err());
    }

    #[test]
    fn malformed_text_is_refused() {
        for bad in [
            "",
            "not-an-address",
            "abcdabcdabcdabcdabcdabcdabcdabcdabcdabcd",
            "0xabcd",
            "0x00000000000000000000000000000000000000000000000000000000000000001",
            "0x000000000000000000000000000000000000000000000000000000000000000g",
            "0x0xabcdabcdabcdabcdabcdabcdabcdabcdabcdab",
            "1111111111111111111111111111111",
            "111111111111111111111111111111111",
        ] {
            assert!(bad.parse::<MultiChainAddress>().is_err(), "{bad}");
        }
    }

    #[test]
    fn the_refusal_names_the_text() {
        let error = "nope".parse::<MultiChainAddress>().expect_err("refused");

        assert_eq!(
            error.to_string(),
            "invalid token address \"nope\": expected a Solana pubkey, EVM address or Starknet felt"
        );
    }
}
