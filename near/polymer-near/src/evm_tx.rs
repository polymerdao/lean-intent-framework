use crate::EthHash;
use crate::tx_proof::EVMTxProofArgs;
use alloy::consensus::transaction::RlpEcdsaTx;
use alloy::primitives::{Address, Bytes, keccak256};
use alloy::rpc::types::TransactionRequest;
use anyhow::Result;
use near_sdk::borsh::{BorshDeserialize, BorshSerialize};
use near_sdk::serde::{Deserialize, Serialize};
use near_sdk::{NearSchema, serde_json};

#[derive(BorshDeserialize, BorshSerialize, Serialize, Deserialize, NearSchema)]
#[borsh(crate = "near_sdk::borsh")]
#[serde(crate = "near_sdk::serde")]
pub struct ValidationResult {
    pub msg_hash: String,
    pub tx_json: String,
}

pub struct UnsignedEvmTx {
    tx_request: TransactionRequest,
    /// the payload to be signed
    pub msg_hash: EthHash,
    pub tx_bytes: Bytes,
    pub tx_json: String,
}

impl UnsignedEvmTx {
    pub fn from_args(args: EVMTxProofArgs) -> Result<Self> {
        let tx_request = from_args(args);
        let typed_tx = tx_request
            .clone()
            .build_typed_tx()
            .map_err(|_| anyhow::anyhow!("Failed to build typed transaction"))?;
        let tx = typed_tx
            .eip1559()
            .ok_or_else(|| anyhow::anyhow!("Failed to convert to EIP-1559 transaction"))?;
        let mut buffer = Vec::with_capacity(tx.rlp_encoded_length());
        tx.rlp_encode(&mut buffer);
        let tx_hash = keccak256(&buffer);
        let encoded_tx = Bytes::from(buffer);
        let raw_tx = serde_json::to_string(&tx).unwrap();
        Ok(Self {
            tx_request,
            msg_hash: tx_hash,
            tx_bytes: encoded_tx,
            tx_json: raw_tx,
        })
    }
}

impl From<UnsignedEvmTx> for ValidationResult {
    fn from(tx: UnsignedEvmTx) -> Self {
        Self {
            msg_hash: tx.msg_hash.to_string(),
            tx_json: tx.tx_json,
        }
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
