use near_sdk::serde_json::json;

#[tokio::test]
async fn test_contract_is_operational() -> Result<(), Box<dyn std::error::Error>> {
    let contract_wasm = near_workspaces::compile_project("./").await?;

    test_basics_on(&contract_wasm).await?;
    Ok(())
}

async fn test_basics_on(contract_wasm: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
    let sandbox = near_workspaces::sandbox().await?;

    let user_account = sandbox.dev_create_account().await?;
    let contract = user_account.deploy(contract_wasm).await?.unwrap();

    // init the contract
    let signer_addr = [0u8; 20];
    let init_outcome = user_account
        .call(contract.id(), "new")
        .args_json(json!({"signer_addr": signer_addr, "signer_chain_id": 0u64}))
        .transact()
        .await?;
    assert!(
        init_outcome.is_success(),
        "{:#?}",
        init_outcome.into_result().unwrap_err()
    );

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
