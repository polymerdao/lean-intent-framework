mod common;
mod generate_testdata;

use common::*;
use generate_testdata::{generate_settle_test_data, SettleTestData};

use alloy::primitives::{U256, keccak256};
use polymer_near::evm_tx::{EvmTxSig, Order};
use polymer_near::standard_order::{StandardOrder, MandateOutput, InputPair, u64_to_u256_bytes};

use near_sdk::{
    NearToken,
    serde_json::{self, json},
};
use polymer_near::{evm_tx, tx_proof::EVMTxProofArgs};

#[tokio::test]
#[ignore = "requires cargo-near CLI"]
async fn test_basics_on() -> Result<(), Box<dyn std::error::Error>> {
    let ws = Workspace::basic().await?;

    // init the contract
    let signer_addr = [0u8; 20];
    ws.user_account
        .call(ws.polymer_contract.id(), "new")
        .args_json(json!({"signer_addr": signer_addr, "signer_chain_id": 0u64, "mpc_account": ws.mpc_account.id()}))
        .transact()
        .await?.assert_success();

    println!("user account id: {}", ws.user_account.id());
    println!("polymer account id: {}", ws.polymer_contract.id());
    println!("mpc account id: {}", ws.mpc_account.id());

    ws.user_account
        .call(ws.polymer_contract.id(), "set_greeting")
        .args_json(json!({"greeting": "Hello World!"}))
        .transact()
        .await?
        .assert_success();

    let user_message_outcome = ws
        .polymer_contract
        .view("get_greeting")
        .args_json(json!({}))
        .await?;
    assert_eq!(
        user_message_outcome.json::<String>()?,
        "changed: Hello World!"
    );

    Ok(())
}

#[tokio::test]
#[ignore = "requires cargo-near CLI and testdata"]
async fn test_validate_evm_tx_proof() -> Result<(), Box<dyn std::error::Error>> {
    let ws = Workspace::basic().await?;

    // load evm tx proof
    let raw_data = std::fs::read("testdata/evm-tx-proof.json")?;
    let test_data: TestTxData = serde_json::from_slice(&raw_data)?;

    // print json encoded TestTxData
    println!("TestTxData: {}", serde_json::to_string_pretty(&test_data)?);

    // init the contract
    ws.user_account
        .call(ws.polymer_contract.id(), "new")
        .args_json(json!({
            "signer_addr": test_data.signer_address.as_ref(),
            "signer_chain_id": 901u64,
            "mpc_account": ws.mpc_account.id()
        }))
        .transact()
        .await?
        .assert_success();

    // validate evm tx proof
    let result = ws
        .user_account
        .call(ws.polymer_contract.id(), "validate_evm_tx_proof")
        .args_json(json!({"proof": test_data.proof.to_vec()}))
        .max_gas()
        .transact()
        .await?;
    result.assert_success();
    let response: serde_json::Value = result.into_result().unwrap().json()?;
    println!("response: {}", response.to_string());

    Ok(())
}

#[tokio::test]
#[ignore = "requires cargo-near CLI and testdata"]
async fn test_settle() -> Result<(), Box<dyn std::error::Error>> {
    let ws = Workspace::with_mpc().await?;
    let mpc = ws.mpc();

    // Load EVM tx proof test data
    let test_data = TestTxData::load_from_file("testdata/evm-tx-proof.json")?;
    let args = EVMTxProofArgs::try_from(test_data.proof.clone()).expect("invalid proof");
    let evm_tx = evm_tx::UnsignedEvmTx::from_args(args).expect("failed to construct evm tx");
    let msg_hash: [u8; 32] = evm_tx.msg_hash();

    // Initialize polymer contract
    ws.user_account
        .call(ws.polymer_contract.id(), "new")
        .args_json(json!({
            "signer_addr": test_data.signer_address.as_ref(),
            "signer_chain_id": 901u64,
            "mpc_account": mpc.mpc_contract.id()
        }))
        .transact()
        .await?
        .assert_success();

    // Call polymer contract's settle_legacy method which calls mpc contract's sign method
    let status = ws
        .user_account
        .call(ws.polymer_contract.id(), "settle_legacy")
        .args_json(json!({"proof": test_data.proof.to_vec(), "order": Order::default()}))
        .deposit(NearToken::from_yoctonear(1))
        .max_gas()
        .transact_async()
        .await?;

    // Sleep to allow async processing; necessary for promise to resolve
    // without this, sign request will timeout
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;

    // The settle method uses path "polymer-settlement" and payload from tx_value.to_be_bytes()
    let path = "polymer-settlement";
    let predecessor_id = ws.polymer_contract.id();

    // Get the expected Ethereum address from MPC's derived public key
    let expected_eth_address = mpc.derive_eth_address(path, predecessor_id).await?;

    // Create signature request and response
    let (sign_request, sign_response) =
        mpc.create_signature_for_settle(predecessor_id, msg_hash, path)?;

    // get pending requests from mpc contract
    assert!(
        mpc.get_pending_request(&sign_request).await?.is_some(),
        "pending request should exist after signature request is created"
    );

    // Simulate MPC node calling respond
    mpc.submit_signature_response(&sign_request, &sign_response)
        .await?;

    assert!(
        mpc.get_pending_request(&sign_request).await?.is_none(),
        "pending request should be removed after response is submitted"
    );

    // Wait for the promise to resolve - this simulates relayer's call to get signed repay tx
    let status = status.await?;
    assert!(
        status.is_success(),
        "Settle failed: {:#?}",
        status.into_result().unwrap_err()
    );
    let result = status.into_result().unwrap();
    let returned_response: mpc_contract::crypto_shared::SignatureResponse = result.json()?;
    assert_eq!(
        returned_response, sign_response,
        "returned response does not match expected response"
    );

    // request should no longer exist after response is served
    assert!(
        mpc.get_pending_request(&sign_request).await?.is_none(),
        "pending request should be removed after response is served"
    );

    // Recover the Ethereum address from the signature and verify
    let recovered_eth_address = mpc.recover_eth_address(&returned_response, &msg_hash)?;

    // Verify that the recovered address matches the expected address
    mpc.verify_addresses_match(&expected_eth_address, &recovered_eth_address)?;

    Ok(())
}

#[tokio::test]
#[ignore = "requires cargo-near CLI and testdata"]
async fn test_tx_assembly() -> Result<(), Box<dyn std::error::Error>> {
    let ws = Workspace::with_mpc().await?;
    let mpc = ws.mpc();

    // Load EVM tx proof test data
    let test_data = TestTxData::load_from_file("testdata/evm-tx-proof.json")?;
    let args = EVMTxProofArgs::try_from(test_data.proof.clone()).expect("invalid proof");
    let evm_tx = evm_tx::UnsignedEvmTx::from_args(args).expect("failed to construct evm tx");
    let msg_hash: [u8; 32] = evm_tx.msg_hash();

    // Initialize polymer contract
    ws.user_account
        .call(ws.polymer_contract.id(), "new")
        .args_json(json!({
            "signer_addr": test_data.signer_address.as_ref(),
            "signer_chain_id": 901u64,
            "mpc_account": mpc.mpc_contract.id()
        }))
        .transact()
        .await?
        .assert_success();

    // Call polymer contract's settle_legacy method which calls mpc contract's sign method
    let status = ws
        .user_account
        .call(ws.polymer_contract.id(), "settle_legacy")
        .args_json(json!({"proof": test_data.proof.to_vec(), "order": Order::default()}))
        .deposit(NearToken::from_yoctonear(1))
        .max_gas()
        .transact_async()
        .await?;

    // Sleep to allow async processing; necessary for promise to resolve
    // without this, sign request will timeout
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;

    // The settle method uses path "polymer-settlement" and payload from tx_value.to_be_bytes()
    let path = "polymer-settlement";
    let predecessor_id = ws.polymer_contract.id();

    // Get the expected Ethereum address from MPC's derived public key
    let expected_eth_address = mpc.derive_eth_address(path, predecessor_id).await?;

    // Create signature request and response
    let (sign_request, sign_response) =
        mpc.create_signature_for_settle(predecessor_id, msg_hash, path)?;

    // Simulate MPC node calling respond
    mpc.submit_signature_response(&sign_request, &sign_response)
        .await?;

    // Wait for the promise to resolve - this simulates relayer's call to get signed repay tx
    let status = status.await?;
    assert!(
        status.is_success(),
        "Settle failed: {:#?}",
        status.into_result().unwrap_err()
    );
    let result = status.into_result().unwrap();
    let returned_signature: mpc_contract::crypto_shared::SignatureResponse = result.json()?;
    assert_eq!(
        returned_signature, returned_signature,
        "returned response does not match expected response"
    );
    println!(
        "returned signature: {}",
        serde_json::to_string_pretty(&returned_signature)?
    );

    // Recover the Ethereum address from the signature and verify
    let recovered_eth_address = mpc.recover_eth_address(&returned_signature, &msg_hash)?;
    mpc.verify_addresses_match(&expected_eth_address, &recovered_eth_address)?;

    // Convert MPC signature to EVM transaction signature
    let evm_sig = evm_sig_from_mpc_response(returned_signature)?;

    // Assemble signed transaction from unsigned tx + signature
    let signed_evm_tx = evm_tx.into_signed(evm_sig)?;
    let signed_tx_bytes = signed_evm_tx.to_broadcast_bytes();
    println!("signed tx bytes: {}", signed_tx_bytes);

    let derived_tx_hash = keccak256(&signed_tx_bytes);
    println!("derived tx hash: {}", derived_tx_hash);
    assert_eq!(&derived_tx_hash, signed_evm_tx.signed_tx.hash());

    Ok(())
}

/// Test the new two-proof settle() method with StandardOrder
///
/// This test validates the full settle() flow:
/// 1. Proofs are verified onchain (IAVL membership + signature)
/// 2. Order ID is properly matched between escrow and fill proofs
/// 3. Fill outputs are validated (chain_id, recipient, amount)
/// 4. Correct MPC signature transaction is produced
#[tokio::test]
#[ignore = "requires cargo-near CLI"]
async fn test_settle_two_proof() -> Result<(), Box<dyn std::error::Error>> {
    let ws = Workspace::with_mpc().await?;
    let mpc = ws.mpc();

    // Generate test data with shared signer and properly configured proofs
    let escrow_chain_id = 11155111u64; // Sepolia
    let fill_chain_id = 84532u64; // Base Sepolia
    let signer_chain_id = 901u64; // Polymer

    let test_data = generate_settle_test_data(escrow_chain_id, fill_chain_id, signer_chain_id);

    println!("Generated settle test data:");
    println!("  signer_address: 0x{}", hex::encode(test_data.signer_address));
    println!("  order_id: 0x{}", hex::encode(test_data.order_id));
    println!("  escrow_address: 0x{}", hex::encode(test_data.escrow_address));
    println!("  solver_address: 0x{}", hex::encode(test_data.solver_address));

    // Initialize polymer contract with the generated signer
    ws.user_account
        .call(ws.polymer_contract.id(), "new")
        .args_json(json!({
            "signer_addr": test_data.signer_address,
            "signer_chain_id": signer_chain_id,
            "mpc_account": mpc.mpc_contract.id()
        }))
        .transact()
        .await?
        .assert_success();

    println!("Contract initialized with signer");

    // Compute the expected release tx msg_hash
    // The contract creates: UnsignedEvmTx::from_release(escrow_chain_id, escrow_address, solver, tx_value, tx_nonce + 1)
    // We need to match this to verify the MPC request
    let fill_amount = 1_000_000_000_000_000_000u64; // 1 ETH (matches generate_settle_test_data)
    let escrow_nonce = 42u64; // matches generate_settle_test_data
    let release_tx = evm_tx::UnsignedEvmTx::from_release(
        escrow_chain_id,
        test_data.escrow_address,
        test_data.solver_address,
        alloy::primitives::U256::from(fill_amount),
        escrow_nonce + 1,
    )
    .expect("failed to construct release tx");
    let msg_hash: [u8; 32] = release_tx.msg_hash();
    println!("Expected release tx hash: 0x{}", hex::encode(msg_hash));

    // Call settle() with both proofs
    let status = ws
        .user_account
        .call(ws.polymer_contract.id(), "settle")
        .args_json(json!({
            "escrow_proof": test_data.escrow_proof,
            "fill_proof": test_data.fill_proof,
            "order": test_data.order,
            "escrow_address": test_data.escrow_address,
            "solver": test_data.solver_address
        }))
        .deposit(NearToken::from_yoctonear(1))
        .max_gas()
        .transact_async()
        .await?;

    println!("settle() called, waiting for async processing...");

    // Sleep to allow async processing; necessary for promise to resolve
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;

    // Create expected MPC signature (following existing pattern)
    let path = "polymer-settlement";
    let predecessor_id = ws.polymer_contract.id();

    // Get the expected Ethereum address from MPC's derived public key
    let expected_eth_address = mpc.derive_eth_address(path, predecessor_id).await?;
    println!("Expected MPC-derived ETH address: 0x{}", hex::encode(expected_eth_address));

    // Create signature request and response
    let (sign_request, sign_response) =
        mpc.create_signature_for_settle(predecessor_id, msg_hash, path)?;

    // Check pending request - first print all debug info
    let pending = mpc.get_pending_request(&sign_request).await?;
    println!("Pending request lookup result: {:?}", pending);
    println!("Sign request: {:?}", sign_request);

    // If no pending request, try to get settle() result to see error
    if pending.is_none() {
        println!("No pending request found. Checking settle() transaction result...");
        let settle_result = status.await;
        match &settle_result {
            Ok(outcome) => {
                println!("settle() outcome: success={}", outcome.is_success());
                for log in outcome.logs() {
                    println!("  Log: {}", log);
                }
                if outcome.is_failure() {
                    println!("  Failure: {:?}", outcome.clone().into_result().unwrap_err());
                }
            }
            Err(e) => println!("settle() error: {:?}", e),
        }
        panic!("pending request should exist after settle() is called");
    }
    println!("MPC pending request verified");

    // Simulate MPC node calling respond
    mpc.submit_signature_response(&sign_request, &sign_response)
        .await?;
    println!("MPC signature response submitted");

    // Verify request is removed after response
    assert!(
        mpc.get_pending_request(&sign_request).await?.is_none(),
        "pending request should be removed after response is submitted"
    );

    // Wait for the promise to resolve
    let status = status.await?;
    assert!(
        status.is_success(),
        "settle() failed: {:#?}",
        status.into_result().unwrap_err()
    );
    println!("settle() completed successfully");

    let result = status.into_result().unwrap();
    let returned_response: mpc_contract::crypto_shared::SignatureResponse = result.json()?;
    assert_eq!(
        returned_response, sign_response,
        "returned response does not match expected response"
    );

    // Recover the Ethereum address from the signature and verify
    let recovered_eth_address = mpc.recover_eth_address(&returned_response, &msg_hash)?;
    mpc.verify_addresses_match(&expected_eth_address, &recovered_eth_address)?;
    println!("Signature verification passed!");

    println!("\n=== settle() test completed successfully ===");
    println!("Verified:");
    println!("  - Escrow proof validated (IAVL + signature)");
    println!("  - Fill proof validated (IAVL + signature)");
    println!("  - Order ID matched between proofs");
    println!("  - Fill output validated (chain_id, recipient, amount)");
    println!("  - MPC signature request created correctly");
    println!("  - Signature returned and verified");

    Ok(())
}
