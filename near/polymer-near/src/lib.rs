use alloy::primitives::{Bytes, hex};
use near_sdk::{AccountId, Gas, NearToken, PanicOnDefault, env, log, near, serde_json};
use tx_proof::{EVMTxProofArgs, Result};

pub mod evm_tx;
pub mod tx_proof;

mod mpc;
use mpc::{DomainId, Payload, SignRequestArgs};

use crate::{evm_tx::Order, tx_proof::ContractError};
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

    #[handle_result]
    #[payable]
    pub fn settle(&mut self, proof: Vec<u8>, order: Order) {
        let args =
            EVMTxProofArgs::try_from(Bytes::from(proof)).expect("Failed to decode evm tx proof");
        args.verify_tx(self.signer_chain_id, &self.signer_addr)
            .expect("Failed to verify evm tx proof");
        log!("evm tx proof verified");
        let evm_tx = evm_tx::UnsignedEvmTx::from_args(args).expect("Failed to construct evm tx");
        log!(
            "Constructed EIP-1559 tx hash: 0x{}",
            hex::encode(evm_tx.msg_hash())
        );
        let order_hash = order.order_hash();
        log!("order hash: 0x{}", hex::encode(order_hash));
        let req = SignRequestArgs {
            payload_v2: Some(Payload::from_legacy_ecdsa(evm_tx.msg_hash().into())),
            path: SETTLEMENT_PATH.to_string(),
            domain_id: Some(DomainId::legacy_ecdsa_id()),
            ..Default::default()
        };
        log!("signing request: {:?}", req);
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
        log!("created promise: {:?}", promise);
        env::promise_return(promise);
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
