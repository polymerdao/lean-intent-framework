use alloy::primitives::{Bytes, hex};
use near_sdk::{AccountId, Gas, NearToken, PanicOnDefault, env, log, near, serde_json};
use tx_proof::{EVMTxProofArgs, Result};

pub mod evm_tx;
pub mod standard_order;
pub mod tx_proof;

mod mpc;
use mpc::{DomainId, Payload, SignRequestArgs};

use crate::standard_order::{StandardOrder, extract_order_id_from_calldata};
use crate::tx_proof::ContractError;
pub use evm_tx::{UnsignedEvmTx, ValidationResult};

/// EVM hash type, bytes32, aka bits-256
type EthHash = alloy::primitives::B256;

// TODO: Move this to a constructor parameter instead of a constant
const SETTLEMENT_PATH: &str = "polymer-settlement";

// Define the contract structure
#[near(contract_state)]
#[derive(PanicOnDefault)]
pub struct Contract {
    greeting: String,
    pub signer_addr: [u8; 20],
    pub signer_chain_id: u64,
    pub mpc_account: AccountId,
}

// Implement the contract structure
#[near]
impl Contract {
    #[init]
    pub fn new(signer_addr: [u8; 20], signer_chain_id: u64, mpc_account: AccountId) -> Self {
        Self {
            greeting: "Hello".to_string(),
            signer_addr,
            signer_chain_id,
            mpc_account,
        }
    }

    // Public method - returns the greeting saved, defaulting to DEFAULT_GREETING
    pub fn get_greeting(&self) -> String {
        self.greeting.clone()
    }

    // Public method - accepts a greeting, such as "howdy", and records it
    pub fn set_greeting(&mut self, greeting: String) {
        log!("Saving greeting: {greeting}");
        self.greeting = format!("changed: {}", greeting);
    }

    // validate evm tx proof
    #[handle_result]
    pub fn validate_evm_tx_proof(&self, proof: Vec<u8>) -> Result<ValidationResult> {
        let args = EVMTxProofArgs::try_from(Bytes::from(proof))?;
        args.verify_tx(self.signer_chain_id, &self.signer_addr)?;

        // Construct EIP-1559 transaction request from the proof
        let evm_tx =
            evm_tx::UnsignedEvmTx::from_args(args).map_err(|_| ContractError::InvalidPayload)?;

        log!(
            "Constructed EIP-1559 tx hash: 0x{}",
            hex::encode(evm_tx.msg_hash())
        );
        Ok(evm_tx.into())
    }

    /// Settle an order by validating escrow and fill proofs
    ///
    /// # Arguments
    /// * `escrow_proof` - Polymer proof of user's escrow transaction on source chain
    /// * `fill_proof` - Polymer proof of solver's fill transaction on destination chain
    /// * `order` - The StandardOrder that was escrowed and filled
    /// * `escrow_address` - The MPC-controlled EOA that received the escrow
    /// * `solver` - The solver address to receive the escrowed funds
    ///
    /// # Flow
    /// 1. Verify both Polymer proofs
    /// 2. Extract order_id from both proofs' tx calldata
    /// 3. Verify order_id matches between escrow and fill proofs
    /// 4. Compute order.order_identifier() and verify it matches
    /// 5. Verify fill details match order.outputs[0]
    /// 6. Request MPC signature for release transaction
    #[payable]
    pub fn settle(
        &mut self,
        escrow_proof: Vec<u8>,
        fill_proof: Vec<u8>,
        order: StandardOrder,
        escrow_address: [u8; 20],
        solver: [u8; 20],
    ) {
        // 1. Verify escrow proof
        let escrow_args = EVMTxProofArgs::try_from(Bytes::from(escrow_proof))
            .expect("Failed to decode escrow proof");
        escrow_args
            .verify_tx(self.signer_chain_id, &self.signer_addr)
            .expect("Failed to verify escrow proof");
        log!("Escrow proof verified for chain {}", escrow_args.chain_id);

        // 2. Verify escrow was sent to the provided escrow_address
        assert!(
            escrow_args.tx_to == escrow_address,
            "Escrow tx recipient does not match provided escrow_address"
        );

        // 3. Verify fill proof
        let fill_args = EVMTxProofArgs::try_from(Bytes::from(fill_proof))
            .expect("Failed to decode fill proof");
        fill_args
            .verify_tx(self.signer_chain_id, &self.signer_addr)
            .expect("Failed to verify fill proof");
        log!("Fill proof verified for chain {}", fill_args.chain_id);

        // 4. Extract order_id from escrow tx calldata
        let escrow_order_id = extract_order_id_from_calldata(&escrow_args.tx_data)
            .expect("Invalid order ID in escrow calldata");
        log!("Escrow order_id: 0x{}", hex::encode(escrow_order_id));

        // 5. Extract order_id from fill tx calldata
        let fill_order_id = extract_order_id_from_calldata(&fill_args.tx_data)
            .expect("Invalid order ID in fill calldata");
        log!("Fill order_id: 0x{}", hex::encode(fill_order_id));

        // 6. Verify order_ids match between escrow and fill
        assert!(
            escrow_order_id == fill_order_id,
            "Order ID mismatch between escrow and fill proofs"
        );
        log!("Order IDs match");

        // 7. Compute expected order_id from order struct
        let computed_order_id = order.order_identifier(escrow_args.chain_id, &escrow_address);
        log!("Computed order_id: 0x{}", hex::encode(computed_order_id));

        // 8. Verify computed order_id matches escrow proof's order_id
        assert!(
            computed_order_id == escrow_order_id,
            "Computed order ID does not match escrow proof"
        );
        log!("Order identifier verified");

        // 9. Validate order has not expired
        let current_timestamp = env::block_timestamp() / 1_000_000_000; // ns to seconds
        assert!(
            !order.is_expired(current_timestamp),
            "Order has expired"
        );
        log!("Order not expired (expires: {}, current: {})", order.expires, current_timestamp);

        // 10. Validate escrow amount matches order inputs (native ETH only for now)
        let total_input: alloy::primitives::U256 = order.inputs.iter().fold(
            alloy::primitives::U256::ZERO,
            |acc, input| acc + alloy::primitives::U256::from_be_bytes(input.amount)
        );
        assert!(
            escrow_args.tx_value >= total_input,
            "Escrow amount insufficient for order inputs"
        );
        log!("Escrow amount validated: {} >= {}", escrow_args.tx_value, total_input);

        // 11. Validate fill matches order.outputs[0]
        assert!(!order.outputs.is_empty(), "Order has no outputs");
        let output = &order.outputs[0];

        // 12. Verify fill chain_id matches output chain_id
        assert!(
            fill_args.chain_id == output.chain_id,
            "Fill chain ID does not match order output"
        );

        // 13. Verify fill recipient (tx_to) matches output recipient (lower 20 bytes of bytes32)
        let expected_recipient: [u8; 20] = output.recipient[12..32]
            .try_into()
            .expect("Invalid recipient format");
        assert!(
            fill_args.tx_to == expected_recipient,
            "Fill recipient does not match order output"
        );

        // 14. Verify fill amount (tx_value) matches output amount
        let expected_amount = alloy::primitives::U256::from_be_bytes(output.amount);
        assert!(
            fill_args.tx_value >= expected_amount,
            "Fill amount insufficient"
        );

        log!(
            "Fill validated: recipient=0x{}, amount={}",
            hex::encode(fill_args.tx_to),
            fill_args.tx_value
        );

        // 15. Construct release transaction (transfer escrow to solver)
        // For now, we'll construct a simple transfer from escrow to solver
        let release_tx = evm_tx::UnsignedEvmTx::from_release(
            escrow_args.chain_id,
            escrow_address,
            solver,
            escrow_args.tx_value, // Release the escrowed amount
            escrow_args.tx_nonce + 1, // Use next nonce
        )
        .expect("Failed to construct release transaction");

        log!(
            "Release tx hash: 0x{}",
            hex::encode(release_tx.msg_hash())
        );

        // 16. Request MPC signature
        let req = SignRequestArgs {
            payload_v2: Some(Payload::from_legacy_ecdsa(release_tx.msg_hash().into())),
            path: SETTLEMENT_PATH.to_string(),
            domain_id: Some(DomainId::legacy_ecdsa_id()),
            ..Default::default()
        };
        log!("Signing request: {:?}", req);

        let promise = env::promise_create(
            self.mpc_account.clone(),
            "sign",
            serde_json::json!({"request": req})
                .to_string()
                .into_bytes()
                .as_slice(),
            NearToken::from_yoctonear(1),
            Gas::from_tgas(15),
        );
        log!("Created promise: {:?}", promise);
        env::promise_return(promise);
        // NOTE: Do NOT return Ok(()) here - promise_return sets the function return value
        // Returning Ok(()) would override the promise result with null
    }
}

/*
 * The rest of this file holds the inline tests for the code above
 * Learn more about Rust tests: https://doc.rust-lang.org/book/ch11-01-writing-tests.html
 */
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn get_default_greeting() {
        let contract = Contract::new([0; 20], 0, "mpc.test.near".parse().unwrap());
        // this test did not call set_greeting so should return the default "Hello" greeting
        assert_eq!(contract.get_greeting(), "Hello");
    }

    #[test]
    fn set_then_get_greeting() {
        let mut contract = Contract::new([0; 20], 0, "mpc.test.near".parse().unwrap());
        contract.set_greeting("howdy".to_string());
        assert_eq!(contract.get_greeting(), "changed: howdy");
    }
}
