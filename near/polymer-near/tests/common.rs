use alloy::primitives::{Address, Bytes, U32, U64, U256};
use contract_interface::types as dtos;
use k256::elliptic_curve::{Field, PrimeField, point::DecompressPoint, sec1::ToEncodedPoint};
use mpc_contract::{
    crypto_shared::{SignatureResponse, derive_tweak, k256_types},
    primitives::{
        domain::{DomainConfig, DomainId, SignatureScheme},
        key_state::{AttemptId, EpochId, KeyForDomain, Keyset},
        participants::{ParticipantInfo, Participants},
        signature::{Payload, SignatureRequest, YieldIndex},
        test_utils::bogus_ed25519_near_public_key,
        thresholds::{Threshold, ThresholdParameters},
    },
};
use near_sdk::{
    AccountId, log,
    serde::{Deserialize, Serialize},
    serde_json::{self, json},
};
use near_workspaces::{Account, Contract, Worker, network::Sandbox, result::ExecutionFinalResult};
use polymer_near::evm_tx::EvmTxSig;
use sha3::{Digest, Keccak256};
use tokio::sync::OnceCell;

/// Extension trait for ExecutionFinalResult to add assertion helpers
pub trait ExecutionFinalResultExt {
    fn assert_success(&self);
    fn assert_failure(&self);
}

impl ExecutionFinalResultExt for ExecutionFinalResult {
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

// Static storage for compiled contract WASM files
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

/// Test data structures for EVM transaction proofs
#[derive(Debug, Serialize, Deserialize)]
pub struct TestTxData {
    pub tx_hash: Bytes,
    pub tx: Tx,
    pub proof: Bytes,
    pub signer_address: Bytes,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Tx {
    pub from: Bytes,
    pub to: Bytes,
    pub value: U256,
    pub input: Bytes,
    pub nonce: U64,
    pub tx_index: U32,
}

impl TestTxData {
    /// Load test data from a JSON file
    pub fn load_from_file(path: &str) -> anyhow::Result<Self> {
        let raw_data = std::fs::read(path)?;
        Ok(serde_json::from_slice(&raw_data)?)
    }
}

/// Test workspace containing all necessary contracts and accounts
pub struct Workspace {
    #[allow(dead_code)]
    pub sandbox: Worker<Sandbox>,
    pub user_account: Account,
    pub mpc_account: Account,
    pub polymer_contract: Contract,
    pub mpc: Option<MPCTestContext>,
}

impl Workspace {
    /// Create a basic workspace without MPC
    pub async fn basic() -> anyhow::Result<Self> {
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
            mpc: None,
        })
    }

    /// Create a workspace with MPC contract initialized
    pub async fn with_mpc() -> anyhow::Result<Self> {
        let contract_wasm = get_contract_wasm().await;
        let sandbox = near_workspaces::sandbox().await?;

        let user_account = sandbox.dev_create_account().await?;
        let mpc_account = sandbox.dev_create_account().await?;
        println!("created mpc account");

        let mpc_contract_wasm = get_mpc_contract_wasm().await;
        let mpc_contract = sandbox.dev_deploy(mpc_contract_wasm).await?;
        println!("deployed mpc contract");

        let polymer_contract = user_account.deploy(contract_wasm).await?.unwrap();

        // Setup MPC with participants, domain, and attestations
        let mpc = setup_mpc_for_testing(&sandbox, &mpc_contract).await?;

        Ok(Self {
            sandbox,
            user_account,
            mpc_account,
            polymer_contract,
            mpc: Some(mpc),
        })
    }

    /// Get the MPC context (panics if not initialized)
    pub fn mpc(&self) -> &MPCTestContext {
        self.mpc
            .as_ref()
            .expect("MPC not initialized. Use Workspace::with_mpc()")
    }
}

/// MPC test context containing all necessary state for MPC testing
pub struct MPCTestContext {
    /// Secret scalar for signing (simulates MPC node's secret share)
    pub secret_scalar: k256::Scalar,
    /// Participant accounts (dev accounts created for testing)
    pub accounts: Vec<Account>,
    /// Reference to the MPC contract
    pub mpc_contract: Contract,
}

impl MPCTestContext {
    /// Get the derived Ethereum address for a given path and predecessor
    pub async fn derive_eth_address(
        &self,
        path: &str,
        predecessor_id: &AccountId,
    ) -> anyhow::Result<[u8; 20]> {
        let derived_pk_result = self
            .mpc_contract
            .view("derived_public_key")
            .args_json(json!({
                "path": path,
                "predecessor": predecessor_id,
                "domain_id": null
            }))
            .await?;
        let derived_pk: dtos::PublicKey = derived_pk_result.json()?;

        let eth_address = pub_key_to_eth_address(&derived_pk)?;
        Ok(eth_address)
    }

    /// Create a signature for a given payload, path, and predecessor
    pub fn create_signature(
        &self,
        payload_hash: [u8; 32],
        path: &str,
        predecessor_id: &AccountId,
        domain_id: DomainId,
    ) -> anyhow::Result<(SignatureRequest, SignatureResponse)> {
        // Derive the key using the same path that the contract will use
        let tweak = derive_tweak(predecessor_id, path);
        let derived_scalar =
            self.secret_scalar + k256::Scalar::from_repr(tweak.as_bytes().into()).unwrap();

        let payload = Payload::from_legacy_ecdsa(payload_hash);
        let sign_request = SignatureRequest::new(domain_id, payload.clone(), predecessor_id, path);

        // Sign with the derived key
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

        Ok((sign_request, sign_response))
    }

    /// Submit a signature response to the MPC contract (simulating MPC node response)
    /// Uses the first participant account by default
    pub async fn submit_signature_response(
        &self,
        sign_request: &SignatureRequest,
        sign_response: &SignatureResponse,
    ) -> anyhow::Result<()> {
        self.accounts[0]
            .call(self.mpc_contract.id(), "respond")
            .args_json(json!({
                "request": sign_request,
                "response": sign_response
            }))
            .max_gas()
            .transact()
            .await?
            .assert_success();
        Ok(())
    }

    /// Create signature for settlement (convenience method for settle flow)
    pub fn create_signature_for_settle(
        &self,
        polymer_contract_id: &AccountId,
        msg_hash: [u8; 32],
        path: &str,
    ) -> anyhow::Result<(SignatureRequest, SignatureResponse)> {
        self.create_signature(msg_hash, path, polymer_contract_id, DomainId(0))
    }

    /// Recover Ethereum address from a signature and payload hash
    pub fn recover_eth_address(
        &self,
        signature_response: &SignatureResponse,
        payload_hash: &[u8; 32],
    ) -> anyhow::Result<[u8; 20]> {
        recover_eth_address_from_signature(signature_response, payload_hash)
    }

    /// Verify that two Ethereum addresses match
    pub fn verify_addresses_match(
        &self,
        expected: &[u8; 20],
        recovered: &[u8; 20],
    ) -> anyhow::Result<()> {
        assert_eq!(
            Address::from_slice(expected),
            Address::from_slice(recovered)
        );
        Ok(())
    }

    pub async fn get_pending_request(
        &self,
        request: &SignatureRequest,
    ) -> anyhow::Result<Option<YieldIndex>> {
        let pending_requests = self
            .mpc_contract
            .view("get_pending_request")
            .args_json(json!({"request": request}))
            .await?;
        let result = pending_requests.json::<Option<YieldIndex>>()?;
        Ok(result)
    }
}

/// Generate a random Secp256k1 keypair for testing
pub fn generate_secp256k1_keypair() -> (dtos::PublicKey, k256::Scalar) {
    let scalar = k256::Scalar::random(&mut rand::thread_rng());
    generate_secp256k1_keypair_from_scalar(scalar)
}

/// Generate a Secp256k1 keypair from a deterministic scalar
pub fn generate_secp256k1_keypair_from_scalar(
    scalar: k256::Scalar,
) -> (dtos::PublicKey, k256::Scalar) {
    let public_key_point = k256::ProjectivePoint::GENERATOR * scalar;
    let public_key = k256::PublicKey::from_affine(public_key_point.to_affine()).unwrap();
    let encoded = public_key.to_encoded_point(false);
    let mut pk_bytes = [0u8; 64];
    pk_bytes.copy_from_slice(&encoded.as_bytes()[1..]);
    let pk = dtos::PublicKey::Secp256k1(dtos::Secp256k1PublicKey::from(pk_bytes));

    (pk, scalar)
}

/// Create MPC participant accounts and participant info
pub async fn create_mpc_participants(
    sandbox: &Worker<Sandbox>,
    count: usize,
) -> anyhow::Result<(Vec<Account>, Participants)> {
    let mut accounts = Vec::with_capacity(count);
    for _ in 0..count {
        let account = sandbox.dev_create_account().await?;
        accounts.push(account);
    }

    let mut participants = Participants::new();
    for (i, account) in accounts.iter().enumerate() {
        participants
            .insert(
                account.id().clone(),
                ParticipantInfo {
                    url: format!("127.0.0.{}", i + 1),
                    sign_pk: bogus_ed25519_near_public_key(),
                },
            )
            .unwrap();
    }

    Ok((accounts, participants))
}

/// Submit attestations for all participants
pub async fn submit_attestations(
    accounts: &[Account],
    participants: &Participants,
    mpc_contract: &Contract,
) -> anyhow::Result<()> {
    use contract_interface::types::{Attestation, MockAttestation};

    for (account, (_, _, participant)) in accounts.iter().zip(participants.participants().iter()) {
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

    Ok(())
}

/// Setup MPC contract with domain, keyset, threshold parameters, and attestations
pub async fn setup_mpc_for_testing(
    sandbox: &Worker<Sandbox>,
    mpc_contract: &Contract,
) -> anyhow::Result<MPCTestContext> {
    setup_mpc_for_testing_with_params(sandbox, mpc_contract, None, 3, 2).await
}

/// Setup MPC contract with custom parameters for deterministic testing
pub async fn setup_mpc_for_testing_with_params(
    sandbox: &Worker<Sandbox>,
    mpc_contract: &Contract,
    secret_scalar: Option<k256::Scalar>,
    participant_count: usize,
    threshold: u32,
) -> anyhow::Result<MPCTestContext> {
    // Generate keypair (random or deterministic)
    let (public_key, secret_scalar) = match secret_scalar {
        Some(scalar) => generate_secp256k1_keypair_from_scalar(scalar),
        None => generate_secp256k1_keypair(),
    };

    // Setup domain and keyset
    let domain = DomainConfig {
        id: DomainId(0),
        scheme: SignatureScheme::Secp256k1,
    };
    let key_for_domain = KeyForDomain {
        attempt: AttemptId::new(),
        domain_id: DomainId(0),
        key: public_key.try_into().unwrap(),
    };
    let keyset = Keyset::new(EpochId::new(0), vec![key_for_domain]);

    // Create participants
    let (accounts, participants) = create_mpc_participants(sandbox, participant_count).await?;
    let threshold_params =
        ThresholdParameters::new(participants.clone(), Threshold::new(threshold as u64)).unwrap();

    // Initialize MPC contract with init_running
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

    // Submit attestations for all participants
    submit_attestations(&accounts, &participants, mpc_contract).await?;

    Ok(MPCTestContext {
        secret_scalar,
        accounts,
        mpc_contract: mpc_contract.clone(),
    })
}

/// Convert a Secp256k1 public key to an Ethereum address
pub fn pub_key_to_eth_address(public_key: &dtos::PublicKey) -> anyhow::Result<[u8; 20]> {
    match public_key {
        dtos::PublicKey::Secp256k1(pk) => {
            // Ethereum address is the last 20 bytes of keccak256(uncompressed_public_key)
            let mut hasher = Keccak256::new();
            hasher.update(&pk.0);
            let hash = hasher.finalize();
            let mut addr = [0u8; 20];
            addr.copy_from_slice(&hash[12..]);
            Ok(addr)
        }
        _ => anyhow::bail!("Expected Secp256k1 public key"),
    }
}

/// Recover Ethereum address from a signature and payload hash using alloy and k256
pub fn recover_eth_address_from_signature(
    signature_response: &SignatureResponse,
    payload_hash: &[u8; 32],
) -> anyhow::Result<[u8; 20]> {
    match signature_response {
        SignatureResponse::Secp256k1(sig) => {
            use alloy::primitives::Address;
            use k256::ecdsa::{RecoveryId, Signature as K256Signature, VerifyingKey};

            // Extract r and s components from MPC signature
            let r_bytes = sig.big_r.affine_point.to_encoded_point(true);
            let s_bytes = sig.s.scalar.to_bytes();

            // Build compact signature (64 bytes: r || s)
            let mut compact_sig = [0u8; 64];
            compact_sig[..32].copy_from_slice(&r_bytes.as_bytes()[1..33]);
            compact_sig[32..].copy_from_slice(&s_bytes);

            // Create k256 signature and recovery ID
            let k256_sig = K256Signature::from_bytes(&compact_sig.into())?;
            let recovery_id = RecoveryId::from_byte(sig.recovery_id)
                .ok_or_else(|| anyhow::anyhow!("Invalid recovery_id: {}", sig.recovery_id))?;

            // Recover the public key
            let verifying_key =
                VerifyingKey::recover_from_prehash(payload_hash, &k256_sig, recovery_id)?;

            // Convert public key to Ethereum address using alloy
            let public_key_uncompressed = verifying_key.to_encoded_point(false);
            let public_key_bytes = &public_key_uncompressed.as_bytes()[1..]; // Skip 0x04 prefix

            // Use alloy's Address::from_raw_public_key for cleaner conversion
            let address = Address::from_raw_public_key(public_key_bytes);

            Ok(address.into())
        }
        _ => anyhow::bail!("Expected Secp256k1 signature"),
    }
}

/// Convert a MPC signature response to an EVM transaction signature
/// Must be Secp256k1 signature response; or error out
pub fn evm_sig_from_mpc_response(signature: SignatureResponse) -> anyhow::Result<EvmTxSig> {
    match signature {
        SignatureResponse::Secp256k1(sig) => {
            let r_bytes = sig.big_r.affine_point.to_encoded_point(true);
            let s_bytes = sig.s.scalar.to_bytes();
            let r = U256::from_be_slice(&r_bytes.as_bytes()[1..33]);
            let s = U256::from_be_slice(&s_bytes);
            let v = sig.recovery_id;
            Ok(EvmTxSig { r, s, v })
        }
        _ => anyhow::bail!("Expected Secp256k1 signature"),
    }
}
