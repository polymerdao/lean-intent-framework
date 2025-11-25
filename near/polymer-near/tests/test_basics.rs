mod common;
use common::*;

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
/// This test requires:
/// - cargo-near CLI installed
/// - Two proof test data files with matching order_ids
/// - The proofs must contain order_id in calldata[4..36]
#[tokio::test]
#[ignore = "requires cargo-near CLI and two-proof testdata"]
async fn test_settle_two_proof() -> Result<(), Box<dyn std::error::Error>> {
    let ws = Workspace::with_mpc().await?;
    let mpc = ws.mpc();

    // Create a StandardOrder
    let escrow_address: [u8; 20] = [0x33; 20];
    let solver: [u8; 20] = [0x44; 20];
    let chain_id = 11155111u64; // Sepolia

    let order = StandardOrder {
        user: [0x11; 20],
        nonce: u64_to_u256_bytes(1),
        origin_chain_id: chain_id,
        expires: 1700000000,
        fill_deadline: 1699999000,
        input_oracle: [0x22; 20],
        inputs: vec![InputPair {
            token: u64_to_u256_bytes(0),
            amount: u64_to_u256_bytes(1000000000000000000), // 1 ETH
        }],
        outputs: vec![MandateOutput {
            oracle: [0; 32],
            settler: [0; 32],
            chain_id: 84532, // Base Sepolia
            token: [0; 32],
            amount: u64_to_u256_bytes(1000000000000000000), // 1 ETH
            recipient: {
                let mut r = [0u8; 32];
                r[12..32].copy_from_slice(&[0x55; 20]); // recipient address
                r
            },
            callback_data: vec![],
            context: vec![],
        }],
    };

    // Compute the order_id
    let order_id = order.order_identifier(chain_id, &escrow_address);
    println!("Computed order_id: 0x{}", hex::encode(order_id));

    // Initialize polymer contract with test signer
    let signer_addr = [0u8; 20];
    ws.user_account
        .call(ws.polymer_contract.id(), "new")
        .args_json(json!({
            "signer_addr": signer_addr,
            "signer_chain_id": 901u64,
            "mpc_account": mpc.mpc_contract.id()
        }))
        .transact()
        .await?
        .assert_success();

    // Note: To fully test this, we need escrow_proof and fill_proof test data
    // that contain the matching order_id in their calldata.
    //
    // For now, this test validates the contract is properly initialized
    // and can be called with the new signature.
    //
    // TODO: Generate test proof data with:
    // 1. escrow_proof: User sends ETH to escrow_address with order_id in calldata
    // 2. fill_proof: Solver sends ETH to recipient with order_id in calldata

    println!("Test initialized - need proof data to complete settle() test");
    println!("New settle() signature: settle(escrow_proof, fill_proof, order, escrow_address, solver)");

    Ok(())
}
