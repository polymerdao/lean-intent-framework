//! Order Server Library
//!
//! Shared types and functions for the order server.

use alloy::primitives::keccak256;
use borsh::{BorshDeserialize, BorshSerialize};
use serde::{Deserialize, Serialize};

/// MandateOutput represents a single output requirement in an order.
#[derive(BorshDeserialize, BorshSerialize, Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct MandateOutput {
    pub oracle: [u8; 32],
    pub settler: [u8; 32],
    pub chain_id: u64,
    pub token: [u8; 32],
    pub amount: [u8; 32],
    pub recipient: [u8; 32],
    #[serde(default)]
    pub callback_data: Vec<u8>,
    #[serde(default)]
    pub context: Vec<u8>,
}

/// Input pair representing [token, amount] for an order input
#[derive(BorshDeserialize, BorshSerialize, Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct InputPair {
    pub token: [u8; 32],
    pub amount: [u8; 32],
}

/// StandardOrder represents a complete OIF order.
#[derive(BorshDeserialize, BorshSerialize, Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct StandardOrder {
    pub user: [u8; 20],
    pub nonce: [u8; 32],
    pub origin_chain_id: u64,
    pub expires: u32,
    pub fill_deadline: u32,
    pub input_oracle: [u8; 20],
    pub inputs: Vec<InputPair>,
    pub outputs: Vec<MandateOutput>,
}

impl StandardOrder {
    /// Compute the order identifier using Borsh serialization + keccak256
    pub fn order_identifier(&self, chain_id: u64, escrow_address: &[u8; 20]) -> [u8; 32] {
        let order_bytes = borsh::to_vec(self).expect("Failed to serialize order");
        let mut packed = Vec::with_capacity(order_bytes.len() + 8 + 20);
        packed.extend_from_slice(&order_bytes);
        packed.extend_from_slice(&chain_id.to_le_bytes());
        packed.extend_from_slice(escrow_address);
        keccak256(&packed).into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_order() -> StandardOrder {
        StandardOrder {
            user: [0x11; 20],
            nonce: [0; 32],
            origin_chain_id: 11155111,
            expires: 1700000000,
            fill_deadline: 1699999000,
            input_oracle: [0x22; 20],
            inputs: vec![InputPair {
                token: [0; 32],
                amount: [0; 32],
            }],
            outputs: vec![MandateOutput {
                oracle: [0; 32],
                settler: [0; 32],
                chain_id: 84532,
                token: [0; 32],
                amount: [0; 32],
                recipient: [0; 32],
                callback_data: vec![],
                context: vec![],
            }],
        }
    }

    #[test]
    fn test_order_identifier_deterministic() {
        let order = sample_order();
        let escrow = [0x33; 20];
        let chain_id = 11155111u64;

        let id1 = order.order_identifier(chain_id, &escrow);
        let id2 = order.order_identifier(chain_id, &escrow);

        assert_eq!(id1, id2, "Order identifier should be deterministic");
    }

    #[test]
    fn test_order_identifier_differs_by_chain() {
        let order = sample_order();
        let escrow = [0x33; 20];

        let id1 = order.order_identifier(1, &escrow);
        let id2 = order.order_identifier(2, &escrow);

        assert_ne!(id1, id2, "Different chain_id should produce different order_id");
    }

    #[test]
    fn test_order_identifier_differs_by_escrow() {
        let order = sample_order();
        let chain_id = 11155111u64;

        let id1 = order.order_identifier(chain_id, &[0x33; 20]);
        let id2 = order.order_identifier(chain_id, &[0x44; 20]);

        assert_ne!(id1, id2, "Different escrow should produce different order_id");
    }

    #[test]
    fn test_order_identifier_differs_by_nonce() {
        let mut order1 = sample_order();
        let mut order2 = sample_order();
        order2.nonce[0] = 1;

        let escrow = [0x33; 20];
        let chain_id = 11155111u64;

        let id1 = order1.order_identifier(chain_id, &escrow);
        let id2 = order2.order_identifier(chain_id, &escrow);

        assert_ne!(id1, id2, "Different nonce should produce different order_id");
    }

    #[test]
    fn test_order_borsh_roundtrip() {
        let order = sample_order();
        let bytes = borsh::to_vec(&order).expect("Failed to serialize");
        let decoded: StandardOrder = borsh::from_slice(&bytes).expect("Failed to deserialize");
        assert_eq!(order, decoded);
    }

    #[test]
    fn test_order_json_roundtrip() {
        let order = sample_order();
        let json = serde_json::to_string(&order).expect("Failed to serialize");
        let decoded: StandardOrder = serde_json::from_str(&json).expect("Failed to deserialize");
        assert_eq!(order, decoded);
    }
}
