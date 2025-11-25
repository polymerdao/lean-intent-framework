use alloy::consensus::transaction::RlpEcdsaTx;
use alloy::consensus::{SignableTransaction, Signed, TxEip1559};
use alloy::primitives::{Address, Bytes, PrimitiveSignature, U256, hex, keccak256};
use alloy::rpc::types::TransactionRequest;
use anyhow::Result;
use near_sdk::borsh::{BorshDeserialize, BorshSerialize};
use near_sdk::serde::{Deserialize, Serialize};
use near_sdk::{NearSchema, serde_json};

use crate::tx_proof::EVMTxProofArgs;

/// User order
#[derive(BorshDeserialize, BorshSerialize, Serialize, Deserialize, NearSchema, Default)]
#[borsh(crate = "near_sdk::borsh")]
pub struct Order {
    pub input_chain_id: u64,
    pub input_escrow_address: [u8; 20],
    /// uint256 in Wei
    pub input_value: Vec<u8>,
    pub output_chain_id: u64,
    pub output_recipient: [u8; 20],
    pub output_value: Vec<u8>,
    pub solver_address: [u8; 20],
}

impl Order {
    pub fn order_hash(&self) -> [u8; 32] {
        let bz = serde_json::to_vec(self).unwrap_or_else(|_| vec![]);
        keccak256(&bz).into()
    }
}

/// Result returned from transaction validation
#[derive(BorshDeserialize, BorshSerialize, Serialize, Deserialize, NearSchema)]
#[borsh(crate = "near_sdk::borsh")]
#[serde(crate = "near_sdk::serde")]
pub struct ValidationResult {
    pub msg_hash: String,
    pub tx_json: String,
}

/// Unsigned EVM transaction
pub struct UnsignedEvmTx {
    pub tx: TxEip1559,
}

impl UnsignedEvmTx {
    pub fn from_args(args: EVMTxProofArgs) -> Result<Self> {
        let tx_request = from_args(args);
        let typed_tx = tx_request
            .build_typed_tx()
            .map_err(|_| anyhow::anyhow!("Failed to build typed transaction"))?;
        let tx = typed_tx
            .eip1559()
            .ok_or_else(|| anyhow::anyhow!("Failed to convert to EIP-1559 transaction"))?
            .clone();
        Ok(Self { tx })
    }

    /// Create a release transaction (simple ETH transfer from escrow to solver)
    pub fn from_release(
        chain_id: u64,
        from: [u8; 20],
        to: [u8; 20],
        value: U256,
        nonce: u64,
    ) -> Result<Self> {
        let tx_request = TransactionRequest {
            chain_id: Some(chain_id),
            from: Some(Address::from(from).into()),
            to: Some(Address::from(to).into()),
            nonce: Some(nonce),
            value: Some(value),
            input: Bytes::new().into(),
            max_priority_fee_per_gas: Some(4),
            max_fee_per_gas: Some(50_000_000_000), // 50 Gwei default max fee
            gas: Some(21_000),                     // 21k gas for simple transfer
            transaction_type: Some(TxType::Eip1559.into()),
            ..Default::default()
        };

        let typed_tx = tx_request
            .build_typed_tx()
            .map_err(|_| anyhow::anyhow!("Failed to build typed transaction"))?;
        let tx = typed_tx
            .eip1559()
            .ok_or_else(|| anyhow::anyhow!("Failed to convert to EIP-1559 transaction"))?
            .clone();
        Ok(Self { tx })
    }

    /// Assemble a signed transaction from ECDSA signature
    pub fn into_signed(self, signature: impl Into<PrimitiveSignature>) -> Result<SignedEvmTx> {
        let signed_tx = self.tx.into_signed(signature.into());
        Ok(SignedEvmTx { signed_tx })
    }

    /// Get RLP encoded bytes of the unsigned transaction (preimage of the message hash)
    pub fn rlp_encoded(&self) -> Bytes {
        let mut buffer = Vec::with_capacity(self.tx.rlp_encoded_length());
        self.tx.rlp_encode(&mut buffer);
        Bytes::from(buffer)
    }

    /// Get the message hash to be signed (keccak256 of RLP encoded tx)
    pub fn msg_hash(&self) -> [u8; 32] {
        keccak256(self.rlp_encoded().as_ref()).into()
    }

    /// Get JSON representation of the transaction
    pub fn tx_json(&self) -> String {
        serde_json::to_string(&self.tx).expect("Failed to serialize TxEip1559")
    }

    /// Get JSON value representation of the transaction
    pub fn tx_value(&self) -> serde_json::Value {
        serde_json::to_value(&self.tx).expect("Failed to serialize TxEip1559 to Value")
    }
}

impl From<UnsignedEvmTx> for ValidationResult {
    fn from(tx: UnsignedEvmTx) -> Self {
        Self {
            msg_hash: hex::encode_prefixed(tx.msg_hash()),
            tx_json: tx.tx_json(),
        }
    }
}

/// Signed EVM transaction ready for broadcasting
pub struct SignedEvmTx {
    pub signed_tx: Signed<TxEip1559>,
}

impl SignedEvmTx {
    /// Get EIP-2718 encoded bytes for broadcasting (0x02 || RLP(...))
    pub fn to_broadcast_bytes(&self) -> Bytes {
        let mut buf = Vec::with_capacity(self.signed_tx.eip2718_encoded_length());
        self.signed_tx.eip2718_encode(&mut buf);
        Bytes::from(buf)
    }
}

/// ECDSA signature for EVM transactions
#[derive(Debug, Clone)]
pub struct EvmTxSig {
    pub r: U256,
    pub s: U256,
    pub v: u8,
}

impl From<EvmTxSig> for PrimitiveSignature {
    fn from(sig: EvmTxSig) -> Self {
        let parity = sig.v != 0;
        PrimitiveSignature::new(sig.r, sig.s, parity)
    }
}

/// Ethereum `TransactionType` flags as specified in EIPs [2718], [1559], [2930],
/// [4844], and [7702].
///
/// [2718]: https://eips.ethereum.org/EIPS/eip-2718
/// [1559]: https://eips.ethereum.org/EIPS/eip-1559
/// [2930]: https://eips.ethereum.org/EIPS/eip-2930
/// [4844]: https://eips.ethereum.org/EIPS/eip-4844
/// [7702]: https://eips.ethereum.org/EIPS/eip-7702
#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[doc(alias = "TransactionType")]
pub enum TxType {
    /// Legacy transaction type.
    #[default]
    Legacy = 0,
    /// EIP-2930 transaction type.
    Eip2930 = 1,
    /// EIP-1559 transaction type.
    Eip1559 = 2,
    /// EIP-4844 transaction type.
    Eip4844 = 3,
    /// EIP-7702 transaction type.
    Eip7702 = 4,
}

impl From<TxType> for u8 {
    fn from(value: TxType) -> Self {
        value as Self
    }
}

fn from_args(args: EVMTxProofArgs) -> TransactionRequest {
    TransactionRequest {
        chain_id: Some(args.chain_id),
        from: Some(Address::from(args.tx_from).into()),
        to: Some(Address::from(args.tx_to).into()),
        nonce: Some(args.tx_nonce),
        value: Some(args.tx_value),
        input: args.tx_data.into(),
        max_priority_fee_per_gas: Some(4),
        max_fee_per_gas: Some(50_000_000_000), // 50 Gwei default max fee
        gas: Some(22_000),                     // 22k gas default limit
        transaction_type: Some(TxType::Eip1559.into()),
        ..Default::default()
    }
}
