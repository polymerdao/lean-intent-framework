// Find all our documentation at https://docs.near.org
use near_sdk::{log, near, PanicOnDefault};

mod tx_proof;

use alloy_primitives::Bytes;
use tx_proof::{EVMTxProofArgs, Result};

// Define the contract structure
#[near(contract_state)]
#[derive(PanicOnDefault)]
pub struct Contract {
    greeting: String,
    pub signer_addr: [u8; 20],
    pub signer_chain_id: u64,
}

// Implement the contract structure
#[near]
impl Contract {
    #[init]
    pub fn new(signer_addr: [u8; 20], signer_chain_id: u64) -> Self {
        Self {
            greeting: "Hello".to_string(),
            signer_addr,
            signer_chain_id,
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
    pub fn validate_evm_tx_proof(&self, proof: Vec<u8>) -> Result<()> {
        let args = EVMTxProofArgs::try_from(Bytes::from(proof))?;
        args.verify_tx(self.signer_chain_id, &self.signer_addr)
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
        let contract = Contract::new([0; 20], 0);
        // this test did not call set_greeting so should return the default "Hello" greeting
        assert_eq!(contract.get_greeting(), "Hello");
    }

    #[test]
    fn set_then_get_greeting() {
        let mut contract = Contract::new([0; 20], 0);
        contract.set_greeting("howdy".to_string());
        assert_eq!(contract.get_greeting(), "changed: howdy");
    }
}
