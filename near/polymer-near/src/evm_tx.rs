use crate::EthHash;
use crate::tx_proof::EVMTxProofArgs;
use alloy::consensus::transaction::RlpEcdsaTx;
use alloy::primitives::{Address, Bytes, keccak256};
use alloy::rpc::types::TransactionRequest;
use anyhow::Result;

pub struct EvmTx {
    tx_request: TransactionRequest,
}

impl EvmTx {
    pub fn new(args: EVMTxProofArgs) -> Self {
        Self {
            tx_request: from_args(args),
        }
    }

    pub fn encode(self) -> Result<EncodedEvmTx> {
        let tx = self
            .tx_request
            .build_typed_tx()
            .map_err(|_| anyhow::anyhow!("Failed to build typed transaction"))?;
        let tx = tx.eip1559().unwrap();
        let mut buffer = Vec::with_capacity(tx.rlp_encoded_length());
        tx.rlp_encode(&mut buffer);
        let tx_hash = keccak256(&buffer);
        let encoded_tx = Bytes::from(buffer);
        Ok(EncodedEvmTx {
            tx_hash: tx_hash.into(),
            encoded_tx,
        })
    }
}

pub struct EncodedEvmTx {
    pub tx_hash: EthHash,
    pub encoded_tx: Bytes,
}

fn from_args(args: EVMTxProofArgs) -> TransactionRequest {
    TransactionRequest {
        chain_id: Some(args.chain_id),
        from: Some(Address::from(args.tx_from).into()),
        to: Some(Address::from(args.tx_to).into()),
        nonce: Some(args.tx_nonce),
        value: Some(args.tx_value),
        input: args.tx_data.into(),
        max_priority_fee_per_gas: Some(2_000_000_000), // 2 Gwei default tip
        max_fee_per_gas: Some(50_000_000_000),         // 50 Gwei default max fee
        gas: Some(100_000),                            // 100k gas default limit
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
