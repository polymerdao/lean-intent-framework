use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
};
use k256::elliptic_curve::PrimeField;
use near_sdk::serde_json;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

// Include common module inline which provides all test utilities
#[path = "../../tests/common.rs"]
mod common;
use common::*;

#[derive(Debug, Deserialize, Clone)]
struct Config {
    server: ServerConfig,
    accounts: AccountsConfig,
    polymer: PolymerConfig,
    mpc: MpcConfig,
}

#[derive(Debug, Deserialize, Clone)]
struct ServerConfig {
    host: String,
    port: u16,
}

#[derive(Debug, Deserialize, Clone)]
struct AccountsConfig {
    user: String,
    polymer: String,
    mpc: String,
}

#[derive(Debug, Deserialize, Clone)]
struct PolymerConfig {
    signer_addr: String,
    signer_chain_id: u64,
    settlement_path: String,
}

#[derive(Debug, Deserialize, Clone)]
struct MpcConfig {
    secret_scalar: String,
    participant_count: usize,
    threshold: u32,
}

#[derive(Clone)]
struct AppState {
    workspace: Arc<Workspace>,
    config: Arc<Config>,
}

#[derive(Serialize)]
struct InfoResponse {
    polymer_contract_id: String,
    mpc_contract_id: String,
    signer_addr: String,
    signer_chain_id: u64,
    settlement_path: String,
}

#[derive(Serialize, Deserialize)]
struct CallRequest {
    method: String,
    #[serde(default)]
    params: serde_json::Value,
}

#[derive(Serialize)]
struct CallResponse {
    success: bool,
    result: Option<serde_json::Value>,
    error: Option<String>,
}

#[derive(Serialize)]
struct AsyncStatusResponse {
    sender_id: String,
    transaction_hash: String,
}

#[derive(Deserialize)]
struct TxResultRequest {
    sender_id: String,
    transaction_hash: String,
}

#[derive(Serialize)]
struct EscrowEvmResponse {
    evm_address: String,
}

async fn info_handler(State(state): State<AppState>) -> impl IntoResponse {
    let response = InfoResponse {
        polymer_contract_id: state.workspace.polymer_contract.id().to_string(),
        mpc_contract_id: state.workspace.mpc().mpc_contract.id().to_string(),
        signer_addr: state.config.polymer.signer_addr.clone(),
        signer_chain_id: state.config.polymer.signer_chain_id,
        settlement_path: state.config.polymer.settlement_path.clone(),
    };
    Json(response)
}

async fn call_polymer_handler(
    State(state): State<AppState>,
    Json(payload): Json<CallRequest>,
) -> impl IntoResponse {
    // Parse params as JSON object
    let params = if payload.params.is_null() {
        serde_json::json!({})
    } else {
        payload.params
    };

    println!(
        "call_polymer {method}: {params}",
        method = payload.method,
        params = serde_json::to_string(&params).unwrap()
    );

    // Call the polymer contract method
    let result = state
        .workspace
        .user_account
        .call(state.workspace.polymer_contract.id(), &payload.method)
        .args_json(params)
        .max_gas()
        .transact()
        .await;

    exe_result_to_response(result)
}

async fn call_mpc_handler(
    State(state): State<AppState>,
    Json(payload): Json<CallRequest>,
) -> impl IntoResponse {
    // Parse params as JSON object
    let params = if payload.params.is_null() {
        serde_json::json!({})
    } else {
        payload.params
    };

    // Call the mpc contract method
    let result = state
        .workspace
        .user_account
        .call(state.workspace.mpc().mpc_contract.id(), &payload.method)
        .args_json(params)
        .max_gas()
        .transact()
        .await;

    match result {
        Ok(execution_result) => {
            if execution_result.is_success() {
                // Try to parse the result as JSON
                let json_result = execution_result.json::<serde_json::Value>().ok();

                Json(CallResponse {
                    success: true,
                    result: json_result,
                    error: None,
                })
            } else {
                let error_msg = format!("{:#?}", execution_result.into_result().unwrap_err());
                Json(CallResponse {
                    success: false,
                    result: None,
                    error: Some(error_msg),
                })
            }
        }
        Err(e) => Json(CallResponse {
            success: false,
            result: None,
            error: Some(e.to_string()),
        }),
    }
}

async fn call_polymer_async_handler(
    State(state): State<AppState>,
    Json(payload): Json<CallRequest>,
) -> impl IntoResponse {
    // Parse params as JSON object
    let params = if payload.params.is_null() {
        serde_json::json!({})
    } else {
        payload.params
    };

    println!(
        "call_polymer_async {method}: {params}",
        method = payload.method,
        params = serde_json::to_string(&params).unwrap()
    );

    // Use spawn_blocking to handle !Send future from transact_async
    let result = tokio::task::spawn_blocking(move || {
        // Create a new runtime for the blocking task
        let rt = tokio::runtime::Handle::current();
        let local = tokio::task::LocalSet::new();

        rt.block_on(local.run_until(async move {
            // Call the polymer contract method using transact_async
            let mut call = state
                .workspace
                .user_account
                .call(state.workspace.polymer_contract.id(), &payload.method)
                .args_json(params.clone())
                .max_gas();

            // Add deposit for settle method
            if payload.method == "settle" {
                call = call.deposit(near_sdk::NearToken::from_yoctonear(1));
            }

            let status: near_workspaces::operations::TransactionStatus =
                call.transact_async().await?;

            // Sleep to allow async processing; necessary for promise to resolve
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;

            // Handle MPC signature response for settle method
            if payload.method == "settle" {
                if let Some(mpc) = &state.workspace.mpc {
                    handle_settle_mpc_signature(
                        mpc,
                        &params,
                        &state.config.polymer.settlement_path,
                        state.workspace.polymer_contract.id(),
                    )
                    .await;
                }
            }

            // Await the status future (!Send future)
            status.await
        }))
    })
    .await
    .expect("spawn_blocking failed");

    exe_result_to_response(result)
}

async fn call_polymer_async_status_handler(
    State(state): State<AppState>,
    Json(payload): Json<CallRequest>,
) -> impl IntoResponse {
    // Parse params as JSON object
    let params = if payload.params.is_null() {
        serde_json::json!({})
    } else {
        payload.params
    };

    println!(
        "call_polymer_async_status {method}: {params}",
        method = payload.method,
        params = serde_json::to_string(&params).unwrap()
    );

    // Use spawn_blocking to handle !Send future from transact_async
    let result: Result<
        near_workspaces::operations::TransactionStatus,
        near_workspaces::error::Error,
    > = tokio::task::spawn_blocking(move || {
        // Create a new runtime for the blocking task
        let rt = tokio::runtime::Handle::current();
        let local = tokio::task::LocalSet::new();

        rt.block_on(local.run_until(async move {
            // Call the polymer contract method using transact_async
            let mut call = state
                .workspace
                .user_account
                .call(state.workspace.polymer_contract.id(), &payload.method)
                .args_json(params.clone())
                .max_gas();

            // Add deposit for settle method
            if payload.method == "settle" {
                call = call.deposit(near_sdk::NearToken::from_yoctonear(1));
            }

            // Only await once - get the transaction status
            // Note: This endpoint returns immediately without MPC handling.
            // Use /call-polymer/async for automatic MPC signature submission.
            call.transact_async().await
        }))
    })
    .await
    .expect("spawn_blocking failed");

    match result {
        Ok(status) => {
            let tx_hash = format!("{}", status.hash());
            Json(AsyncStatusResponse {
                sender_id: status.sender_id().to_string(),
                transaction_hash: tx_hash,
            })
        }
        Err(e) => {
            // Return error with empty hash
            Json(AsyncStatusResponse {
                sender_id: "".to_string(),
                transaction_hash: format!("error: {}", e),
            })
        }
    }
}

async fn tx_result_handler(
    State(state): State<AppState>,
    Json(payload): Json<TxResultRequest>,
) -> impl IntoResponse {
    println!(
        "tx_result: sender_id={}, tx_hash={}",
        payload.sender_id, payload.transaction_hash
    );
    // NEAR dev sandbox doesn't provide a client to query transaction result,
    // but a live network does.
    (
        StatusCode::NOT_IMPLEMENTED,
        Json(serde_json::json!({
            "error": "Transaction lookup not implemented for sandbox mode. Use /call-polymer/async endpoint which waits for completion."
        })),
    )
}

// Handle MPC signature submission for settle method
async fn handle_settle_mpc_signature(
    mpc: &MPCTestContext,
    params: &serde_json::Value,
    settlement_path: &str,
    polymer_contract_id: &near_sdk::AccountId,
) {
    use alloy_primitives::Bytes;
    use polymer_near::tx_proof::EVMTxProofArgs;

    // Extract tx_value from proof
    if let Some(proof_vec) = params.get("proof").and_then(|p| p.as_array()) {
        let proof_bytes: Vec<u8> = proof_vec
            .iter()
            .filter_map(|v| v.as_u64().map(|n| n as u8))
            .collect();
        let proof = Bytes::from(proof_bytes);

        if let Ok(args) = EVMTxProofArgs::try_from(proof) {
            // Create signature request and response
            if let Ok((sign_request, sign_response)) =
                mpc.create_signature_for_settle(polymer_contract_id, args.tx_value, settlement_path)
            {
                println!("Submitting MPC signature response for settle...");
                // Submit signature response to MPC contract
                let _ = mpc
                    .submit_signature_response(&sign_request, &sign_response)
                    .await;
            }
        }
    }
}

async fn escrow_evm_handler(
    State(state): State<AppState>,
) -> Result<Json<EscrowEvmResponse>, (StatusCode, String)> {
    // Get the derived Ethereum address using the settlement path
    let result = state
        .workspace
        .mpc()
        .derive_eth_address(
            &state.config.polymer.settlement_path,
            state.workspace.polymer_contract.id(),
        )
        .await;

    match result {
        Ok(eth_address) => {
            let address_hex = format!("0x{}", hex::encode(eth_address));
            Ok(Json(EscrowEvmResponse {
                evm_address: address_hex,
            }))
        }
        Err(e) => Err((StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    }
}

async fn initialize_workspace(config: &Config) -> anyhow::Result<Workspace> {
    use near_sdk::NearToken;

    // Get contract WASM files
    let contract_wasm = near_workspaces::compile_project("./").await?;
    let mpc_contract_wasm = std::fs::read("../mpc/target/near/mpc_contract/mpc_contract.wasm")?;

    // Create sandbox
    let sandbox = near_workspaces::sandbox().await?;
    let root = sandbox.root_account()?;

    // Create deterministic accounts as subaccounts of root
    let user_account = root
        .create_subaccount(&config.accounts.user)
        .initial_balance(NearToken::from_near(10000))
        .transact()
        .await?
        .into_result()?;

    let mpc_account = root
        .create_subaccount(&config.accounts.mpc)
        .initial_balance(NearToken::from_near(10000))
        .transact()
        .await?
        .into_result()?;

    println!("Created user account: {}", user_account.id());
    println!("Created mpc account: {}", mpc_account.id());

    // Deploy MPC contract to the mpc account
    let mpc_contract = mpc_account
        .deploy(&mpc_contract_wasm)
        .await?
        .into_result()?;

    // Create polymer subaccount and deploy contract
    let polymer_account = user_account
        .create_subaccount(&config.accounts.polymer)
        .initial_balance(NearToken::from_near(10))
        .transact()
        .await?
        .into_result()?;

    let polymer_contract = polymer_account
        .deploy(&contract_wasm)
        .await?
        .into_result()?;

    println!("Deployed polymer contract: {}", polymer_contract.id());
    println!("Deployed mpc contract: {}", mpc_contract.id());

    // Parse secret scalar from hex
    let secret_scalar_hex = config.mpc.secret_scalar.trim_start_matches("0x");
    let secret_scalar_bytes =
        hex::decode(secret_scalar_hex).expect("Invalid secret_scalar hex in config");
    let mut scalar_array = [0u8; 32];
    scalar_array.copy_from_slice(&secret_scalar_bytes);
    let secret_scalar =
        k256::Scalar::from_repr(scalar_array.into()).expect("Invalid secret scalar value");

    // Setup MPC with deterministic parameters
    let mpc = setup_mpc_for_testing_with_params(
        &sandbox,
        &mpc_contract,
        Some(secret_scalar),
        config.mpc.participant_count,
        config.mpc.threshold,
    )
    .await?;

    println!(
        "MPC contract initialized with {} participants",
        config.mpc.participant_count
    );

    // Initialize polymer contract
    let signer_addr_hex = config.polymer.signer_addr.trim_start_matches("0x");
    let signer_addr_bytes =
        hex::decode(signer_addr_hex).expect("Invalid signer_addr hex in config");
    let mut signer_addr = [0u8; 20];
    signer_addr.copy_from_slice(&signer_addr_bytes);

    user_account
        .call(polymer_contract.id(), "new")
        .args_json(serde_json::json!({
            "signer_addr": signer_addr,
            "signer_chain_id": config.polymer.signer_chain_id,
            "mpc_account": mpc.mpc_contract.id()
        }))
        .transact()
        .await?
        .assert_success();

    println!("Polymer contract initialized");

    Ok(Workspace {
        sandbox,
        user_account,
        mpc_account,
        polymer_contract,
        mpc: Some(mpc),
    })
}

// convert near contract execution result to axum response
fn exe_result_to_response(
    result: Result<near_workspaces::result::ExecutionFinalResult, near_workspaces::error::Error>,
) -> Json<CallResponse> {
    match result {
        Ok(result) => {
            if result.is_success() {
                Json(CallResponse {
                    success: true,
                    result: result.json::<serde_json::Value>().ok(),
                    error: None,
                })
            } else {
                Json(CallResponse {
                    success: false,
                    result: None,
                    error: Some(format!("{:#?}", result.into_result().unwrap_err())),
                })
            }
        }
        Err(e) => Json(CallResponse {
            success: false,
            result: None,
            error: Some(e.to_string()),
        }),
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // Load config
    let config_str = std::fs::read_to_string("config.yaml").expect("Failed to read config.yaml");
    let config: Config = serde_yaml::from_str(&config_str).expect("Failed to parse config.yaml");

    println!("Starting sandbox server...");
    println!(
        "Config loaded: {}:{}",
        config.server.host, config.server.port
    );

    // Initialize workspace
    let workspace = initialize_workspace(&config).await?;

    // Create application state
    let state = AppState {
        workspace: Arc::new(workspace),
        config: Arc::new(config.clone()),
    };

    // Build router
    let app = Router::new()
        .route("/info", get(info_handler))
        .route("/call-polymer/async", post(call_polymer_async_handler))
        .route(
            "/call-polymer/async-status",
            post(call_polymer_async_status_handler),
        )
        .route("/call-polymer", post(call_polymer_handler))
        .route("/call-mpc", post(call_mpc_handler))
        .route("/tx_result", post(tx_result_handler))
        .route("/escrow/evm", get(escrow_evm_handler))
        .with_state(state);

    // Bind server
    let addr = format!("{}:{}", config.server.host, config.server.port);
    let listener = tokio::net::TcpListener::bind(&addr).await?;

    println!("Server running on http://{}", addr);
    println!("Endpoints:");
    println!("  GET  /info                      - Get contract IDs");
    println!("  POST /call-polymer              - Call polymer contract (sync)");
    println!("  POST /call-polymer/async        - Call polymer contract (async, full result)");
    println!("  POST /call-polymer/async-status - Call polymer contract (async, tx hash only)");
    println!("  POST /call-mpc                  - Call MPC contract (sync)");
    println!("  POST /tx_result                 - Get transaction result by sender_id and tx_hash");
    println!("  GET  /escrow/evm                - Get derived EVM address");

    axum::serve(listener, app).await?;

    Ok(())
}
