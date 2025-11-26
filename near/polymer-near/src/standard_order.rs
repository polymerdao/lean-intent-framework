//! OIF StandardOrder and MandateOutput types with Borsh-based hashing
//!
//! This module provides Rust implementations of the Open Intents Framework (OIF)
//! order types. Order identifiers are computed using Borsh serialization + keccak256
//! for simplicity and determinism.

use alloy::primitives::keccak256;
use near_sdk::borsh::{self, BorshDeserialize, BorshSerialize};
use near_sdk::serde::{Deserialize, Serialize};
use near_sdk::NearSchema;

/// MandateOutput represents a single output requirement in an order.
/// Maps to Solidity's MandateOutput struct from MandateOutputType.sol
#[derive(
    BorshDeserialize, BorshSerialize, Serialize, Deserialize, NearSchema, Clone, Default, Debug,
)]
#[borsh(crate = "near_sdk::borsh")]
#[serde(crate = "near_sdk::serde")]
pub struct MandateOutput {
    /// Oracle implementation responsible for collecting proof from settler on output chain
    /// bytes32 in Solidity
    pub oracle: [u8; 32],
    /// Output Settler on the output chain responsible for settling the output payment
    /// bytes32 in Solidity
    pub settler: [u8; 32],
    /// Chain ID of the output chain
    /// uint256 in Solidity (stored as u64 for convenience, encoded as 32 bytes)
    pub chain_id: u64,
    /// Token address (bytes32 for cross-chain compatibility)
    pub token: [u8; 32],
    /// Amount to transfer (uint256, stored as 32-byte big-endian)
    pub amount: [u8; 32],
    /// Recipient address (bytes32 for cross-chain compatibility)
    pub recipient: [u8; 32],
    /// Callback data for recipient settlement callback (variable-length bytes)
    pub callback_data: Vec<u8>,
    /// Additional output context (variable-length bytes)
    pub context: Vec<u8>,
}

/// StandardOrder represents a complete OIF order.
/// Maps to Solidity's StandardOrder struct from StandardOrderType.sol
#[derive(
    BorshDeserialize, BorshSerialize, Serialize, Deserialize, NearSchema, Clone, Default, Debug,
)]
#[borsh(crate = "near_sdk::borsh")]
#[serde(crate = "near_sdk::serde")]
pub struct StandardOrder {
    /// User address who created the order (20 bytes)
    pub user: [u8; 20],
    /// Unique nonce for the order (uint256, stored as 32-byte big-endian)
    pub nonce: [u8; 32],
    /// Chain ID where the order originated (uint256, stored as u64)
    pub origin_chain_id: u64,
    /// Expiry timestamp - when refunds become available (uint32)
    pub expires: u32,
    /// Fill deadline - outputs must be filled before this (uint32)
    pub fill_deadline: u32,
    /// Oracle contract for validating input proofs (20 bytes)
    pub input_oracle: [u8; 20],
    /// Input tokens and amounts: [[token, amount], ...]
    /// uint256[2][] in Solidity - each element is [token_address, amount]
    pub inputs: Vec<InputPair>,
    /// Output specifications
    pub outputs: Vec<MandateOutput>,
}

/// Input pair representing [token, amount] for an order input
#[derive(
    BorshDeserialize, BorshSerialize, Serialize, Deserialize, NearSchema, Clone, Default, Debug,
)]
#[borsh(crate = "near_sdk::borsh")]
#[serde(crate = "near_sdk::serde")]
pub struct InputPair {
    /// Token address as uint256 (32 bytes, address in lower 20 bytes)
    pub token: [u8; 32],
    /// Amount as uint256 (32 bytes)
    pub amount: [u8; 32],
}

impl StandardOrder {
    /// Compute the order identifier using Borsh serialization + keccak256
    ///
    /// This creates a deterministic hash by:
    /// 1. Borsh-serializing the order struct (includes all fields)
    /// 2. Appending chain_id and escrow_address for uniqueness
    /// 3. Hashing with keccak256
    ///
    /// Off-chain code must use the same Borsh schema to compute matching order_id.
    pub fn order_identifier(&self, chain_id: u64, escrow_address: &[u8; 20]) -> [u8; 32] {
        // Borsh serialize the order
        let order_bytes = borsh::to_vec(self).expect("Failed to serialize order");

        // Append chain_id and escrow_address for uniqueness across chains/escrows
        let mut packed = Vec::with_capacity(order_bytes.len() + 8 + 20);
        packed.extend_from_slice(&order_bytes);
        packed.extend_from_slice(&chain_id.to_le_bytes()); // Borsh uses little-endian
        packed.extend_from_slice(escrow_address);

        keccak256(&packed).into()
    }

    /// Validate that the order hasn't expired
    pub fn is_expired(&self, current_timestamp: u64) -> bool {
        current_timestamp > self.expires as u64
    }

    /// Validate that the fill deadline hasn't passed
    pub fn is_fill_deadline_passed(&self, current_timestamp: u64) -> bool {
        current_timestamp > self.fill_deadline as u64
    }
}

// ============================================================================
// Helper Utilities
// ============================================================================

/// Convert a u64 to a 32-byte big-endian array (uint256)
/// Useful for constructing amount/token fields from u64 values
pub fn u64_to_u256_bytes(val: u64) -> [u8; 32] {
    let mut bytes = [0u8; 32];
    bytes[24..32].copy_from_slice(&val.to_be_bytes());
    bytes
}

/// Extract order_id from transaction calldata
/// Assumes order_id is at bytes [4..36] (after 4-byte function selector)
pub fn extract_order_id_from_calldata(calldata: &[u8]) -> Option<[u8; 32]> {
    if calldata.len() < 36 {
        return None;
    }
    // Skip 4-byte function selector, read next 32 bytes
    let mut order_id = [0u8; 32];
    order_id.copy_from_slice(&calldata[4..36]);
    Some(order_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_u64_to_u256_bytes() {
        let result = u64_to_u256_bytes(1);
        assert_eq!(result[31], 1);
        assert_eq!(result[0..31], [0u8; 31]);

        let result = u64_to_u256_bytes(256);
        assert_eq!(result[30], 1);
        assert_eq!(result[31], 0);
    }

    #[test]
    fn test_order_borsh_serialization() {
        let order = StandardOrder {
            user: [0x11u8; 20],
            nonce: u64_to_u256_bytes(1),
            origin_chain_id: 11155111,
            expires: 1700000000,
            fill_deadline: 1699999000,
            input_oracle: [0x22u8; 20],
            inputs: vec![InputPair {
                token: u64_to_u256_bytes(0x1234),
                amount: u64_to_u256_bytes(1000),
            }],
            outputs: vec![MandateOutput::default()],
        };

        // Test that Borsh serialization works
        let bytes = borsh::to_vec(&order).expect("Should serialize");
        assert!(!bytes.is_empty());

        // Test roundtrip
        let decoded: StandardOrder = borsh::from_slice(&bytes).expect("Should deserialize");
        assert_eq!(decoded.user, order.user);
        assert_eq!(decoded.nonce, order.nonce);
        assert_eq!(decoded.origin_chain_id, order.origin_chain_id);
    }

    #[test]
    fn test_order_identifier_deterministic() {
        let order = StandardOrder {
            user: [0x11u8; 20],
            nonce: u64_to_u256_bytes(1),
            origin_chain_id: 11155111,
            expires: 1700000000,
            fill_deadline: 1699999000,
            input_oracle: [0x22u8; 20],
            inputs: vec![InputPair {
                token: u64_to_u256_bytes(0x1234),
                amount: u64_to_u256_bytes(1000),
            }],
            outputs: vec![MandateOutput::default()],
        };

        let escrow = [0x33u8; 20];
        let chain_id = 11155111u64;

        let id1 = order.order_identifier(chain_id, &escrow);
        let id2 = order.order_identifier(chain_id, &escrow);

        assert_eq!(id1, id2, "Order identifier should be deterministic");
    }

    #[test]
    fn test_order_identifier_differs_by_chain() {
        let order = StandardOrder {
            user: [0x11u8; 20],
            nonce: u64_to_u256_bytes(1),
            origin_chain_id: 11155111,
            expires: 1700000000,
            fill_deadline: 1699999000,
            input_oracle: [0x22u8; 20],
            inputs: vec![],
            outputs: vec![],
        };

        let escrow = [0x33u8; 20];

        let id1 = order.order_identifier(1, &escrow);
        let id2 = order.order_identifier(2, &escrow);

        assert_ne!(id1, id2, "Different chain_id should produce different order_id");
    }

    #[test]
    fn test_order_identifier_differs_by_escrow() {
        let order = StandardOrder {
            user: [0x11u8; 20],
            nonce: u64_to_u256_bytes(1),
            origin_chain_id: 11155111,
            expires: 1700000000,
            fill_deadline: 1699999000,
            input_oracle: [0x22u8; 20],
            inputs: vec![],
            outputs: vec![],
        };

        let chain_id = 1u64;

        let id1 = order.order_identifier(chain_id, &[0x33u8; 20]);
        let id2 = order.order_identifier(chain_id, &[0x44u8; 20]);

        assert_ne!(id1, id2, "Different escrow_address should produce different order_id");
    }

    #[test]
    fn test_extract_order_id_from_calldata() {
        // Simulate calldata: 4-byte selector + 32-byte order_id
        let mut calldata = vec![0x12, 0x34, 0x56, 0x78]; // selector
        let expected_order_id = [0xABu8; 32];
        calldata.extend_from_slice(&expected_order_id);

        let extracted = extract_order_id_from_calldata(&calldata);
        assert_eq!(extracted, Some(expected_order_id));
    }

    #[test]
    fn test_extract_order_id_too_short() {
        let calldata = vec![0x12, 0x34, 0x56, 0x78]; // only selector, no order_id
        let extracted = extract_order_id_from_calldata(&calldata);
        assert_eq!(extracted, None);
    }
}
