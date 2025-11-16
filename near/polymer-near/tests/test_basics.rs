use alloy_primitives::{Bytes, U32, U64, U256};
use near_sdk::serde::{Deserialize, Serialize};
use near_sdk::serde_json::{self, json};
use near_workspaces::{Account, Contract, Worker};
use tokio::sync::OnceCell;
use mpc_contract::primitives::{
    test_utils::bogus_ed25519_near_public_key,
    domain::{DomainConfig, DomainId, SignatureScheme},
    key_state::{AttemptId, EpochId, KeyForDomain, Keyset},
    thresholds::{Threshold, ThresholdParameters},
    participants::{ParticipantInfo, Participants},
};
use contract_interface::types as dtos;
use k256::elliptic_curve::{Field, sec1::ToEncodedPoint};

static CONTRACT_WASM: OnceCell<Vec<u8>> = OnceCell::const_new();
static MPC_CONTRACT_WASM: OnceCell<Vec<u8>> = OnceCell::const_new();

async fn get_contract_wasm() -> &'static [u8] {
    CONTRACT_WASM
        .get_or_init(|| async {
            near_workspaces::compile_project("./")
                .await
                .expect("Failed to compile contract")
        })
        .await
        .as_slice()
}

async fn get_mpc_contract_wasm() -> &'static [u8] {
    MPC_CONTRACT_WASM
        .get_or_init(|| async {
            std::fs::read("../mpc/target/near/mpc_contract/mpc_contract.wasm")
                .expect("Failed to read mpc contract wasm")
        })
        .await
        .as_slice()
}
struct Workspace {
    #[allow(dead_code)]
    sandbox: Worker<near_workspaces::network::Sandbox>,
    user_account: Account,
    mpc_account: Account,
    polymer_contract: Contract,
    mpc_contract: Option<Contract>,
}

impl Workspace {
    async fn basic() -> Result<Self, Box<dyn std::error::Error>> {
        let contract_wasm = get_contract_wasm().await;
        let sandbox = near_workspaces::sandbox().await?;

        let user_account = sandbox.dev_create_account().await?;
        let mpc_account = sandbox.dev_create_account().await?;
        let polymer_contract = user_account.deploy(contract_wasm).await?.unwrap();

        Ok(Self {
            sandbox,
            user_account,
            mpc_account,
            polymer_contract,
            mpc_contract: None,
        })
    }

    async fn with_mpc() -> Result<Self, Box<dyn std::error::Error>> {
        let contract_wasm = get_contract_wasm().await;
        let sandbox = near_workspaces::sandbox().await?;

        let user_account = sandbox.dev_create_account().await?;
        let mpc_account = sandbox.dev_create_account().await?;
        println!("created mpc account");

        let mpc_contract_wasm = get_mpc_contract_wasm().await;
        let mpc_contract = sandbox.dev_deploy(mpc_contract_wasm).await?;
        println!("deployed mpc contract");
        let polymer_contract = user_account.deploy(contract_wasm).await?.unwrap();

        Ok(Self {
            sandbox,
            user_account,
            mpc_account,
            polymer_contract,
            mpc_contract: Some(mpc_contract),
        })
    }
}

trait ExecutionFinalResultExt {
    fn assert_success(&self);
    fn assert_failure(&self);
}

impl ExecutionFinalResultExt for near_workspaces::result::ExecutionFinalResult {
    fn assert_success(&self) {
        assert!(
            self.is_success(),
            "{:#?}",
            self.clone().into_result().unwrap_err()
        );
    }
    fn assert_failure(&self) {
        assert!(
            self.is_failure(),
            "{:#?}",
            self.clone().into_result().unwrap_err()
        );
    }
}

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
    ws.user_account
        .call(ws.polymer_contract.id(), "validate_evm_tx_proof")
        .args_json(json!({"proof": test_data.proof.to_vec()}))
        .max_gas()
        .transact()
        .await?
        .assert_success();

    Ok(())
}

#[tokio::test]
async fn test_settle() -> Result<(), Box<dyn std::error::Error>> {
    let ws = Workspace::with_mpc().await?;
    let mpc_contract = ws.mpc_contract.as_ref().unwrap();

    // Generate a dummy Secp256k1 key for the MPC
    let scalar = k256::Scalar::random(&mut rand::thread_rng());
    let public_key_point = k256::ProjectivePoint::GENERATOR * scalar;
    let public_key = k256::PublicKey::from_affine(public_key_point.to_affine()).unwrap();
    let encoded = public_key.to_encoded_point(false);
    let mut pk_bytes = [0u8; 64];
    pk_bytes.copy_from_slice(&encoded.as_bytes()[1..]);
    let pk = dtos::PublicKey::Secp256k1(dtos::Secp256k1PublicKey::from(pk_bytes));

    // Setup domain and keyset
    let domain = DomainConfig {
        id: DomainId(0),
        scheme: SignatureScheme::Secp256k1,
    };
    let key_for_domain = KeyForDomain {
        attempt: AttemptId::new(),
        domain_id: DomainId(0),
        key: pk.try_into().unwrap(),
    };
    let keyset = Keyset::new(EpochId::new(0), vec![key_for_domain]);

    // Setup participants (need at least 3 with threshold 2)
    let mut participants = Participants::new();
    participants.insert(
        "alice.near".parse().unwrap(),
        ParticipantInfo {
            url: "127.0.0.1".into(),
            sign_pk: bogus_ed25519_near_public_key(),
        },
    ).unwrap();
    participants.insert(
        "bob.near".parse().unwrap(),
        ParticipantInfo {
            url: "127.0.0.2".into(),
            sign_pk: bogus_ed25519_near_public_key(),
        },
    ).unwrap();
    participants.insert(
        "charlie.near".parse().unwrap(),
        ParticipantInfo {
            url: "127.0.0.3".into(),
            sign_pk: bogus_ed25519_near_public_key(),
        },
    ).unwrap();
    let threshold_params = ThresholdParameters::new(participants, Threshold::new(2)).unwrap();

    // Initialize MPC with init_running
    mpc_contract
        .call("init_running")
        .args_json(json!({
            "domains": vec![domain],
            "next_domain_id": 2,
            "keyset": keyset,
            "parameters": threshold_params,
            "init_config": null
        }))
        .transact()
        .await?
        .assert_success();

    // load evm tx proof
    let raw_data = std::fs::read("testdata/evm-tx-proof.json")?;
    let test_data: TestTxData = serde_json::from_slice(&raw_data)?;

    ws.user_account
        .call(ws.polymer_contract.id(), "new")
        .args_json(json!({
            "signer_addr": test_data.signer_address.as_ref(),
            "signer_chain_id": 901u64,
            "mpc_account": mpc_contract.id()
        }))
        .transact()
        .await?
        .assert_success();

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
