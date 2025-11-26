# Near Components

This directory contains NEAR Protocol contracts and infrastructure for cross-chain intent settlement using Polymer proofs and MPC signing.

## Components

### `polymer-near` — Settlement Contract

Verifies EVM transaction proofs (escrow + fill) and triggers MPC signing to release escrowed funds.

[Source](./polymer-near/src/lib.rs)

**Key Methods:**

- `new(signer_addr: [u8; 20], signer_chain_id: u64, mpc_account: AccountId)` — Initialize with:

  - `signer_addr`: EVM address of the Polymer proof signer
  - `signer_chain_id`: Chain ID for proof verification
  - `mpc_account`: NEAR account ID of the MPC contract (use `v1.signer` for mainnet)

- `settle(escrow_proof, fill_proof, order, escrow_address, solver)` — Two-proof settlement:

  - `escrow_proof: Vec<u8>` — Polymer proof of user's escrow tx on source chain
  - `fill_proof: Vec<u8>` — Polymer proof of solver's fill tx on destination chain
  - `order: StandardOrder` — The OIF order being settled
  - `escrow_address: [u8; 20]` — MPC-controlled EOA that received escrow
  - `solver: [u8; 20]` — Solver address to receive released funds

  Returns MPC-signed release transaction.

- `validate_evm_tx_proof(proof: Vec<u8>)` — Dry-run validation without triggering MPC signing.

**Validation Checks (settle):**

1. Escrow proof verified (IAVL membership + signature recovery)
2. Escrow tx recipient matches provided `escrow_address`
3. Fill proof verified (IAVL membership + signature recovery)
4. Order IDs extracted from both calldata match
5. Computed `order.order_identifier()` matches proof order ID
6. Fill tx validates against `order.outputs[0]` (chain_id, recipient, amount)

**Build/Test:**

```bash
cd polymer-near
cargo near build          # Requires cargo-near
cargo test                # Unit tests
cargo test -- --ignored   # Integration tests (requires cargo-near CLI)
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
  - `path: String` — Derivation path (e.g., "polymer-settlement")
  - `domain_id: DomainId` — Signing domain (use `DomainId::legacy_ecdsa_id()`)

- `respond(request: SignatureRequest, response: SignatureResponse)` — MPC network submits signature back to contract. Only callable by attested nodes.

- `derived_public_key(path, predecessor, domain_id)` — Get derived public key for a path/predecessor combination.

**Testing Pattern** (Settlement ↔ MPC interaction):

See `polymer-near/tests/test_basics.rs` for the full two-proof settlement test.

```rust
// 1. Generate test data with shared signer
let test_data = generate_settle_test_data(escrow_chain_id, fill_chain_id, signer_chain_id);

// 2. Initialize polymer contract
ws.user_account
    .call(ws.polymer_contract.id(), "new")
    .args_json(json!({
        "signer_addr": test_data.signer_address,
        "signer_chain_id": signer_chain_id,
        "mpc_account": mpc.mpc_contract.id()
    }))
    .transact().await?;

// 3. Call settle() with both proofs
let status = ws.user_account
    .call(ws.polymer_contract.id(), "settle")
    .args_json(json!({
        "escrow_proof": test_data.escrow_proof,
        "fill_proof": test_data.fill_proof,
        "order": test_data.order,
        "escrow_address": test_data.escrow_address,
        "solver": test_data.solver_address
    }))
    .deposit(NearToken::from_yoctonear(1))
    .transact_async().await?;

// 4. Simulate MPC response
mpc.submit_signature_response(&sign_request, &sign_response).await?;

// 5. Get signed release transaction
let result = status.await?;
let signature: SignatureResponse = result.json()?;
```

See `mpc/README.md` for architecture, reproducible builds, TEE integration.

## Settlement Flow

```
User                    Solver                  NEAR Contract              MPC Network
  |                       |                          |                          |
  |-- escrow tx --------->|                          |                          |
  |   (source chain)      |                          |                          |
  |                       |-- fill tx -------------->|                          |
  |                       |   (dest chain)           |                          |
  |                       |                          |                          |
  |                       |-- settle() ------------->|                          |
  |                       |   (escrow_proof,         |                          |
  |                       |    fill_proof,           |                          |
  |                       |    order, ...)           |                          |
  |                       |                          |                          |
  |                       |                          |-- 1. Verify escrow proof |
  |                       |                          |-- 2. Verify fill proof   |
  |                       |                          |-- 3. Match order IDs     |
  |                       |                          |-- 4. Validate fill output|
  |                       |                          |-- 5. Build release tx    |
  |                       |                          |                          |
  |                       |                          |-- sign(release_tx_hash)->|
  |                       |                          |<-- signature ------------|
  |                       |                          |                          |
  |                       |<-- signed release tx ----|                          |
  |                       |                          |                          |
  |<-- release tx --------|                          |                          |
  |   (solver broadcasts  |                          |                          |
  |    to source chain)   |                          |                          |
```

**Flow Summary:**

1. User escrows funds on source chain to MPC-controlled address
2. Solver fills order on destination chain (delivers to recipient)
3. Solver submits both proofs to NEAR `settle()` method
4. Contract validates proofs, order matching, and fill correctness
5. Contract constructs release tx and requests MPC signature
6. MPC network signs and returns signature
7. Solver broadcasts signed release tx to claim escrowed funds
