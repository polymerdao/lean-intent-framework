# Near Components

This directory contains NEAR Protocol contracts and infrastructure for cross-chain transaction verification and MPC signing.

## Components

### `polymer-near` — Settlement Contract

Verifies EVM transaction proofs and triggers MPC signing for cross-chain operations.

[Source](./polymer-near/src/lib.rs)

**Key Methods:**

- `new(signer_addr: [u8; 20], signer_chain_id: u64, mpc_account: AccountId)` — Initialize with:

  - `signer_addr`: EVM address of the payload-signer (proof generator)
  - `signer_chain_id`: EVM chain ID matching payload-signer configuration
  - `mpc_account`: NEAR account ID of the MPC contract (use `v1.signer` for mainnet)

- `settle(proof: Vec<u8>)` — Verifies EVM tx proof, then calls `MPC.sign()` with the tx value as payload. Returns MPC signing promise.

- `validate_evm_tx_proof(proof: Vec<u8>)` — Dry-run validation without triggering MPC signing.

**Build/Test:**

```bash
cd polymer-near
cargo near build          # Requires cargo-near
cargo test
```

**Deploy:**

```bash
cargo near deploy build-reproducible-wasm <account-id>
```

### `mpc` — NEAR Chain Signatures (MPC Network)

[MPC Contract Source](./mpc/crates/contract/src/lib.rs)

Threshold ECDSA signing infrastructure using [cait-sith](https://cronokirby.com/Posts/Some-Bits-about-Cait-Sith). Two-part system:

1. **NEAR Indexer**: Tracks shard containing `v1.signer` contract, monitors `sign()` calls, maps requests to leader nodes
2. **MPC Signing**: Background triple/presignature generation + request-driven signature generation

**Contract:** Deployed at `v1.signer` on mainnet and `v1.signer-prod.testnet` on testnet

**Key Methods:**

- `sign(SignRequestArgs)` — Request threshold ECDSA signature. Returns promise resolving to `SignatureResponse`. Args:

  - `payload_v2: Payload` — Data to sign (use `Payload::from_legacy_ecdsa()` for raw bytes)
  - `path: String` — Derivation path (empty for default)
  - `domain_id: DomainId` — Signing domain (use `DomainId::legacy_ecdsa_id()`)

- `respond(request: SignatureRequest, response: SignatureResponse)` — MPC network submits signature back to contract. Only callable by attested nodes.

**Testing Pattern** (Settlement ↔ MPC interaction):

See `mpc/crates/contract/tests/sandbox/{sign.rs,common.rs}` for full examples.

```rust
// 1. Initialize contract with signature scheme + attested nodes
let (worker, contract, mpc_nodes, sks) = init_env(&[SignatureScheme::Secp256k1]).await;
let attested_account = &mpc_nodes[0];

// 2. Create payload + pre-compute signature response (simulates MPC network)
let (payload, signature_request, signature_response) =
    create_message_payload_and_response(domain_id, caller_id, msg, path, &sks[0]).await;

// 3. Submit sign request (async promise)
let status = alice
    .call(contract.id(), "sign")
    .args_json(json!({ "request": SignRequestArgs {
        payload_v2: Some(payload),
        path: path.into(),
        domain_id: Some(domain_id),
        ..Default::default()
    }}))
    .deposit(NearToken::from_yoctonear(1))
    .transact_async()
    .await?;

// 4. Simulate MPC network responding
attested_account
    .call(contract.id(), "respond")
    .args_json(json!({
        "request": signature_request,
        "response": signature_response
    }))
    .transact()
    .await?;

// 5. Await original promise resolution
let returned_signature: SignatureResponse = status.await?.into_result()?.json()?;
```

**Key Testing Utilities:**

- `init_env()`: Sets up sandbox, deploys contract, initializes domains/keys, provisions attested nodes
- `create_message_payload_and_response()`: Generates deterministic signatures matching expected MPC output
- `sign_and_validate()`: Orchestrates full request/respond cycle with validation

Trade-off: Tests use pre-computed signatures vs. actual threshold protocol. Validates contract logic, not crypto.

See `mpc/README.md` for architecture, reproducible builds, TEE integration.

## Flow

1. EVM tx is generated on source chain with signed state root
2. Proof bytes (containing tx + state root + signature) submitted to `polymer-near.settle()`
3. Settlement contract verifies proof against configured signer address/chain
4. On success, calls `mpc.sign()` with tx value as payload
5. MPC network generates threshold signature and returns to caller
