use alloy_primitives::{Bytes, U256};
use near_sdk::{near, FunctionError};

/// EVM hash type, bytes32, aka bits-256
type EthHash = alloy_primitives::B256;

#[near(serializers=[json])]
pub struct EVMTxProofArgs {
    pub state_root: EthHash,
    pub signature: Bytes,
    pub chain_id: u32,
    pub peptide_height: u64,
    pub block_height: u64,
    pub tx_from: [u8; 20],
    pub tx_to: [u8; 20],
    pub tx_nonce: u64,
    pub tx_value: U256,
    pub tx_data: Bytes,
    pub proof: Bytes,
}

#[derive(Debug)]
pub enum ContractError {
    InvalidProof,
    InsufficientData,
}

impl FunctionError for ContractError {
    fn panic(&self) -> ! {
        match self {
            ContractError::InvalidProof => panic!("Invalid proof"),
            ContractError::InsufficientData => panic!("Insufficient data"),
        }
    }
}

pub type Result<T> = core::result::Result<T, ContractError>;

impl TryFrom<Bytes> for EVMTxProofArgs {
    type Error = ContractError;

    fn try_from(value: Bytes) -> Result<Self> {
        // Minimum size: 32+65+4+8+8+20+20+8+32+4 = 201 bytes
        if value.len() < 201 {
            return Err(ContractError::InsufficientData);
        }

        let mut offset = 0;

        // State root (32 bytes)
        let mut state_root = [0u8; 32];
        state_root.copy_from_slice(&value[offset..offset + 32]);
        offset += 32;

        // Signature (65 bytes)
        let signature = value[offset..offset + 65].to_vec();
        offset += 65;

        // Chain ID (4 bytes, big endian)
        let chain_id = u32::from_be_bytes(
            value[offset..offset + 4]
                .try_into()
                .map_err(|_| ContractError::InsufficientData)?,
        );
        offset += 4;

        // Peptide height (8 bytes, big endian)
        let peptide_height = u64::from_be_bytes(
            value[offset..offset + 8]
                .try_into()
                .map_err(|_| ContractError::InsufficientData)?,
        );
        offset += 8;

        // Block height (8 bytes, big endian)
        let block_height = u64::from_be_bytes(
            value[offset..offset + 8]
                .try_into()
                .map_err(|_| ContractError::InsufficientData)?,
        );
        offset += 8;

        // Tx from (20 bytes)
        let mut tx_from = [0u8; 20];
        tx_from.copy_from_slice(&value[offset..offset + 20]);
        offset += 20;

        // Tx to (20 bytes)
        let mut tx_to = [0u8; 20];
        tx_to.copy_from_slice(&value[offset..offset + 20]);
        offset += 20;

        // Tx nonce (8 bytes, big endian)
        let tx_nonce = u64::from_be_bytes(
            value[offset..offset + 8]
                .try_into()
                .map_err(|_| ContractError::InsufficientData)?,
        );
        offset += 8;

        // Tx value (32 bytes)
        let mut tx_value = [0u8; 32];
        tx_value.copy_from_slice(&value[offset..offset + 32]);
        offset += 32;

        // Tx data length (4 bytes, big endian)
        let tx_data_len = u32::from_be_bytes(
            value[offset..offset + 4]
                .try_into()
                .map_err(|_| ContractError::InsufficientData)?,
        ) as usize;
        offset += 4;

        // Check if we have enough data for tx_data and proof
        if value.len() < offset + tx_data_len {
            return Err(ContractError::InsufficientData);
        }

        // Tx data (variable length)
        let tx_data = value[offset..offset + tx_data_len].to_vec();
        offset += tx_data_len;

        // IAVL proof (remaining bytes)
        let proof: Bytes = value.slice(offset..);

        Ok(Self {
            state_root: state_root.try_into().unwrap(),
            signature: signature.try_into().unwrap(),
            chain_id,
            peptide_height,
            block_height,
            tx_from,
            tx_to,
            tx_nonce,
            tx_value: U256::from_be_bytes(tx_value),
            tx_data: tx_data.try_into().unwrap(),
            proof,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloy_primitives::{Bytes, U256, U64};
    use near_sdk::serde::{Deserialize, Serialize};
    use near_sdk::serde_json;

    #[derive(Debug, Serialize, Deserialize)]
    struct TestTxData {
        tx_hash: Bytes,
        tx: Tx,
        proof: Bytes,
    }

    #[derive(Debug, Serialize, Deserialize)]
    struct Tx {
        from: Bytes,
        to: Bytes,
        value: U256,
        input: Bytes,
        nonce: U64,
    }

    #[test]
    fn test_decode_tx_proof() {
        let raw_data = std::fs::read_to_string("testdata/evm-tx-proof.json")
            .expect("Failed to read test data file");
        let json: TestTxData = serde_json::from_str(&raw_data).expect("Failed to parse JSON");

        let args = EVMTxProofArgs::try_from(json.proof).expect("Failed to decode proof");

        // assert_eq!(args.tx_hash(), json.tx_hash.as_ref());
        assert_eq!(args.tx_from, json.tx.from.as_ref());
        assert_eq!(args.tx_to, json.tx.to.as_ref());
        assert_eq!(args.tx_nonce, json.tx.nonce.to::<u64>());
        assert_eq!(args.tx_value, json.tx.value);
        assert_eq!(args.tx_data, json.tx.input);

        // Verify proof is not empty
        assert!(!args.proof.is_empty());
    }

    #[test]
    fn test_decode_insufficient_data() {
        let short_data: Bytes = vec![0u8; 100].into();
        let result = EVMTxProofArgs::try_from(short_data);
        assert!(matches!(result, Err(ContractError::InsufficientData)));
    }
}
