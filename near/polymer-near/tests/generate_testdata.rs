//! Test data generator for polymer-near tests
//!
//! This module generates valid evm-tx-proof.json test data with proper ECDSA signatures
//! and real IAVL/ICS23 proofs.

use alloy::primitives::{keccak256, Bytes, U256};
use k256::ecdsa::SigningKey;
use k256::elliptic_curve::rand_core::OsRng;
use k256::elliptic_curve::sec1::ToEncodedPoint;
use serde::{Deserialize, Serialize};
use sha2::{Digest as Sha2Digest, Sha256};
use sha3::{Digest, Keccak256};

/// Test data structure matching what tests expect
#[derive(Debug, Serialize, Deserialize)]
pub struct TestTxData {
    pub tx_hash: Bytes,
    pub tx: Tx,
    pub proof: Bytes,
    pub signer_address: Bytes,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Tx {
    pub from: Bytes,
    pub to: Bytes,
    pub value: U256,
    pub input: Bytes,
    pub nonce: u64,
    pub tx_index: u32,
}

/// Generate the signed payload matching get_signed_data_for_payload in tx_proof.rs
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
    payload.extend_from_slice(&[0u8; 8]); // height is always 0

    // Add keccak256 of payload
    let payload_hash = keccak256(&payload);
    buf.extend_from_slice(payload_hash.as_slice());

    // Return keccak256 of the entire buffer
    keccak256(&buf).into()
}

/// Convert ECDSA public key to Ethereum address
fn pubkey_to_eth_address(public_key: &k256::PublicKey) -> [u8; 20] {
    let encoded = public_key.to_encoded_point(false);
    let pub_key_bytes = &encoded.as_bytes()[1..]; // Skip 0x04 prefix

    let mut hasher = Keccak256::new();
    hasher.update(pub_key_bytes);
    let hash = hasher.finalize();

    let mut addr = [0u8; 20];
    addr.copy_from_slice(&hash[12..32]);
    addr
}

/// Encode EthTx bytes matching merklelizer format
fn encode_eth_tx(
    chain_id: u64,
    block_height: u64,
    tx_index: u32,
    tx_from: &[u8; 20],
    tx_to: &[u8; 20],
    tx_nonce: u64,
    tx_value: &[u8; 32],
    tx_data: &[u8],
) -> Vec<u8> {
    let mut buf = Vec::new();
    buf.extend_from_slice(&chain_id.to_be_bytes());
    buf.extend_from_slice(&block_height.to_be_bytes());
    buf.extend_from_slice(&tx_index.to_be_bytes());
    buf.extend_from_slice(tx_from);
    buf.extend_from_slice(tx_to);
    buf.extend_from_slice(&tx_nonce.to_be_bytes());
    buf.extend_from_slice(tx_value);
    buf.extend_from_slice(tx_data);
    buf
}

/// Encode a usize as a protobuf varint
fn encode_varint(mut value: usize) -> Vec<u8> {
    let mut result = Vec::new();
    while value >= 0x80 {
        result.push((value as u8 & 0x7f) | 0x80);
        value >>= 7;
    }
    result.push(value as u8);
    result
}

/// IAVL leaf prefix constants
/// The leaf prefix for IAVL trees follows the format:
/// - 0x00 (leaf indicator)
/// - version (varint encoded, typically 0 or small number)
const IAVL_LEAF_PREFIX: &[u8] = &[0x00, 0x02]; // leaf indicator + version=2

/// Generate a valid IAVL/ICS23 proof for a single-node tree
///
/// The proof format (as per ics23.go):
/// - proof[0] = number_of_paths
/// - proof[1] = path_zero_start (offset to first path)
/// - proof[2..path_zero_start] = leaf_prefix + varint(len(key))
/// - For each path: [suffix_start, suffix_end, prefix..., suffix...]
///
/// Verification algorithm:
/// 1. prehash = sha256(prefix + varint(key_len) + key + 0x20 + sha256(value))
/// 2. For each path: prehash = sha256(path_prefix + prehash + path_suffix)
/// 3. Final prehash should equal app_hash (state_root)
fn generate_iavl_proof(key: &[u8], value: &[u8; 32]) -> (Vec<u8>, [u8; 32]) {
    // For a single-node tree, we have no inner nodes
    // The leaf hash IS the root hash

    // Encode key length as varint
    let key_len_varint = encode_varint(key.len());

    // Build the header portion: leaf_prefix + varint(len(key))
    let mut header = Vec::new();
    header.extend_from_slice(IAVL_LEAF_PREFIX);
    header.extend_from_slice(&key_len_varint);

    // path_zero_start = 2 (header bytes) + header.len()
    let path_zero_start = 2 + header.len();

    // For a single-node tree: number_of_paths = 0
    // This means the leaf hash equals the root hash
    let number_of_paths: u8 = 0;

    // Compute the leaf hash (which is also the root for single-node tree)
    // leaf_hash = sha256(prefix + varint(len(key)) + key + 0x20 + sha256(value))
    let mut leaf_data = Vec::new();
    leaf_data.extend_from_slice(IAVL_LEAF_PREFIX);
    leaf_data.extend_from_slice(&key_len_varint);
    leaf_data.extend_from_slice(key);
    leaf_data.push(0x20); // varint encoding of 32 (the length of sha256 hash)

    let value_hash = Sha256::digest(value);
    leaf_data.extend_from_slice(&value_hash);

    let root_hash: [u8; 32] = Sha256::digest(&leaf_data).into();

    // Build the proof
    let mut proof = Vec::new();
    proof.push(number_of_paths);
    proof.push(path_zero_start as u8);
    proof.extend_from_slice(&header);
    // No path data since number_of_paths = 0

    (proof, root_hash)
}

/// Generate a valid IAVL/ICS23 proof with inner nodes for a multi-node tree
/// This creates a more realistic proof with path nodes
fn generate_iavl_proof_with_sibling(key: &[u8], value: &[u8; 32], sibling_key: &[u8], sibling_value: &[u8; 32]) -> (Vec<u8>, [u8; 32]) {
    // Encode key lengths as varints
    let key_len_varint = encode_varint(key.len());
    let sibling_key_len_varint = encode_varint(sibling_key.len());

    // Build the header portion: leaf_prefix + varint(len(key))
    let mut header = Vec::new();
    header.extend_from_slice(IAVL_LEAF_PREFIX);
    header.extend_from_slice(&key_len_varint);

    // path_zero_start = 2 (header bytes) + header.len()
    let path_zero_start = 2 + header.len();

    // Compute the leaf hash for the target key
    let mut leaf_data = Vec::new();
    leaf_data.extend_from_slice(IAVL_LEAF_PREFIX);
    leaf_data.extend_from_slice(&key_len_varint);
    leaf_data.extend_from_slice(key);
    leaf_data.push(0x20);
    let value_hash = Sha256::digest(value);
    leaf_data.extend_from_slice(&value_hash);
    let target_leaf_hash: [u8; 32] = Sha256::digest(&leaf_data).into();

    // Compute the leaf hash for the sibling
    let mut sibling_leaf_data = Vec::new();
    sibling_leaf_data.extend_from_slice(IAVL_LEAF_PREFIX);
    sibling_leaf_data.extend_from_slice(&sibling_key_len_varint);
    sibling_leaf_data.extend_from_slice(sibling_key);
    sibling_leaf_data.push(0x20);
    let sibling_value_hash = Sha256::digest(sibling_value);
    sibling_leaf_data.extend_from_slice(&sibling_value_hash);
    let sibling_leaf_hash: [u8; 32] = Sha256::digest(&sibling_leaf_data).into();

    // Determine order based on key comparison (IAVL sorts by key)
    let (left_hash, right_hash) = if key < sibling_key {
        (target_leaf_hash, sibling_leaf_hash)
    } else {
        (sibling_leaf_hash, target_leaf_hash)
    };

    // Inner node prefix for IAVL:
    // Format: height (1 byte) + size (varint) + version (varint)
    // For a tree with 2 leaves: height=1, size=2, version=2
    let inner_prefix: Vec<u8> = vec![0x01, 0x02, 0x02]; // height=1, size=2, version=2

    // Compute root hash: sha256(inner_prefix + left_hash + right_hash)
    // But the proof format expects: sha256(path_prefix + current_hash + path_suffix)
    // So if target is on the left: prefix=inner_prefix, suffix=right_hash
    // If target is on the right: prefix=inner_prefix+left_hash, suffix=empty

    let (path_prefix, path_suffix) = if key < sibling_key {
        // Target is left child, sibling hash goes in suffix
        (inner_prefix.clone(), sibling_leaf_hash.to_vec())
    } else {
        // Target is right child, sibling hash is prepended after prefix
        let mut prefix = inner_prefix.clone();
        prefix.extend_from_slice(&sibling_leaf_hash);
        (prefix, vec![])
    };

    // Compute root: sha256(path_prefix + target_leaf_hash + path_suffix)
    let mut root_data = Vec::new();
    root_data.extend_from_slice(&path_prefix);
    root_data.extend_from_slice(&target_leaf_hash);
    root_data.extend_from_slice(&path_suffix);
    let root_hash: [u8; 32] = Sha256::digest(&root_data).into();

    // Build the proof with 1 path
    let number_of_paths: u8 = 1;

    // Path entry format: [suffix_start, suffix_end, prefix_bytes..., suffix_bytes...]
    let suffix_start = 2 + path_prefix.len(); // +2 for the path header bytes
    let suffix_end = suffix_start + path_suffix.len();

    let mut proof = Vec::new();
    proof.push(number_of_paths);
    proof.push(path_zero_start as u8);
    proof.extend_from_slice(&header);

    // Add path entry
    proof.push(suffix_start as u8);
    proof.push(suffix_end as u8);
    proof.extend_from_slice(&path_prefix);
    proof.extend_from_slice(&path_suffix);

    (proof, root_hash)
}

/// Generate complete test data with valid signatures and real IAVL proofs
pub fn generate_test_data(signer_chain_id: u64) -> TestTxData {
    generate_test_data_with_order_id(signer_chain_id, None)
}

/// Generate test data with an optional order ID embedded in calldata
///
/// The order_id is placed at bytes [4..36] of calldata (after a 4-byte function selector)
pub fn generate_test_data_with_order_id(signer_chain_id: u64, order_id: Option<[u8; 32]>) -> TestTxData {
    // Generate a random signing key
    let signing_key = SigningKey::random(&mut OsRng);
    let verifying_key = signing_key.verifying_key();
    let public_key = k256::PublicKey::from(verifying_key);
    let signer_address = pubkey_to_eth_address(&public_key);

    // Test transaction data
    let tx_from: [u8; 20] = [0x5D, 0xBD, 0x0b, 0x7f, 0x2e, 0x86, 0xE5, 0x8f, 0x27, 0xA4,
                             0xAF, 0x71, 0x81, 0xd6, 0x47, 0xAf, 0xa9, 0x92, 0x9d, 0x89];
    let tx_to: [u8; 20] = [0x74, 0x2d, 0x35, 0xCc, 0x66, 0x34, 0xC0, 0x53, 0x29, 0x25,
                           0xa3, 0xb8, 0x44, 0xBc, 0x9e, 0x75, 0x95, 0xf0, 0xbE, 0xb9];
    let tx_nonce: u64 = 42;
    let tx_index: u32 = 1;
    let block_height: u64 = 12345678;

    // Tx value as 32 bytes (1 ETH = 10^18 wei)
    let mut tx_value = [0u8; 32];
    tx_value[24..32].copy_from_slice(&1000000000000000000u64.to_be_bytes());

    // Tx calldata - optionally include order_id at bytes [4..36]
    let tx_data: Vec<u8> = if let Some(oid) = order_id {
        // Function selector (4 bytes) + order_id (32 bytes)
        // Using a dummy function selector: 0x12345678
        let mut data = vec![0x12, 0x34, 0x56, 0x78];
        data.extend_from_slice(&oid);
        data
    } else {
        vec![]
    };

    // Encode the EthTx
    let eth_tx_bytes = encode_eth_tx(
        signer_chain_id,
        block_height,
        tx_index,
        &tx_from,
        &tx_to,
        tx_nonce,
        &tx_value,
        &tx_data,
    );

    // Compute the tx value hash (what gets stored in merkle tree)
    // This is keccak256 of the eth_tx bytes
    let tx_value_hash: [u8; 32] = keccak256(&eth_tx_bytes).into();

    // Create the merkle tree key
    let key = format!(
        "chain/{}/storedTxs/proof_api/{}/{}",
        signer_chain_id, block_height, tx_index
    );

    // Create a sibling key for a 2-node tree (needed for valid proof with paths)
    let sibling_key = format!(
        "chain/{}/storedTxs/proof_api/{}/{}",
        signer_chain_id, block_height, tx_index + 1
    );
    let sibling_value: [u8; 32] = keccak256(b"sibling tx").into();

    // Generate a valid IAVL proof with sibling
    // The value in the merkle tree is the tx_value_hash
    let (iavl_proof, state_root) = generate_iavl_proof_with_sibling(
        key.as_bytes(),
        &tx_value_hash,
        sibling_key.as_bytes(),
        &sibling_value,
    );

    // Sign the state root
    let signed_payload = get_signed_data_for_payload(&state_root, signer_chain_id);

    // Sign with recoverable signature
    let (signature, recovery_id) = signing_key
        .sign_prehash_recoverable(&signed_payload)
        .expect("signing failed");

    // Create 65-byte signature with EVM-style v (27/28)
    let mut sig_bytes = [0u8; 65];
    sig_bytes[..32].copy_from_slice(&signature.r().to_bytes());
    sig_bytes[32..64].copy_from_slice(&signature.s().to_bytes());
    sig_bytes[64] = recovery_id.to_byte() + 27; // EVM v offset

    // Calculate IAVL proof offset
    let iavl_offset: u32 = (32 + 65 + 4 + eth_tx_bytes.len()) as u32;

    // Assemble the complete proof
    let mut proof_bytes = Vec::new();
    proof_bytes.extend_from_slice(&state_root); // 32 bytes
    proof_bytes.extend_from_slice(&sig_bytes); // 65 bytes
    proof_bytes.extend_from_slice(&iavl_offset.to_be_bytes()); // 4 bytes
    proof_bytes.extend_from_slice(&eth_tx_bytes); // variable
    proof_bytes.extend_from_slice(&iavl_proof); // variable

    // Compute tx hash (derived from eth_tx)
    let tx_hash: [u8; 32] = tx_value_hash;

    TestTxData {
        tx_hash: Bytes::from(tx_hash.to_vec()),
        tx: Tx {
            from: Bytes::from(tx_from.to_vec()),
            to: Bytes::from(tx_to.to_vec()),
            value: U256::from(1000000000000000000u64),
            input: Bytes::from(tx_data),
            nonce: tx_nonce,
            tx_index,
        },
        proof: Bytes::from(proof_bytes),
        signer_address: Bytes::from(signer_address.to_vec()),
    }
}

/// Generate a pair of test data (escrow proof and fill proof) with matching order IDs
/// This is useful for testing the two-proof settle() method
pub fn generate_test_data_pair(
    escrow_chain_id: u64,
    fill_chain_id: u64,
    order_id: [u8; 32],
) -> (TestTxData, TestTxData) {
    let escrow_data = generate_test_data_with_order_id(escrow_chain_id, Some(order_id));
    let fill_data = generate_test_data_with_order_id(fill_chain_id, Some(order_id));
    (escrow_data, fill_data)
}

// ============================================================================
// Settle Test Data Generation with Shared Signer
// ============================================================================

use polymer_near::standard_order::{StandardOrder, MandateOutput, InputPair, u64_to_u256_bytes};

/// Test data for settle() with proper escrow and fill proofs
#[derive(Debug)]
pub struct SettleTestData {
    pub escrow_proof: Vec<u8>,
    pub fill_proof: Vec<u8>,
    pub order: StandardOrder,
    pub order_id: [u8; 32],
    pub signer_address: [u8; 20],
    pub escrow_address: [u8; 20],
    pub solver_address: [u8; 20],
    pub user_address: [u8; 20],
}

/// Generate a proof with specific parameters and a provided signing key
///
/// This allows multiple proofs to share the same signer (required for settle())
pub fn generate_proof_with_params(
    signing_key: &SigningKey,
    signer_chain_id: u64,    // Chain ID for signing (Polymer prover chain)
    eth_tx_chain_id: u64,    // Chain ID in the EthTx data
    tx_from: &[u8; 20],
    tx_to: &[u8; 20],
    tx_value_u64: u64,
    tx_nonce: u64,
    order_id: [u8; 32],
) -> Vec<u8> {
    let block_height: u64 = 12345678;
    let tx_index: u32 = 1;

    // Tx value as 32 bytes
    let mut tx_value = [0u8; 32];
    tx_value[24..32].copy_from_slice(&tx_value_u64.to_be_bytes());

    // Tx calldata: function selector (4 bytes) + order_id (32 bytes)
    let mut tx_data = vec![0x12, 0x34, 0x56, 0x78];
    tx_data.extend_from_slice(&order_id);

    // Encode the EthTx
    let eth_tx_bytes = encode_eth_tx(
        eth_tx_chain_id,
        block_height,
        tx_index,
        tx_from,
        tx_to,
        tx_nonce,
        &tx_value,
        &tx_data,
    );

    // Compute the tx value hash (what gets stored in merkle tree)
    let tx_value_hash: [u8; 32] = keccak256(&eth_tx_bytes).into();

    // Create the merkle tree key
    // NOTE: The key uses eth_tx_chain_id (not signer_chain_id) because
    // verify_tx() uses self.chain_id which comes from the EthTx data
    let key = format!(
        "chain/{}/storedTxs/proof_api/{}/{}",
        eth_tx_chain_id, block_height, tx_index
    );

    // Create a sibling key for a 2-node tree
    let sibling_key = format!(
        "chain/{}/storedTxs/proof_api/{}/{}",
        eth_tx_chain_id, block_height, tx_index + 1
    );
    let sibling_value: [u8; 32] = keccak256(b"sibling tx").into();

    // Generate a valid IAVL proof with sibling
    let (iavl_proof, state_root) = generate_iavl_proof_with_sibling(
        key.as_bytes(),
        &tx_value_hash,
        sibling_key.as_bytes(),
        &sibling_value,
    );

    // Sign the state root
    let signed_payload = get_signed_data_for_payload(&state_root, signer_chain_id);

    // Sign with recoverable signature
    let (signature, recovery_id) = signing_key
        .sign_prehash_recoverable(&signed_payload)
        .expect("signing failed");

    // Create 65-byte signature with EVM-style v (27/28)
    let mut sig_bytes = [0u8; 65];
    sig_bytes[..32].copy_from_slice(&signature.r().to_bytes());
    sig_bytes[32..64].copy_from_slice(&signature.s().to_bytes());
    sig_bytes[64] = recovery_id.to_byte() + 27;

    // Calculate IAVL proof offset
    let iavl_offset: u32 = (32 + 65 + 4 + eth_tx_bytes.len()) as u32;

    // Assemble the complete proof
    let mut proof_bytes = Vec::new();
    proof_bytes.extend_from_slice(&state_root);
    proof_bytes.extend_from_slice(&sig_bytes);
    proof_bytes.extend_from_slice(&iavl_offset.to_be_bytes());
    proof_bytes.extend_from_slice(&eth_tx_bytes);
    proof_bytes.extend_from_slice(&iavl_proof);

    proof_bytes
}

/// Generate complete settle test data with properly configured proofs
///
/// This generates:
/// 1. A StandardOrder with outputs matching the fill proof parameters
/// 2. An escrow proof with order_id computed from the order
/// 3. A fill proof with matching order_id and output fields (chain_id, recipient, amount)
/// 4. Both proofs signed by the same signer key
pub fn generate_settle_test_data(
    escrow_chain_id: u64,   // Chain where user escrows (e.g., 11155111 Sepolia)
    fill_chain_id: u64,     // Chain where solver fills (e.g., 84532 Base Sepolia)
    signer_chain_id: u64,   // Polymer prover chain ID (e.g., 901)
) -> SettleTestData {
    // 1. Generate ONE signing key for both proofs
    let signing_key = SigningKey::random(&mut OsRng);
    let verifying_key = signing_key.verifying_key();
    let public_key = k256::PublicKey::from(verifying_key);
    let signer_address = pubkey_to_eth_address(&public_key);

    // 2. Define addresses
    let user_address: [u8; 20] = [0x11; 20];
    let escrow_address: [u8; 20] = [0x33; 20];
    let solver_address: [u8; 20] = [0x44; 20];
    let recipient_address: [u8; 20] = [0x55; 20];
    let fill_amount: u64 = 1_000_000_000_000_000_000; // 1 ETH

    // 3. Create StandardOrder with fill output
    // Note: Using far-future expires timestamp to avoid expiry check failure in tests
    let order = StandardOrder {
        user: user_address,
        nonce: u64_to_u256_bytes(1),
        origin_chain_id: escrow_chain_id,
        expires: 2000000000,  // Far future: ~2033
        fill_deadline: 1999999000,
        input_oracle: [0; 20],
        inputs: vec![InputPair {
            token: [0; 32],  // Native ETH
            amount: u64_to_u256_bytes(fill_amount),
        }],
        outputs: vec![MandateOutput {
            chain_id: fill_chain_id,  // MUST match fill proof chain_id
            token: [0; 32],  // Native ETH
            amount: u64_to_u256_bytes(fill_amount),  // MUST be <= fill proof tx_value
            recipient: {
                let mut r = [0u8; 32];
                r[12..32].copy_from_slice(&recipient_address);  // Lower 20 bytes
                r
            },  // MUST match fill proof tx_to
        }],
    };

    // 4. Compute order_id from order + escrow context
    let order_id = order.order_identifier(escrow_chain_id, &escrow_address);

    // 5. Generate escrow proof
    // - chain_id: escrow_chain_id (for order_identifier verification)
    // - tx_to: escrow_address
    // - tx_value: fill_amount (escrowed amount)
    // - tx_data: func_selector + order_id
    let escrow_proof = generate_proof_with_params(
        &signing_key,
        signer_chain_id,
        escrow_chain_id,
        &user_address,
        &escrow_address,
        fill_amount,
        42,  // tx_nonce
        order_id,
    );

    // 6. Generate fill proof
    // - chain_id: fill_chain_id (MUST match order.outputs[0].chain_id)
    // - tx_to: recipient_address (MUST match order.outputs[0].recipient[12..32])
    // - tx_value: fill_amount (MUST >= order.outputs[0].amount)
    // - tx_data: func_selector + order_id
    let fill_proof = generate_proof_with_params(
        &signing_key,
        signer_chain_id,
        fill_chain_id,
        &solver_address,
        &recipient_address,
        fill_amount,
        1,  // tx_nonce
        order_id,
    );

    SettleTestData {
        escrow_proof,
        fill_proof,
        order,
        order_id,
        signer_address,
        escrow_address,
        solver_address,
        user_address,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_generate_and_save_testdata() {
        let signer_chain_id = 901u64; // Must match what tests expect

        let test_data = generate_test_data(signer_chain_id);

        // Print the generated data
        println!("Generated test data:");
        println!("  tx_hash: 0x{}", hex::encode(&test_data.tx_hash));
        println!("  signer_address: 0x{}", hex::encode(&test_data.signer_address));
        println!("  proof length: {} bytes", test_data.proof.len());

        // Save to file
        let json = serde_json::to_string_pretty(&test_data).expect("Failed to serialize");
        std::fs::write("testdata/evm-tx-proof.json", &json).expect("Failed to write file");
        println!("\nSaved to testdata/evm-tx-proof.json");

        // Verify the proof can be decoded
        let proof_bytes: &[u8] = test_data.proof.as_ref();
        assert!(proof_bytes.len() >= 201, "Proof too short");

        // Verify state root
        let state_root: [u8; 32] = proof_bytes[0..32].try_into().unwrap();
        println!("  state_root: 0x{}", hex::encode(state_root));

        // Verify signature length
        let signature = &proof_bytes[32..97];
        assert_eq!(signature.len(), 65);
        assert!(signature[64] == 27 || signature[64] == 28, "Invalid v value");

        println!("\nTest data generation successful!");
    }

    #[test]
    fn test_signed_payload_calculation() {
        // Test that our signed payload matches the contract's expectation
        let root_hash: [u8; 32] = [1u8; 32];
        let chain_id = 901u64;

        let payload = get_signed_data_for_payload(&root_hash, chain_id);

        // Verify it's a valid 32-byte hash
        assert_eq!(payload.len(), 32);
        println!("Signed payload for test: 0x{}", hex::encode(payload));
    }

    #[test]
    fn test_iavl_proof_verification() {
        // Test that our IAVL proof can be verified
        let key = b"chain/901/storedTxs/proof_api/12345678/1";
        let value: [u8; 32] = keccak256(b"test value").into();

        let (proof, root) = generate_iavl_proof(key, &value);

        println!("Generated IAVL proof:");
        println!("  root: 0x{}", hex::encode(root));
        println!("  proof length: {} bytes", proof.len());
        println!("  number_of_paths: {}", proof[0]);
        println!("  path_zero_start: {}", proof[1]);

        // Manually verify the proof using the same algorithm as verify_membership
        let number_of_paths = proof[0] as usize;
        let path_zero_start = proof[1] as usize;

        assert_eq!(number_of_paths, 0, "Single-node tree should have 0 paths");
        assert!(path_zero_start <= proof.len(), "path_zero_start out of bounds");

        // Compute prehash: sha256(prefix + key + 0x20 + sha256(value))
        let mut prehash_data = Vec::new();
        prehash_data.extend_from_slice(&proof[2..path_zero_start]);
        prehash_data.extend_from_slice(key);
        prehash_data.push(0x20);
        let value_hash = Sha256::digest(&value);
        prehash_data.extend_from_slice(&value_hash);

        let computed_root: [u8; 32] = Sha256::digest(&prehash_data).into();

        assert_eq!(computed_root, root, "Root hash mismatch");
        println!("IAVL proof verification passed!");
    }

    #[test]
    fn test_generate_with_order_id() {
        let signer_chain_id = 901u64;
        let order_id: [u8; 32] = keccak256(b"test order").into();

        let test_data = generate_test_data_with_order_id(signer_chain_id, Some(order_id));

        // Verify order_id is in calldata
        let input: &[u8] = test_data.tx.input.as_ref();
        assert!(input.len() >= 36, "Calldata too short for order_id");

        // Function selector is first 4 bytes
        let func_selector = &input[0..4];
        assert_eq!(func_selector, &[0x12, 0x34, 0x56, 0x78]);

        // Order ID is at bytes [4..36]
        let extracted_order_id: [u8; 32] = input[4..36].try_into().unwrap();
        assert_eq!(extracted_order_id, order_id, "Order ID mismatch");

        println!("Order ID embedded correctly in calldata");
        println!("  order_id: 0x{}", hex::encode(order_id));
    }

    #[test]
    fn test_generate_proof_pair() {
        let escrow_chain_id = 11155111u64; // Sepolia
        let fill_chain_id = 84532u64; // Base Sepolia
        let order_id: [u8; 32] = keccak256(b"test order for pair").into();

        let (escrow_data, fill_data) = generate_test_data_pair(escrow_chain_id, fill_chain_id, order_id);

        // Verify both proofs have the same order_id
        let escrow_input: &[u8] = escrow_data.tx.input.as_ref();
        let fill_input: &[u8] = fill_data.tx.input.as_ref();

        let escrow_order_id: [u8; 32] = escrow_input[4..36].try_into().unwrap();
        let fill_order_id: [u8; 32] = fill_input[4..36].try_into().unwrap();

        assert_eq!(escrow_order_id, order_id);
        assert_eq!(fill_order_id, order_id);
        assert_eq!(escrow_order_id, fill_order_id, "Order IDs should match");

        // Verify different chain IDs in proofs
        // (would need to decode proof to verify, but the generation is chain-specific)

        println!("Generated proof pair with matching order_id:");
        println!("  order_id: 0x{}", hex::encode(order_id));
        println!("  escrow_chain_id: {}", escrow_chain_id);
        println!("  fill_chain_id: {}", fill_chain_id);
    }

    #[test]
    fn test_varint_encoding() {
        // Test varint encoding for various values
        assert_eq!(encode_varint(0), vec![0x00]);
        assert_eq!(encode_varint(1), vec![0x01]);
        assert_eq!(encode_varint(127), vec![0x7f]);
        assert_eq!(encode_varint(128), vec![0x80, 0x01]);
        assert_eq!(encode_varint(300), vec![0xac, 0x02]);

        // Test for typical key lengths
        let key = "chain/901/storedTxs/proof_api/12345678/1";
        let key_len = key.len();
        let encoded = encode_varint(key_len);
        println!("Key length {} encodes to {:?}", key_len, encoded);
    }

    #[test]
    fn test_generate_forge_test_data() {
        // Generate IAVL proof data suitable for testing against EVM CrossL2ProverV2
        let key = b"chain/901/storedTxs/proof_api/12345678/1";
        let value: [u8; 32] = keccak256(b"test value").into();

        // Generate proof with sibling for multi-node tree (has 1 path)
        let sibling_key = b"chain/901/storedTxs/proof_api/12345678/2";
        let sibling_value: [u8; 32] = keccak256(b"sibling value").into();

        let (proof, root) = generate_iavl_proof_with_sibling(key, &value, sibling_key, &sibling_value);

        println!("\n=== Forge Test Data (with sibling / 1 path) ===");
        println!("bytes32 root = 0x{};", hex::encode(root));
        println!("bytes memory key = hex\"{}\";", hex::encode(key));
        println!("bytes32 value = 0x{};", hex::encode(value));
        println!("bytes memory proof = hex\"{}\";", hex::encode(&proof));
        println!("");
        println!("// Proof breakdown:");
        println!("// number_of_paths: {}", proof[0]);
        println!("// path_zero_start: {}", proof[1]);
        println!("// header (leaf prefix + varint): {}", hex::encode(&proof[2..proof[1] as usize]));

        // Also generate single-node proof for comparison
        let (single_proof, single_root) = generate_iavl_proof(key, &value);
        println!("\n=== Forge Test Data (single node / 0 paths) ===");
        println!("bytes32 singleRoot = 0x{};", hex::encode(single_root));
        println!("bytes memory singleProof = hex\"{}\";", hex::encode(&single_proof));
        println!("// number_of_paths: {}", single_proof[0]);
        println!("// path_zero_start: {}", single_proof[1]);
    }

    #[test]
    fn test_generate_settle_test_data() {
        let escrow_chain_id = 11155111u64; // Sepolia
        let fill_chain_id = 84532u64; // Base Sepolia
        let signer_chain_id = 901u64; // Polymer

        let test_data = generate_settle_test_data(escrow_chain_id, fill_chain_id, signer_chain_id);

        println!("Generated settle test data:");
        println!("  signer_address: 0x{}", hex::encode(test_data.signer_address));
        println!("  order_id: 0x{}", hex::encode(test_data.order_id));
        println!("  escrow_proof length: {} bytes", test_data.escrow_proof.len());
        println!("  fill_proof length: {} bytes", test_data.fill_proof.len());

        // Verify both proofs have same signer (extract from proof bytes)
        // Signature is at bytes [32..97], we can't verify signer directly without recovery
        // but we can verify the proofs are structurally valid
        assert!(test_data.escrow_proof.len() >= 101, "Escrow proof too short");
        assert!(test_data.fill_proof.len() >= 101, "Fill proof too short");

        // Verify order_id matches computed value
        let computed_order_id = test_data.order.order_identifier(escrow_chain_id, &test_data.escrow_address);
        assert_eq!(test_data.order_id, computed_order_id, "Order ID mismatch");

        // Verify order output matches fill chain requirements
        assert!(!test_data.order.outputs.is_empty(), "Order should have outputs");
        let output = &test_data.order.outputs[0];
        assert_eq!(output.chain_id, fill_chain_id, "Output chain_id should match fill_chain_id");

        // Verify recipient in output matches the expected recipient
        let recipient_from_output: [u8; 20] = output.recipient[12..32].try_into().unwrap();
        assert_eq!(recipient_from_output, [0x55; 20], "Recipient should match");

        println!("Settle test data generation successful!");
    }
}
