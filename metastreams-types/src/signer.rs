//! The signer's wire, as <https://docs.metastreams.io> documents it: its settings, the sign
//! request, the answer, and the signer socket's frames.

pub use alloy_primitives::{Address, Bytes, U256};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::address::MultiChainAddress;
use crate::chain::SpotChain;
use crate::decimal::Decimal;
use crate::error::ErrorDetail;
use crate::order::{OrderSide, OrderStrategy};
use crate::time::UnixMilliseconds;

/// An organization's signer settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SignerSettings {
    /// The HTTPS URL that takes the sign requests. `null` sends them to the signer sockets.
    pub callback_url: Option<String>,
    /// The keys whose signatures a callback request may carry.
    pub callback_keys: Vec<CallbackKey>,
    /// Each treasury that Metastreams pays deposits into. Every organization reads the same list.
    pub treasuries: Vec<ListedTreasury>,
    /// Whether the signer takes the swaps of a strategy. A strategy needs it to be placed.
    pub signs_strategies: bool,
    /// When the settings last changed.
    pub updated_at: Option<UnixMilliseconds>,
}

/// One Ed25519 key that signs the callback requests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CallbackKey {
    /// The name a request's signature header gives the key.
    pub kid: String,
    /// The public key.
    pub public_key: PublicKey,
}

/// One treasury of the treasury list the signer settings serve.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ListedTreasury {
    /// The chain the treasury is on.
    pub chain: SpotChain,
    /// The treasury's address on the chain.
    pub address: MultiChainAddress,
    /// The treasury asset: the one token the treasury takes and pays.
    pub asset_address: MultiChainAddress,
    /// When deposits into the treasury start.
    pub active_at: UnixMilliseconds,
}

/// A 32-byte Ed25519 public key, in base58 on the wire, as a Solana address is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ToSchema)]
#[schema(value_type = String, example = "7dHbWXmci3dT8UFYWYZweBLXgycu7Y3iL6trKn1Y7ARj")]
pub struct PublicKey(pub [u8; 32]);

impl Serialize for PublicKey {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&bs58::encode(self.0).into_string())
    }
}

impl<'de> Deserialize<'de> for PublicKey {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        let mut bytes = [0; 32];
        match bs58::decode(&text).onto(&mut bytes) {
            Ok(32) => Ok(Self(bytes)),
            _ => Err(serde::de::Error::custom("expected a 32-byte key in base58")),
        }
    }
}

/// The body of `PUT /v1/signer`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SetSigner {
    /// The HTTPS URL that takes the sign requests, or `null` for the signer sockets. Required.
    #[serde(deserialize_with = "named")]
    pub callback_url: Option<String>,
    /// Whether the signer takes the swaps of a strategy. Absent keeps the setting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signs_strategies: Option<bool>,
}

/// One sign request, as a callback body and a socket's `signRequest` frame carry it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignRequest {
    /// This request's id.
    pub request_id: Uuid,
    /// The swap's id. Every request of one swap carries the same one.
    pub swap_id: Uuid,
    /// The organization the request goes to. A signer refuses a request for another one.
    pub organization_id: Uuid,
    /// The order the swap belongs to.
    pub order_id: Uuid,
    /// The chain the swap runs on.
    pub chain: SpotChain,
    /// The wallet that must sign.
    pub wallet_address: MultiChainAddress,
    /// What the transaction does. Absent on a spot swap.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub purpose: Option<SignPurpose>,
    /// The order's token.
    pub token_address: MultiChainAddress,
    /// Whether the swap buys or sells the token.
    pub side: OrderSide,
    /// What the swap trades, in whole units: native coin on a buy, token on a sell.
    pub amount_in: Decimal,
    /// The least the swap accepts, in whole units of the other asset. On a deposit, the least the
    /// treasury receives.
    pub min_out: Decimal,
    /// Only on a deposit: the treasury the transaction pays.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub treasury_address: Option<MultiChainAddress>,
    /// Only on a deposit: the asset the treasury receives.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub treasury_asset_address: Option<MultiChainAddress>,
    /// Only on a deposit: the order's destination.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cross_chain: Option<DepositDestination>,
    /// Only on a strategy's swap: what fired it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strategy: Option<OrderStrategy>,
    /// The unsigned transaction.
    pub tx: UnsignedTx,
    /// When the request closes.
    pub expires_at: UnixMilliseconds,
}

/// What a sign request's transaction does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SignPurpose {
    /// The wallet pays a Metastreams treasury the deposit of a cross-chain swap.
    CrossChainDeposit,
    /// The wallet swaps in an order that a strategy placed.
    Strategy,
    /// A purpose this build does not name. A signer refuses its request. Read-only: the server
    /// never sends it.
    #[serde(other, skip_serializing)]
    Unknown,
}

/// The destination of the cross-chain swap a deposit starts, as its sign request names it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DepositDestination {
    /// The chain the recipient receives on.
    pub destination_chain: SpotChain,
    /// The token the recipient receives.
    pub destination_token_address: MultiChainAddress,
    /// The wallet that receives the token.
    pub recipient_address: MultiChainAddress,
    /// The least of the token the release accepts, in whole units.
    pub min_out: Decimal,
}

/// The unsigned transaction of a sign request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "chainType")]
pub enum UnsignedTx {
    /// A Solana transaction. Its fees, tip and recent blockhash are set. The wallet pays the fees
    /// and is its only signer.
    #[serde(rename_all = "camelCase")]
    Solana {
        /// The message format.
        version: SolanaTxVersion,
        /// The `VersionedTransaction` with an empty slot per signature, in base64.
        transaction: String,
    },
    /// An EIP-1559 transaction from the wallet, or EIP-7702 type 4 when `delegate` is set.
    #[serde(rename_all = "camelCase")]
    Evm {
        /// The chain id the transaction signs for.
        chain_id: u64,
        /// The transaction's target.
        to: Address,
        /// The native coin the transaction sends, in wei.
        value: U256,
        /// The calldata.
        data: Bytes,
        /// The gas limit.
        gas_limit: u64,
        /// The fee cap per gas, in wei.
        max_fee_per_gas: U256,
        /// The priority fee per gas, in wei.
        max_priority_fee_per_gas: U256,
        /// The EIP-7702 delegate the wallet authorizes. The authorization takes the transaction's
        /// nonce plus one.
        delegate: Option<Address>,
        /// The nonce. Absent: the signer takes the wallet's next nonce.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        nonce: Option<u64>,
    },
}

/// The message format of a Solana transaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SolanaTxVersion {
    /// The legacy message.
    Legacy,
    /// A v0 message, which may load address lookup tables.
    V0,
    /// A v1 message, which sets its compute budget in the header.
    V1,
}

/// A transaction the wallet signed. It holds no field beyond its chain's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "chainType", deny_unknown_fields)]
pub enum SignedTx {
    /// A Solana `VersionedTransaction` with every signature set, in base64.
    #[serde(rename_all = "camelCase")]
    Solana {
        /// The base64 transaction.
        transaction: String,
    },
    /// An EVM transaction in its EIP-2718 encoding.
    #[serde(rename_all = "camelCase")]
    Evm {
        /// The encoded transaction, as 0x-hex.
        raw: Bytes,
    },
}

/// The answer a callback returns: the transaction it signed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignAnswer {
    /// The transaction with the wallet's signature.
    pub tx: SignedTx,
}

/// A frame the server sends on a signer socket.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum SignerServerMessage {
    /// A request the signer may answer.
    SignRequest {
        /// The request.
        data: Box<SignRequest>,
    },
    /// A frame the server refused.
    #[serde(rename_all = "camelCase")]
    Error {
        /// The request the refused frame named, when the server read one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        request_id: Option<Uuid>,
        /// The error, as the REST envelope carries it.
        #[serde(flatten)]
        error: ErrorDetail,
    },
    /// The reply to a client's `ping`.
    Pong,
    /// A frame type from a newer server, which this version does not know. A client skips it.
    #[serde(other, skip_serializing)]
    Unknown,
}

/// A frame a signer sends on its socket.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub enum SignerClientMessage {
    /// The signer signed the request's transaction.
    #[serde(rename_all = "camelCase")]
    Sign {
        /// The request it answers.
        request_id: Uuid,
        /// The transaction with the wallet's signature.
        tx: SignedTx,
    },
    /// The signer refuses the request.
    #[serde(rename_all = "camelCase")]
    Refuse {
        /// The request it answers.
        request_id: Uuid,
    },
    /// Asks for a `pong`.
    Ping,
}

/// An `Option` the body must name. Without `deserialize_with`, serde reads a missing one as `None`.
fn named<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    Option::deserialize(deserializer)
}

#[cfg(test)]
mod tests {
    use super::*;

    use serde_json::json;

    fn request() -> serde_json::Value {
        json!({
            "requestId": "0b7e7c1e-0a1f-4a6e-9c55-3f2b8f0d9a41",
            "swapId": "7d1c0f0e-2b0f-5c0a-8a55-0c9e3f6b1d22",
            "organizationId": "2b4c7a10-3e5f-4d6a-9b8c-1f2e3d4c5b6a",
            "orderId": "5f0c1b9e-6c0b-5a43-9d6e-2f1f0a7f3c11",
            "chain": "bsc",
            "walletAddress": "0x1234567890abcdef1234567890abcdef12345678",
            "tokenAddress": "0x55d398326f99059ff775485246999027b3197955",
            "side": "sell",
            "amountIn": "12.5",
            "minOut": "0.01",
            "tx": {
                "chainType": "evm",
                "chainId": 56,
                "to": "0x1234567890abcdef1234567890abcdef12345678",
                "value": "0x0",
                "data": "0xdeadbeef",
                "gasLimit": 300_000,
                "maxFeePerGas": "0x3b9aca00",
                "maxPriorityFeePerGas": "0x5f5e100",
                "delegate": "0x00000000000000000000000000000000000000aa",
                "nonce": 7,
            },
            "expiresAt": 1_795_000_020_000_u64,
        })
    }

    #[test]
    fn a_spot_request_names_no_deposit_field_and_a_deposit_reads_as_the_guide_shows_it() {
        let spot: SignRequest = serde_json::from_value(request()).expect("a spot request");
        assert_eq!(spot.purpose, None);
        assert_eq!(serde_json::to_value(&spot).expect("a request"), request());

        let mut deposit = request();
        let fields = deposit.as_object_mut().expect("an object");
        fields.insert("purpose".into(), json!("crossChainDeposit"));
        fields.insert("minOut".into(), json!("99.2"));
        fields
            .insert("treasuryAddress".into(), json!("0x7a3c4b0e1d7a3c5e8b6f0a1d2c3e4f5a6b7c8d9e"));
        fields.insert(
            "treasuryAssetAddress".into(),
            json!("0x8ac76a51cc950d9822d68b83fe1ad97b32cd580d"),
        );
        fields.insert(
            "crossChain".into(),
            json!({
                "destinationChain": "solana",
                "destinationTokenAddress": "So11111111111111111111111111111111111111112",
                "recipientAddress": "9xQeWvG816bUx9EPjHmaT23yvVM2ZWbrrpZb9PusVFin",
                "minOut": "0.6248",
            }),
        );
        let read: SignRequest = serde_json::from_value(deposit.clone()).expect("a deposit");
        assert_eq!(read.purpose, Some(SignPurpose::CrossChainDeposit));
        let destination = read.cross_chain.as_ref().expect("a destination");
        assert_eq!(destination.destination_chain, SpotChain::Solana);
        assert_eq!(serde_json::to_value(&read).expect("a request"), deposit);

        deposit["purpose"] = json!("withdrawal");
        let unknown: SignRequest = serde_json::from_value(deposit).expect("an open enumeration");
        assert_eq!(unknown.purpose, Some(SignPurpose::Unknown));
    }

    #[test]
    fn the_socket_frames_read_and_write_as_the_guide_shows_them() {
        let id: Uuid = "0b7e7c1e-0a1f-4a6e-9c55-3f2b8f0d9a41".parse().expect("an id");
        let sign = SignerClientMessage::Sign {
            request_id: id,
            tx: SignedTx::Solana { transaction: "AZx3".into() },
        };
        assert_eq!(
            serde_json::to_value(&sign).expect("a frame"),
            json!({ "action": "sign", "requestId": id, "tx": { "chainType": "solana", "transaction": "AZx3" } })
        );
        assert_eq!(
            serde_json::to_value(SignerClientMessage::Refuse { request_id: id }).expect("a frame"),
            json!({ "action": "refuse", "requestId": id })
        );
        let extra = json!({ "action": "refuse", "requestId": id, "reason": "no" });
        assert!(serde_json::from_value::<SignerClientMessage>(extra).is_err());

        let read = |frame| serde_json::from_value::<SignerServerMessage>(frame).expect("a frame");
        let request = read(json!({ "type": "signRequest", "data": request() }));
        assert!(
            matches!(request, SignerServerMessage::SignRequest { data } if data.request_id == id)
        );
        let refused = read(
            json!({ "type": "error", "requestId": id, "code": "NOT_FOUND", "message": "gone" }),
        );
        assert!(matches!(
            refused,
            SignerServerMessage::Error { request_id: Some(named), error } if named == id && error.message == "gone"
        ));
        assert_eq!(read(json!({ "type": "pong" })), SignerServerMessage::Pong);
        assert_eq!(read(json!({ "type": "notice", "text": "hi" })), SignerServerMessage::Unknown);
    }

    #[test]
    fn the_treasury_list_reads_as_the_guide_shows_it() {
        // The treasury list example of the signer guide at <https://docs.metastreams.io>.
        let listed = json!([{
            "chain": "bsc",
            "address": "0x7a3c000000000000000000000000000000000001",
            "assetAddress": "0x8ac76a51cc950d9822d68b83fe1ad97b32cd580d",
            "activeAt": 1_795_600_000_000_u64,
        }]);

        let treasuries: Vec<ListedTreasury> =
            serde_json::from_value(listed.clone()).expect("the list reads");

        assert_eq!(treasuries[0].chain, SpotChain::Bsc);
        assert_eq!(treasuries[0].active_at, UnixMilliseconds(1_795_600_000_000));
        assert_eq!(serde_json::to_value(&treasuries).expect("the list writes"), listed);
    }
}
