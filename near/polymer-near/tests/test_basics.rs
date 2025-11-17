use alloy_primitives::{Bytes, U32, U64, U256};
use contract_interface::types as dtos;
use k256::elliptic_curve::{Field, PrimeField, point::DecompressPoint, sec1::ToEncodedPoint};
use mpc_contract::primitives::{
    domain::{DomainConfig, DomainId, SignatureScheme},
    key_state::{AttemptId, EpochId, KeyForDomain, Keyset},
    participants::{ParticipantInfo, Participants},
    test_utils::bogus_ed25519_near_public_key,
    thresholds::{Threshold, ThresholdParameters},
};
use near_sdk::serde_json::{self, json};
use near_sdk::{
    NearToken,
    serde::{Deserialize, Serialize},
};
use near_workspaces::{Account, Contract, Worker};
use tokio::sync::OnceCell;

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

    // Store the secret key for signing later
    let secret_scalar = scalar;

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
    // Create actual dev accounts for participants
    let alice_account = ws.sandbox.dev_create_account().await?;
    let bob_account = ws.sandbox.dev_create_account().await?;
    let charlie_account = ws.sandbox.dev_create_account().await?;

    let mut participants = Participants::new();
    participants
        .insert(
            alice_account.id().clone(),
            ParticipantInfo {
                url: "127.0.0.1".into(),
                sign_pk: bogus_ed25519_near_public_key(),
            },
        )
        .unwrap();
    participants
        .insert(
            bob_account.id().clone(),
            ParticipantInfo {
                url: "127.0.0.2".into(),
                sign_pk: bogus_ed25519_near_public_key(),
            },
        )
        .unwrap();
    participants
        .insert(
            charlie_account.id().clone(),
            ParticipantInfo {
                url: "127.0.0.3".into(),
                sign_pk: bogus_ed25519_near_public_key(),
            },
        )
        .unwrap();
    let threshold_params =
        ThresholdParameters::new(participants.clone(), Threshold::new(2)).unwrap();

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

    // Give each participant a valid attestation
    use contract_interface::types::{Attestation, MockAttestation};
    for (account, (_, _, participant)) in [&alice_account, &bob_account, &charlie_account]
        .iter()
        .zip(participants.participants().iter())
    {
        let attestation = Attestation::Mock(MockAttestation::Valid);
        let sign_pk_bytes = participant.sign_pk.as_bytes();
        let mut pk_bytes = [0u8; 32];
        pk_bytes.copy_from_slice(&sign_pk_bytes[1..]);
        let tls_key = contract_interface::types::Ed25519PublicKey::from(pk_bytes);

        account
            .call(mpc_contract.id(), "submit_participant_info")
            .args_json((attestation, tls_key))
            .max_gas()
            .transact()
            .await?
            .assert_success();
    }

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

    // call polymer contract's settle method which calls mpc contract's sign method
    let status = ws
        .user_account
        .call(ws.polymer_contract.id(), "settle")
        .args_json(json!({"proof": test_data.proof.to_vec()}))
        .deposit(NearToken::from_yoctonear(1))
        .max_gas()
        .transact_async()
        .await?;

    // Sleep to allow async processing
    tokio::time::sleep(std::time::Duration::from_secs(3)).await;

    // MPC node responds to the sign request
    // Create a proper signature response for the sign request
    // The settle method uses empty path "" and payload from tx_value.to_be_bytes()
    let path = "";
    let predecessor_id = ws.polymer_contract.id();

    // Create signature request and response
    use mpc_contract::{
        crypto_shared::{SignatureResponse, derive_tweak, k256_types},
        primitives::signature::{Payload, SignatureRequest},
    };

    // Derive the key using the same path that the contract will use
    let tweak = derive_tweak(predecessor_id, path);
    let derived_scalar = secret_scalar + k256::Scalar::from_repr(tweak.as_bytes().into()).unwrap();

    // The payload should match what settle() sends: tx_value.to_be_bytes()
    // From the test data, we need to extract the tx_value
    let payload_hash: [u8; 32] = test_data.tx.value.to_be_bytes();

    let payload = Payload::from_legacy_ecdsa(payload_hash);
    let sign_request = SignatureRequest::new(DomainId(0), payload.clone(), predecessor_id, path);

    // Sign with the derived key
    // The MPC contract expects us to sign the payload_hash directly (it's already the message)
    // Use SigningKey::sign_prehash since we already have the hash
    let signing_key = k256::ecdsa::SigningKey::from_bytes(&derived_scalar.to_bytes()).unwrap();
    let (signature, recovery_id) = signing_key.sign_prehash_recoverable(&payload_hash).unwrap();

    let s = signature.s();
    let (r_bytes, _s_bytes) = signature.split_bytes();
    let big_r =
        k256::AffinePoint::decompress(&r_bytes, k256::elliptic_curve::subtle::Choice::from(0))
            .unwrap();
    let s: k256::Scalar = *s.as_ref();
    let recovery_id = recovery_id.to_byte() as u8;

    let sign_response = SignatureResponse::Secp256k1(k256_types::Signature {
        big_r: k256_types::SerializableAffinePoint {
            affine_point: big_r,
        },
        s: k256_types::SerializableScalar { scalar: s },
        recovery_id,
    });

    // Simulate MPC node calling respond
    // Use one of the attested participant accounts
    alice_account
        .call(mpc_contract.id(), "respond")
        .args_json(json!({
            "request": sign_request,
            "response": sign_response
        }))
        .max_gas()
        .transact()
        .await?
        .assert_success();

    // wait for the promise to resolve
    // this simulates relayer's call to get signed repay tx
    let status = status.await?;
    assert!(
        status.is_success(),
        "Settle failed: {:#?}",
        status.into_result().unwrap_err()
    );
    let result = status.into_result().unwrap();
    let returned_response: SignatureResponse = result.json()?;
    assert_eq!(
        returned_response, sign_response,
        "returned response does not match expected response"
    );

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
