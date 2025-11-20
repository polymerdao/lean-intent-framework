use alloy::primitives::Bytes;
use near_sdk::{AccountId, Gas, NearToken, PanicOnDefault, env, log, near, serde_json};
use tx_proof::{EVMTxProofArgs, Result};

mod evm_tx;
mod mpc;
pub mod tx_proof;

use mpc::{DomainId, Payload, SignRequestArgs};

use crate::tx_proof::ContractError;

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
    pub fn validate_evm_tx_proof(&self, proof: Vec<u8>) -> Result<String> {
        let args = EVMTxProofArgs::try_from(Bytes::from(proof))?;
        args.verify_tx(self.signer_chain_id, &self.signer_addr)?;

        // Construct EIP-1559 transaction request from the proof
        let evm_tx = evm_tx::EvmTx::new(args);

        let encoded_tx = evm_tx.encode().map_err(|e| ContractError::InvalidPayload)?;

        log!("Constructed EIP-1559 tx hash: {}", encoded_tx.tx_hash);
        let json = serde_json::json!({
            "tx_hash": encoded_tx.tx_hash.to_string(),
            "encoded_tx": encoded_tx.encoded_tx.to_string(),
        });

        Ok(json.to_string())
    }

    #[handle_result]
    #[payable]
    pub fn settle(&mut self, proof: Vec<u8>) {
        let args =
            EVMTxProofArgs::try_from(Bytes::from(proof)).expect("Failed to decode evm tx proof");
        args.verify_tx(self.signer_chain_id, &self.signer_addr)
            .expect("Failed to verify evm tx proof");
        log!("evm tx proof verified");
        let req = SignRequestArgs {
            payload_v2: Some(Payload::from_legacy_ecdsa(args.tx_value.to_be_bytes())),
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
