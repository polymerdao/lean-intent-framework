mod common;

use alloy::{
    consensus::{SignableTransaction, TxEip1559, transaction::RlpEcdsaTx},
    primitives::{Bytes, PrimitiveSignature, U256, keccak256},
};
use common::*;
use k256::elliptic_curve::{Field, PrimeField, point::DecompressPoint, sec1::ToEncodedPoint};
use mpc_contract::crypto_shared::SignatureResponse;
use near_sdk::{
    NearToken,
    serde_json::{self, json},
};
use polymer_near::{evm_tx, tx_proof::EVMTxProofArgs};

#[tokio::test]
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
async fn test_settle() -> Result<(), Box<dyn std::error::Error>> {
    let ws = Workspace::with_mpc().await?;
    let mpc = ws.mpc();

    // Load EVM tx proof test data
    let test_data = TestTxData::load_from_file("testdata/evm-tx-proof.json")?;
    let args = EVMTxProofArgs::try_from(test_data.proof.clone()).expect("invalid proof");
    let evm_tx = evm_tx::UnsignedEvmTx::from_args(args).expect("failed to construct evm tx");
    let msg_hash: [u8; 32] = evm_tx.msg_hash.into();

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

    // Call polymer contract's settle method which calls mpc contract's sign method
    let status = ws
        .user_account
        .call(ws.polymer_contract.id(), "settle")
        .args_json(json!({"proof": test_data.proof.to_vec()}))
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
async fn test_tx_assembly() -> Result<(), Box<dyn std::error::Error>> {
    let ws = Workspace::with_mpc().await?;
    let mpc = ws.mpc();

    // Load EVM tx proof test data
    let test_data = TestTxData::load_from_file("testdata/evm-tx-proof.json")?;
    let args = EVMTxProofArgs::try_from(test_data.proof.clone()).expect("invalid proof");
    let evm_tx = evm_tx::UnsignedEvmTx::from_args(args).expect("failed to construct evm tx");
    let msg_hash: [u8; 32] = evm_tx.msg_hash.into();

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

    // Call polymer contract's settle method which calls mpc contract's sign method
    let status = ws
        .user_account
        .call(ws.polymer_contract.id(), "settle")
        .args_json(json!({"proof": test_data.proof.to_vec()}))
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

    // Get raw tx from validation result
    let validation_result = ws
        .user_account
        .call(ws.polymer_contract.id(), "validate_evm_tx_proof")
        .args_json(json!({"proof": test_data.proof.to_vec()}))
        .max_gas()
        .transact()
        .await?;
    validation_result.assert_success();
    let validation_result: evm_tx::ValidationResult =
        validation_result.into_result().unwrap().json()?;
    let raw_tx: TxEip1559 = serde_json::from_str(&validation_result.tx_json)?;
    println!("raw tx: {}", serde_json::to_string_pretty(&raw_tx)?);

    if let SignatureResponse::Secp256k1(sig) = returned_signature {
        let r_bytes = sig.big_r.affine_point.to_encoded_point(true);
        let s_bytes = sig.s.scalar.to_bytes();
        let r = U256::from_be_slice(&r_bytes.as_bytes()[1..33]);
        let s = U256::from_be_slice(&s_bytes);
        let parity = sig.recovery_id != 0;
        let signature = PrimitiveSignature::new(r, s, parity);
        let signed_tx = raw_tx.into_signed(signature);
        let mut buf = Vec::with_capacity(signed_tx.eip2718_encoded_length());
        signed_tx.eip2718_encode(&mut buf);
        let signed_tx_bytes = Bytes::from(buf);
        println!("signed tx bytes: {}", signed_tx_bytes);
        let derived_tx_hash = keccak256(&signed_tx_bytes);
        println!("derived tx hash: {}", derived_tx_hash);
        assert_eq!(&derived_tx_hash, signed_tx.hash());
    }

    Ok(())
}
