use near_sdk::{near, FunctionError};

#[near(serializers=[json])]
pub struct EVMTxProofArgs {
    pub state_root: [u8; 32],
    pub signature: Vec<u8>,
    pub chain_id: u32,
    pub peptide_height: u64,
    pub block_height: u64,
    pub tx_from: [u8; 20],
    pub tx_to: [u8; 20],
    pub tx_nonce: u64,
    pub tx_value: [u8; 32],
    pub tx_data: Vec<u8>,
    pub proof: Vec<u8>,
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

impl TryFrom<Vec<u8>> for EVMTxProofArgs {
    type Error = ContractError;

    fn try_from(value: Vec<u8>) -> Result<Self> {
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
        let proof = value[offset..].to_vec();

        Ok(Self {
            state_root,
            signature,
            chain_id,
            peptide_height,
            block_height,
            tx_from,
            tx_to,
            tx_nonce,
            tx_value,
            tx_data,
            proof,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use near_sdk::serde_json;

    fn hex_to_bytes(hex: &str) -> Vec<u8> {
        let hex = hex.strip_prefix("0x").unwrap_or(hex);
        (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
            .collect()
    }

    struct TestTxData<'a> {
        proof: &'a str,
        tx_from: &'a str,
        tx_to: &'a str,
        tx_value: &'a str,
        tx_input: &'a str,
        tx_nonce: &'a str,
    }

    impl<'a> TestTxData<'a> {
        fn from_value(json: &'a serde_json::Value) -> Self {
            let proof = json["proof"].as_str().expect("Missing proof field");

            let tx = &json["tx"];
            let tx_from = tx["from"].as_str().expect("Missing tx.from");
            let tx_to = tx["to"].as_str().expect("Missing tx.to");
            let tx_value = tx["value"].as_str().expect("Missing tx.value");
            let tx_input = tx["input"].as_str().expect("Missing tx.input");
            let tx_nonce = tx["nonce"].as_str().expect("Missing tx.nonce");

            Self {
                proof,
                tx_from,
                tx_to,
                tx_value,
                tx_input,
                tx_nonce,
            }
        }

        fn proof_bytes(&self) -> Vec<u8> {
            hex_to_bytes(self.proof)
        }

        fn nonce(&self) -> u64 {
            u64::from_str_radix(self.tx_nonce.strip_prefix("0x").unwrap(), 16)
                .expect("Invalid nonce")
        }
    }

    #[test]
    fn test_decode_tx_proof() {
        let raw_data = std::fs::read_to_string("testdata/evm-tx-proof.json")
            .expect("Failed to read test data file");
        let json: serde_json::Value =
            serde_json::from_str(&raw_data).expect("Failed to parse JSON");

        let test_data = TestTxData::from_value(&json);
        let proof_bytes = test_data.proof_bytes();

        let args = EVMTxProofArgs::try_from(proof_bytes).expect("Failed to decode proof");

        // Verify decoded values match JSON data
        assert_eq!(args.signature.len(), 65);

        assert_eq!(
            hex::encode(&args.tx_from),
            test_data.tx_from.strip_prefix("0x").unwrap().to_lowercase()
        );

        assert_eq!(
            hex::encode(&args.tx_to),
            test_data.tx_to.strip_prefix("0x").unwrap().to_lowercase()
        );

        assert_eq!(args.tx_nonce, test_data.nonce());

        assert_eq!(
            hex::encode(&args.tx_value),
            format!("{:0>64}", test_data.tx_value.strip_prefix("0x").unwrap())
        );

        assert_eq!(
            hex::encode(&args.tx_data),
            test_data
                .tx_input
                .strip_prefix("0x")
                .unwrap()
                .to_lowercase()
        );

        // Verify proof is not empty
        assert!(!args.proof.is_empty());
    }

    #[test]
    fn test_decode_insufficient_data() {
        let short_data = vec![0u8; 100];
        let result = EVMTxProofArgs::try_from(short_data);
        assert!(matches!(result, Err(ContractError::InsufficientData)));
    }
}
