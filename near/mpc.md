# NEAR MPC Contract Testing Guide

This guide explains how to interact with the NEAR MPC contract's methods directly, without importing MPC test modules. It focuses on the actual contract API calls and workflows you need to implement your own testing.

## Critical Concepts

### Domain
A **Domain** represents a cryptographic signature scheme in the MPC system:

```rust
pub struct DomainConfig {
    pub id: DomainId,           // Unique identifier (0, 2, 4, ...)
    pub scheme: SignatureScheme, // Secp256k1, Ed25519, or Bls12381
}
```

- Each domain has its own public/private key pair
- Domain IDs must be even numbers (0, 2, 4, 6...)
- `DomainId(0)` is the default/legacy domain

### Threshold
Minimum number of participants required for MPC operations:

```rust
pub struct ThresholdParameters {
    participants: Participants,
    threshold: Threshold,
}
```

- Example: With 5 participants, threshold of 3 means 3+ must agree
- Typically 60% of total participants: `(participants.len() * 0.6).ceil()`

### Participants
Nodes that hold key shares and perform signing:

```rust
pub struct ParticipantInfo {
    pub url: String,
    pub sign_pk: PublicKey, // Ed25519 public key for TLS
}
```

- Each participant = NEAR account with `ParticipantInfo`
- Must submit valid TEE attestations to participate

### Protocol States

1. **NotInitialized**: Before setup
2. **Running**: Normal operation, accepts signature requests
3. **Initializing**: Generating keys for new domains
4. **Resharing**: Changing participant set/threshold

## Contract Initialization Methods

### Method 1: `init` - Empty Contract
Initialize contract without any domains/keys:

```rust
contract.call("init")
    .args_json(json!({
        "parameters": {
            "participants": participants,  // Map<AccountId, ParticipantInfo>
            "threshold": threshold_value   // u64
        },
        "init_config": None,
    }))
    .transact()
    .await?;
```

State after: **Running** with empty keyset

### Method 2: `init_running` - With Existing Keys
Initialize contract with pre-generated keys:

```rust
contract.call("init_running")
    .args_json(json!({
        "domains": vec![
            {
                "id": 0,
                "scheme": "Secp256k1"  // or "Ed25519", "Bls12381"
            }
        ],
        "next_domain_id": 2,  // Next available domain ID
        "keyset": {
            "epoch_id": 5,
            "keys": vec![
                {
                    "attempt": 0,
                    "domain_id": 0,
                    "key": public_key  // PublicKey matching the scheme
                }
            ]
        },
        "parameters": {
            "participants": participants,
            "threshold": threshold_value
        },
        "init_config": None,
    }))
    .transact()
    .await?;
```

State after: **Running** with active keyset

## Core MPC Workflow: Signature Request

### Step 1: Submit Sign Request (User)

```rust
let status = user_account
    .call(contract.id(), "sign")
    .args_json(json!({
        "request": {
            "payload_v2": {
                "Ecdsa": [32_byte_hash]  // For Secp256k1
                // OR
                "Eddsa": {"bytes": [32_byte_hash]}  // For Ed25519
            },
            "path": "derivation-path",
            "domain_id": 0,  // Which domain to use
        }
    }))
    .deposit(NearToken::from_yoctonear(1))  // Minimum deposit
    .max_gas()
    .transact_async()  // Returns promise, doesn't wait
    .await?;
```

**Key points:**
- Returns immediately with a promise (async call)
- Contract creates `SignatureRequest` and stores it
- Waits for MPC node to respond via `respond()`

### Step 2: MPC Node Responds

```rust
tokio::time::sleep(Duration::from_secs(3)).await;  // Simulate processing

attested_participant.call(contract.id(), "respond")
    .args_json(json!({
        "request": {
            "domain_id": 0,
            "payload": {"Ecdsa": [32_byte_hash]},
            "predecessor_id": "user.near",
            "path": "derivation-path",
        },
        "response": {
            "Secp256k1": {
                "big_r": {/* AffinePoint */},
                "s": {/* Scalar */},
                "recovery_id": 0,
            }
            // OR for Ed25519:
            "Ed25519": {
                "signature": [64_bytes]
            }
        }
    }))
    .max_gas()
    .transact()
    .await?;
```

**Requirements:**
- Caller must be an attested participant
- `request` must match what was submitted in Step 1
- `response` signature must be valid

### Step 3: Retrieve Result

```rust
let execution = status.await?;  // Wait for promise resolution
let signature_response: SignatureResponse = execution.json()?;
```

Returns the signature if valid, or error if timeout/invalid.

## Confidential Key Derivation (BLS12-381)

For BLS12-381 domains, use CKD instead of sign:

### Submit CKD Request

```rust
let status = user_account
    .call(contract.id(), "request_app_private_key")
    .args_json(json!({
        "request": {
            "app_public_key": {/* Bls12381G1PublicKey */},
            "domain_id": 2,  // Must be Bls12381 domain
        }
    }))
    .deposit(NearToken::from_yoctonear(1))
    .max_gas()
    .transact_async()
    .await?;
```

### MPC Node Responds with CKD

```rust
attested_participant.call(contract.id(), "respond_ckd")
    .args_json(json!({
        "request": {
            "app_public_key": {/* same as request */},
            "app_id": "user.near",
            "domain_id": 2,
        },
        "response": {
            "big_y": {/* Bls12381G1PublicKey */},
            "big_c": {/* Bls12381G1PublicKey */},
        }
    }))
    .max_gas()
    .transact()
    .await?;
```

## Querying Contract State

### Get Public Key

```rust
let pk: PublicKey = contract
    .view("public_key")
    .args_json(json!({
        "domain_id": 0  // Optional, defaults to domain 0
    }))
    .await?
    .json()?;
```

### Get Derived Public Key

```rust
let derived_pk: PublicKey = contract
    .view("derived_public_key")
    .args_json(json!({
        "path": "my-derivation-path",
        "predecessor": "user.near",  // Optional
        "domain_id": 0,  // Optional
    }))
    .await?
    .json()?;
```

### Get Contract State

```rust
let state: ProtocolContractState = contract
    .call("state")
    .args_json(json!({}))
    .transact()
    .await?
    .json()?;

// Check state variant
match state {
    ProtocolContractState::Running(running) => {
        println!("Threshold: {:?}", running.parameters.threshold);
        println!("Participants: {:?}", running.parameters.participants);
        println!("Domains: {:?}", running.domains);
    }
    ProtocolContractState::Initializing(_) => { /* ... */ }
    ProtocolContractState::Resharing(_) => { /* ... */ }
    _ => {}
}
```

## Key Generation via Voting

### Step 1: Participants Vote to Add Domain

```rust
for participant in &participants {
    participant.call(contract.id(), "vote_add_domains")
        .args_json(json!({
            "domains": vec![
                {"id": 2, "scheme": "Ed25519"}
            ]
        }))
        .transact()
        .await?;
}
```

After threshold votes, contract transitions to **Initializing** state.

### Step 2: Leader Starts Key Generation

```rust
participants[0]
    .call(contract.id(), "start_keygen_instance")
    .args_json(json!({
        "key_event_id": {
            "epoch_id": 0,
            "domain_id": 2,
            "attempt_id": 0,
        }
    }))
    .transact()
    .await?;
```

### Step 3: Participants Vote on Generated Public Key

```rust
for participant in &participants {
    participant.call(contract.id(), "vote_pk")
        .args_json(json!({
            "key_event_id": {
                "epoch_id": 0,
                "domain_id": 2,
                "attempt_id": 0,
            },
            "public_key": generated_public_key
        }))
        .transact()
        .await?;
}
```

After threshold votes, contract transitions back to **Running** state.

## TEE Attestation Management

### Submit Participant Attestation

```rust
participant.call(contract.id(), "submit_participant_info")
    .args_json(json!([
        {
            "Mock": "Valid"  // For testing
            // OR for production:
            // "Intel": {/* attestation data */}
        },
        {/* Ed25519PublicKey for TLS */}
    ]))
    .max_gas()
    .transact()
    .await?;
```

### Check Participant Attestation

```rust
let attestation: Option<Attestation> = contract
    .call("get_attestation")
    .args_json(json!({
        "tls_public_key": {/* Ed25519PublicKey */}
    }))
    .max_gas()
    .transact()
    .await?
    .json()?;
```

### Get TEE Accounts

```rust
let tee_accounts: Vec<NodeId> = contract
    .call("get_tee_accounts")
    .args_json(json!({}))
    .max_gas()
    .transact()
    .await?
    .json()?;
```

## Resharing (Changing Participants/Threshold)

### Step 1: Vote for New Parameters

```rust
for participant in &current_participants {
    participant.call(contract.id(), "vote_new_parameters")
        .args_json(json!({
            "prospective_epoch_id": current_epoch_id + 1,
            "proposal": {
                "participants": new_participants,
                "threshold": new_threshold,
            }
        }))
        .transact()
        .await?;
}
```

After threshold votes, contract transitions to **Resharing** state.

### Step 2: Start Reshare Instance (for each domain)

```rust
leader.call(contract.id(), "start_reshare_instance")
    .args_json(json!({
        "key_event_id": {
            "epoch_id": new_epoch_id,
            "domain_id": 0,
            "attempt_id": 0,
        }
    }))
    .transact()
    .await?;
```

### Step 3: Vote Reshare Completed

```rust
for participant in &new_participants {
    participant.call(contract.id(), "vote_reshared")
        .args_json(json!({
            "epoch_id": new_epoch_id,
        }))
        .gas(Gas::from_tgas(15))
        .transact()
        .await?;
}
```

After threshold votes, contract returns to **Running** state with new parameters.

## Common Patterns from Tests

### Yield/Resume Pattern
```rust
// 1. Submit async request
let status = user.call(contract, "sign")
    .transact_async()
    .await?;

// 2. Wait for MPC processing
tokio::time::sleep(Duration::from_secs(3)).await;

// 3. MPC responds
participant.call(contract, "respond")
    .transact()
    .await?;

// 4. Get final result
let result = status.await?;
```

### Deposit Handling
```rust
// Contract requires minimum deposit
const MINIMUM_DEPOSIT: NearToken = NearToken::from_yoctonear(1);

// Excess deposit is refunded automatically
user.call(contract, "sign")
    .deposit(NearToken::from_near(1))  // Much more than needed
    .transact()
    .await?;

// User receives refund minus storage costs
```

### Error Cases to Test

```rust
// Timeout - no MPC response
let err = status.await.unwrap_err();
assert!(err.to_string().contains("Timeout"));

// Insufficient deposit
let err = user.call(contract, "sign")
    .deposit(NearToken::from_yoctonear(0))
    .transact()
    .await
    .unwrap_err();
assert!(err.to_string().contains("InsufficientDeposit"));

// Invalid signature
participant.call(contract, "respond")
    .args_json(json!({
        "request": valid_request,
        "response": invalid_signature,
    }))
    .transact()
    .await
    .unwrap_err();
```

## Summary: Minimal Test Workflow

```rust
// 1. Deploy and initialize contract
let contract = worker.dev_deploy(wasm).await?;
contract.call("init_running")
    .args_json(json!({
        "domains": [{"id": 0, "scheme": "Secp256k1"}],
        "next_domain_id": 2,
        "keyset": {/* ... */},
        "parameters": {/* ... */},
    }))
    .transact()
    .await?;

// 2. Submit attestations for participants
for participant in &participants {
    participant.call(contract.id(), "submit_participant_info")
        .args_json(json!([{"Mock": "Valid"}, tls_key]))
        .transact()
        .await?;
}

// 3. User requests signature
let status = user.call(contract.id(), "sign")
    .args_json(json!({"request": {/* ... */}}))
    .deposit(NearToken::from_yoctonear(1))
    .max_gas()
    .transact_async()
    .await?;

// 4. Wait and respond
tokio::time::sleep(Duration::from_secs(3)).await;
participant.call(contract.id(), "respond")
    .args_json(json!({"request": {/* ... */}, "response": {/* ... */}}))
    .transact()
    .await?;

// 5. Get result
let signature = status.await?.json::<SignatureResponse>()?;
```

All contract methods shown here are public APIs - you can call them directly without importing any test-specific modules.
