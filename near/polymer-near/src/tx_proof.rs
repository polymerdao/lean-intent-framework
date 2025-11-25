use std::fmt::Display;

use alloy::primitives::{Bytes, U256, keccak256};
use k256::ecdsa::{RecoveryId, Signature as K256Signature, VerifyingKey};
use near_sdk::{FunctionError, env::sha256};

use crate::EthHash;

#[derive(Debug)]
pub struct EVMTxProofArgs {
    pub state_root: EthHash,
    pub signature: Bytes,
    pub chain_id: u64,
    pub tx_index: u32,
    pub block_height: u64,
    pub tx_from: [u8; 20],
    pub tx_to: [u8; 20],
    pub tx_nonce: u64,
    pub tx_value: U256,
    pub tx_data: Bytes,
    pub proof: Bytes,
    // Zero-copy optimization: store original proof and tx byte boundaries
    tx_bytes_start: usize,
    tx_bytes_end: usize,
    original_proof: Bytes,
}

#[derive(Debug)]
pub enum ContractError {
    InvalidProof,
    InsufficientData,
    InvalidMembershipProof(VerifyMembershipError),
    InvalidSignature,
    InvalidPayload,
    // Order validation errors
    OrderIdMismatch,
    EscrowOrderIdMismatch,
    FillOrderIdMismatch,
    InvalidOrderId,
    FillDeadlinePassed,
    OrderExpired,
    InvalidFillAmount,
    InvalidFillRecipient,
    InvalidFillToken,
    InvalidFillChainId,
}

impl Display for ContractError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}", self)
    }
}

impl FunctionError for ContractError {
    fn panic(&self) -> ! {
        match self {
            ContractError::InvalidProof => panic!("Invalid proof"),
            ContractError::InsufficientData => panic!("Insufficient data"),
            ContractError::InvalidMembershipProof(error) => error.panic(),
            ContractError::InvalidSignature => panic!("Invalid signature"),
            ContractError::InvalidPayload => panic!("Invalid payload"),
            ContractError::OrderIdMismatch => panic!("Order ID mismatch between escrow and fill proofs"),
            ContractError::EscrowOrderIdMismatch => panic!("Order ID does not match escrow proof tx calldata"),
            ContractError::FillOrderIdMismatch => panic!("Order ID does not match fill proof tx calldata"),
            ContractError::InvalidOrderId => panic!("Invalid order ID format in calldata"),
            ContractError::FillDeadlinePassed => panic!("Fill deadline has passed"),
            ContractError::OrderExpired => panic!("Order has expired"),
            ContractError::InvalidFillAmount => panic!("Fill amount does not match order output"),
            ContractError::InvalidFillRecipient => panic!("Fill recipient does not match order output"),
            ContractError::InvalidFillToken => panic!("Fill token does not match order output"),
            ContractError::InvalidFillChainId => panic!("Fill chain ID does not match order output"),
        }
    }
}

pub type Result<T> = core::result::Result<T, ContractError>;

impl TryFrom<Bytes> for EVMTxProofArgs {
    type Error = ContractError;

    /// Try to decode the EVM tx proof from the given bytes
    /// Refer to payload-signer for proof encoding/decoding details
    fn try_from(value: Bytes) -> Result<Self> {
        // Minimum size: 32+65+4+100 = 201 bytes (state_root + signature + offset + min eth_tx)
        if value.len() < 201 {
            return Err(ContractError::InsufficientData);
        }

        // State root (32 bytes)
        let state_root = value[0..32]
            .try_into()
            .map_err(|_| ContractError::InsufficientData)?;

        // Signature (65 bytes)
        let signature = value.slice(32..97);

        // IAVL proof start offset (4 bytes, big endian)
        let iavl_proof_start_offset = u32::from_be_bytes(
            value[97..101]
                .try_into()
                .map_err(|_| ContractError::InsufficientData)?,
        ) as usize;

        // Validate IAVL proof start offset
        if iavl_proof_start_offset > value.len() {
            return Err(ContractError::InsufficientData);
        }

        // ETH TX section starts at offset 101 and ends at iavl_proof_start_offset
        let eth_tx_start = 101;
        let eth_tx_bytes = &value[eth_tx_start..iavl_proof_start_offset];

        // Minimum eth_tx size: 8+8+4+20+20+8+32 = 100 bytes
        if eth_tx_bytes.len() < 100 {
            return Err(ContractError::InsufficientData);
        }

        let mut eth_offset = 0;

        // Chain ID (8 bytes, big endian)
        let chain_id = u64::from_be_bytes(
            eth_tx_bytes[eth_offset..eth_offset + 8]
                .try_into()
                .map_err(|_| ContractError::InsufficientData)?,
        );
        eth_offset += 8;

        // Block height (8 bytes, big endian)
        let block_height = u64::from_be_bytes(
            eth_tx_bytes[eth_offset..eth_offset + 8]
                .try_into()
                .map_err(|_| ContractError::InsufficientData)?,
        );
        eth_offset += 8;

        // Tx index (4 bytes, big endian)
        let tx_index = u32::from_be_bytes(
            eth_tx_bytes[eth_offset..eth_offset + 4]
                .try_into()
                .map_err(|_| ContractError::InsufficientData)?,
        );
        eth_offset += 4;

        // Tx from (20 bytes)
        let tx_from = eth_tx_bytes[eth_offset..eth_offset + 20]
            .try_into()
            .map_err(|_| ContractError::InsufficientData)?;
        eth_offset += 20;

        // Tx to (20 bytes)
        let tx_to = eth_tx_bytes[eth_offset..eth_offset + 20]
            .try_into()
            .map_err(|_| ContractError::InsufficientData)?;
        eth_offset += 20;

        // Tx nonce (8 bytes, big endian)
        let tx_nonce = u64::from_be_bytes(
            eth_tx_bytes[eth_offset..eth_offset + 8]
                .try_into()
                .map_err(|_| ContractError::InsufficientData)?,
        );
        eth_offset += 8;

        // Tx value (32 bytes)
        let tx_value_bytes: [u8; 32] = eth_tx_bytes[eth_offset..eth_offset + 32]
            .try_into()
            .map_err(|_| ContractError::InsufficientData)?;
        let tx_value = U256::from_be_bytes(tx_value_bytes);
        eth_offset += 32;

        // Tx data (remaining bytes in eth_tx section)
        let tx_data = value.slice(eth_tx_start + eth_offset..iavl_proof_start_offset);

        // IAVL proof (remaining bytes from iavl_proof_start_offset)
        let proof = value.slice(iavl_proof_start_offset..);

        Ok(Self {
            state_root,
            signature,
            chain_id,
            tx_index,
            block_height,
            tx_from,
            tx_to,
            tx_nonce,
            tx_value,
            tx_data,
            proof,
            // Store the original proof bytes and tx boundaries for zero-copy hashing
            tx_bytes_start: eth_tx_start,
            tx_bytes_end: iavl_proof_start_offset,
            original_proof: value,
        })
    }
}

impl EVMTxProofArgs {
    /// Derive the EthTx value hash according to EthTx.Value() logic in Go
    /// Zero-copy optimization: directly slice the tx bytes from original proof
    pub fn derive_tx_hash(&self) -> EthHash {
        let hash_vec = keccak256(&self.original_proof[self.tx_bytes_start..self.tx_bytes_end]);
        EthHash::from(hash_vec)
    }

    pub fn verify_tx(&self, signer_chain_id: u64, signer_address: &[u8; 20]) -> Result<()> {
        let key = format!(
            "chain/{}/storedTxs/{}/{}/{}",
            self.chain_id, "proof_api", self.block_height, self.tx_index,
        );
        println!("key: {}", key);
        println!("EvmTxProofArgs: {:?}", self);

        // verify derived tx hash is committed to IAVL merkle tree with correct state root
        let value = self.derive_tx_hash();
        verify_membership(&self.state_root, key.as_bytes(), &value, &self.proof)?;

        // verify state root is signed correctly by the signer
        verify_signature(
            &self.state_root,
            signer_chain_id,
            &self.signature,
            signer_address,
        )
    }
}

#[derive(Debug)]
pub enum VerifyMembershipError {
    InvalidMembershipProof(String),
    InvalidStateRoot(Bytes),
}

impl FunctionError for VerifyMembershipError {
    fn panic(&self) -> ! {
        match self {
            VerifyMembershipError::InvalidMembershipProof(msg) => {
                panic!("Invalid membership proof: {}", msg)
            }
            VerifyMembershipError::InvalidStateRoot(state_root) => {
                panic!("Invalid state root: {:?}", state_root)
            }
        }
    }
}

impl From<VerifyMembershipError> for Result<()> {
    fn from(error: VerifyMembershipError) -> Self {
        Err(ContractError::InvalidMembershipProof(error))
    }
}

pub fn verify_membership(
    app_hash: &[u8; 32],
    key: &[u8],
    value: &[u8; 32],
    proof: &[u8],
) -> Result<()> {
    let proof_len = proof.len();
    // first make sure we have enough data to read the start of the first path
    if proof_len < 2 {
        return VerifyMembershipError::InvalidMembershipProof(
            "can't read start of first path".to_string(),
        )
        .into();
    }

    let number_of_paths: usize = proof[0].into();
    let path_zero_start: usize = proof[1].into();

    if path_zero_start >= proof_len {
        return VerifyMembershipError::InvalidMembershipProof("can't read first path".to_string())
            .into();
    }

    let hashed_value = sha256(value);

    let mut pre_hash = {
        let mut pre_hash_data = proof[2..path_zero_start].to_vec();
        pre_hash_data.extend_from_slice(key);
        pre_hash_data.extend_from_slice(&[32u8; 1]);
        pre_hash_data.extend_from_slice(&hashed_value);
        sha256(&pre_hash_data)
    };

    let mut offset: usize = path_zero_start;

    for _ in 0..number_of_paths {
        if offset + 1 >= proof_len {
            return VerifyMembershipError::InvalidMembershipProof("can't read offsets".to_string())
                .into();
        }

        let suffix_start: usize = proof[offset].into();
        let suffix_end: usize = proof[offset + 1].into();

        if offset + suffix_end > proof_len {
            return VerifyMembershipError::InvalidMembershipProof("can't read path".to_string())
                .into();
        }

        pre_hash = {
            let mut pre_hash_data = proof[offset + 2..offset + suffix_start].to_vec();
            pre_hash_data.extend_from_slice(&pre_hash);
            pre_hash_data.extend_from_slice(&proof[offset + suffix_start..offset + suffix_end]);
            sha256(&pre_hash_data)
        };

        offset = offset + suffix_end;
    }

    if pre_hash.as_slice() != *app_hash {
        return VerifyMembershipError::InvalidStateRoot(Bytes::from(pre_hash)).into();
    }

    Ok(())
}

/// Construct payload for signing per opstack signer specs
/// Matches getSignedDataForPayload in evm_test.go
fn get_signed_data_for_payload(root_hash: &[u8; 32], chain_id: u64) -> [u8; 32] {
    let mut buf = Vec::with_capacity(96);

    // Add 32 zero bytes (empty hash)
    buf.extend_from_slice(&[0u8; 32]);

    // Add chain ID as 32 bytes (big endian)
    let mut chain_id_bytes = [0u8; 32];
    chain_id_bytes[24..32].copy_from_slice(&chain_id.to_be_bytes());
    buf.extend_from_slice(&chain_id_bytes);

    // Create payload: root_hash (32 bytes) + height (8 bytes, always 0)
    let mut payload = Vec::with_capacity(40);
    payload.extend_from_slice(root_hash);
    payload.extend_from_slice(&[0u8; 8]); // height is always 0 (deprecated peptide height)

    // Add keccak256 of payload
    let payload_hash = keccak256(&payload);
    buf.extend_from_slice(payload_hash.as_slice());

    // Return keccak256 of the entire buffer
    let final_hash = keccak256(&buf);
    final_hash.into()
}

/// Verify signature matches expected signer address with payload of {root hash, chain ID}
/// NOTE: signature bytes are expected to have EVM special v offset (27/28)
fn verify_signature(
    root_hash: &[u8; 32],
    signer_chain_id: u64,
    signature: &[u8],
    expected_signer_address: &[u8; 20],
) -> Result<()> {
    if signature.len() != 65 {
        return Err(ContractError::InvalidSignature);
    }

    // Check v value is valid (27 or 28 for EVM compatibility)
    let v = signature[64];
    if v != 27 && v != 28 {
        return Err(ContractError::InvalidSignature);
    }

    // Construct the signed payload
    let signed_payload = get_signed_data_for_payload(root_hash, signer_chain_id);

    // Prepare signature with v adjusted for recovery (0 or 1)
    let mut sig_bytes = [0u8; 65];
    sig_bytes[..64].copy_from_slice(&signature[..64]);
    sig_bytes[64] = v - 27; // reverse evm special v offset

    let recovery_id =
        RecoveryId::try_from(sig_bytes[64]).map_err(|_| ContractError::InvalidSignature)?;

    let signature_obj =
        K256Signature::try_from(&sig_bytes[..64]).map_err(|_| ContractError::InvalidSignature)?;

    let recovered_key =
        VerifyingKey::recover_from_prehash(&signed_payload, &signature_obj, recovery_id)
            .map_err(|_| ContractError::InvalidSignature)?;

    // Convert public key to Ethereum address (keccak256 hash of public key, take last 20 bytes)
    let pub_key_bytes = recovered_key.to_encoded_point(false);
    let pub_key_uncompressed = &pub_key_bytes.as_bytes()[1..]; // Skip the 0x04 prefix
    let address_hash = keccak256(pub_key_uncompressed);
    let recovered_address = &address_hash.as_slice()[12..32]; // Take last 20 bytes

    // Compare recovered address with expected signer address
    if recovered_address != expected_signer_address {
        return Err(ContractError::InvalidSignature);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloy::primitives::{Bytes, U32, U64, U256};
    use near_sdk::serde::{Deserialize, Serialize};
    use near_sdk::serde_json;

    #[derive(Debug, Serialize, Deserialize)]
    struct TestTxData {
        tx_hash: Bytes,
        tx: Tx,
        proof: Bytes,
        signer_address: Bytes,
    }

    #[derive(Debug, Serialize, Deserialize)]
    struct Tx {
        from: Bytes,
        to: Bytes,
        value: U256,
        input: Bytes,
        nonce: U64,
        tx_index: U32,
    }

    #[test]
    #[ignore = "requires testdata/evm-tx-proof.json"]
    fn test_decode_tx_proof() {
        let raw_data = std::fs::read_to_string("testdata/evm-tx-proof.json")
            .expect("Failed to read test data file");
        let json: TestTxData = serde_json::from_str(&raw_data).expect("Failed to parse JSON");

        let args = EVMTxProofArgs::try_from(json.proof).expect("Failed to decode proof");

        // assert_eq!(args.tx_hash(), json.tx_hash.as_ref());
        assert_eq!(args.tx_from, json.tx.from.as_ref());
        assert_eq!(args.tx_to, json.tx.to.as_ref());
        assert_eq!(args.tx_index, json.tx.tx_index.to::<u32>());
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

    #[test]
    #[ignore = "requires testdata/evm-tx-proof.json"]
    fn test_verify_tx() {
        let raw_data = std::fs::read_to_string("testdata/evm-tx-proof.json")
            .expect("Failed to read test data file");
        let json: TestTxData = serde_json::from_str(&raw_data).expect("Failed to parse JSON");

        let args = EVMTxProofArgs::try_from(json.proof).expect("Failed to decode proof");

        // Get the signer address from test data
        let signer_address: [u8; 20] = json
            .signer_address
            .as_ref()
            .try_into()
            .expect("Invalid signer address length");

        // Test the zero-copy derive_tx_hash implementation
        let tx_hash = args.derive_tx_hash();

        // Verify tx_hash is computed correctly by checking it's not all zeros
        assert_ne!(tx_hash, [0u8; 32], "Derived tx hash should not be zero");

        println!("Derived tx hash: {:?}", tx_hash);
        println!("State root: {}", args.state_root);

        // This signer chain ID must be the same as the chainID in ProverV2 contract (901)
        let signer_chain_id = 901u64;

        args.verify_tx(signer_chain_id, &signer_address)
            .expect("Failed to verify tx proof");

        println!("Signature verification passed!");
    }
}
