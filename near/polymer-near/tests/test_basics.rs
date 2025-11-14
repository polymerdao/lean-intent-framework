use alloy_primitives::{Bytes, U32, U64, U256};
use near_sdk::Gas;
use near_sdk::serde::{Deserialize, Serialize};
use near_sdk::serde_json::{self, json};

#[tokio::test]
async fn test_contract_is_operational() -> Result<(), Box<dyn std::error::Error>> {
    let contract_wasm = near_workspaces::compile_project("./").await?;

    test_basics_on(&contract_wasm).await?;
    test_validate_evm_tx_proof(&contract_wasm).await?;
    Ok(())
}

async fn test_basics_on(contract_wasm: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
    let sandbox = near_workspaces::sandbox().await?;

    let user_account = sandbox.dev_create_account().await?;
    let mpc_account = sandbox.dev_create_account().await?;
    let contract = user_account.deploy(contract_wasm).await?.unwrap();

    // init the contract
    let signer_addr = [0u8; 20];
    let init_outcome = user_account
        .call(contract.id(), "new")
        .args_json(json!({"signer_addr": signer_addr, "signer_chain_id": 0u64, "mpc_account": mpc_account.id()}))
        .transact()
        .await?;
    assert!(
        init_outcome.is_success(),
        "{:#?}",
        init_outcome.into_result().unwrap_err()
    );

    println!("user account id: {}", user_account.id());
    println!("polymer account id: {}", contract.id());
    println!("mpc account id: {}", mpc_account.id());

    let outcome = user_account
        .call(contract.id(), "set_greeting")
        .args_json(json!({"greeting": "Hello World!"}))
        .transact()
        .await?;
    assert!(
        outcome.is_success(),
        "{:#?}",
        outcome.into_result().unwrap_err()
    );

    let user_message_outcome = contract.view("get_greeting").args_json(json!({})).await?;
    assert_eq!(
        user_message_outcome.json::<String>()?,
        "changed: Hello World!"
    );

    Ok(())
}

async fn test_validate_evm_tx_proof(
    contract_wasm: &[u8],
) -> Result<(), Box<dyn std::error::Error>> {
    let sandbox = near_workspaces::sandbox().await?;

    let user_account = sandbox.dev_create_account().await?;
    let mpc_account = sandbox.dev_create_account().await?;
    let contract = user_account.deploy(contract_wasm).await?.unwrap();

    // load evm tx proof
    let raw_data = std::fs::read("testdata/evm-tx-proof.json")?;
    let test_data: TestTxData = serde_json::from_slice(&raw_data)?;

    // init the contract
    let init_outcome = user_account
        .call(contract.id(), "new")
        .args_json(json!({
            "signer_addr": test_data.signer_address.as_ref(),
            "signer_chain_id": 901u64,
            "mpc_account": mpc_account.id()
        }))
        .transact()
        .await?;
    assert!(
        init_outcome.is_success(),
        "{:#?}",
        init_outcome.into_result().unwrap_err()
    );

    // validate evm tx proof
    let validate_outcome = user_account
        .call(contract.id(), "validate_evm_tx_proof")
        .args_json(json!({"proof": test_data.proof.to_vec()}))
        .max_gas()
        .transact()
        .await?;
    assert!(
        validate_outcome.is_success(),
        "{:#?}",
        validate_outcome.into_result().unwrap_err()
    );
    println!("validate_outcome: {:#?}", validate_outcome);

    Ok(())
}

#[derive(Debug, Serialize, Deserialize)]
struct TestTxData {
    tx_hash: Bytes,
    tx: Tx,
    proof: Bytes,
    signer_address: Bytes,
}

#[derive(Debug, Serialize, Deserialize)]
struct Tx {
    from: Bytes,
    to: Bytes,
    value: U256,
    input: Bytes,
    nonce: U64,
    tx_index: U32,
}
