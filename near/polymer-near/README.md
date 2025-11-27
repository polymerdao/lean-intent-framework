# polymer-near

A NEAR smart contract for cross-chain intent settlement using Polymer proofs and MPC signatures.

## Overview

This contract validates cross-chain transactions using Polymer's proof system and coordinates with an MPC network to sign release transactions. It enables trustless settlement of cross-chain orders by verifying:

1. An escrow transaction on the source chain (user deposits funds)
2. A fill transaction on the destination chain (solver delivers funds to recipient)
3. The order details match between both proofs

Upon successful validation, the contract requests an MPC signature to release the escrowed funds to the solver.

## Settlement Flow

```
User                    Solver                  NEAR Contract              MPC Network
  |                       |                          |                          |
  |-- escrow tx --------->|                          |                          |
  |   (source chain)      |                          |                          |
  |                       |-- fill tx --------------->|                          |
  |                       |   (dest chain)           |                          |
  |                       |                          |                          |
  |                       |-- settle() ------------->|                          |
  |                       |   (escrow_proof,         |                          |
  |                       |    fill_proof,           |                          |
  |                       |    order,                |                          |
  |                       |    escrow_address,       |                          |
  |                       |    solver)               |                          |
  |                       |                          |-- sign request --------->|
  |                       |                          |<-- signature ------------|
  |                       |<-- signed release tx ----|                          |
  |                       |                          |                          |
  |<-- release tx --------|                          |                          |
  |   (solver broadcasts) |                          |                          |
```

## Validation Checks

The `settle()` method performs the following onchain validations:

### 1. Escrow Proof Verification
- IAVL membership proof validates the escrow tx exists in Polymer's merkle tree
- Signature recovery must match `signer_addr` configured in the contract

### 2. Escrow Address Validation
- `escrow_args.tx_to == escrow_address` - Ensures escrow was sent to the correct MPC-controlled address

### 3. Fill Proof Verification
- IAVL membership proof validates the fill tx exists in Polymer's merkle tree
- Signature recovery must match `signer_addr` configured in the contract

### 4. Order ID Extraction
- Extracts `order_id` from escrow tx calldata (`calldata[4..36]`)
- Extracts `order_id` from fill tx calldata (`calldata[4..36]`)

### 5. Order ID Matching
- `escrow_order_id == fill_order_id` - Both proofs reference the same order

### 6. Order Identifier Verification
- `order.order_identifier(escrow_chain_id, escrow_address) == escrow_order_id`
- Verifies the provided `StandardOrder` struct matches the order in the proofs

### 7. Order Expiration Check
- `current_timestamp <= order.expires` - Order has not expired
- Uses NEAR block timestamp to validate settlement is within expiry window

### 8. Input Validation
- `escrow_args.tx_value >= sum(order.inputs[].amount)` - Escrow covers order inputs
- Currently supports native ETH only (token field must be zero)

### 9. Fill Output Validation
- `order.outputs` is non-empty
- `fill_args.chain_id == order.outputs[0].chain_id` - Fill on correct chain
- `fill_args.tx_to == order.outputs[0].recipient[12..32]` - Correct recipient
- `fill_args.tx_value >= order.outputs[0].amount` - Sufficient amount delivered

### 10. Release Transaction
- Constructs an EIP-1559 transaction transferring escrowed funds to solver
- Requests MPC signature via cross-contract call
- Returns signed transaction for broadcast

## Contract Methods

### `new(signer_addr, signer_chain_id, mpc_account)`
Initialize the contract with:
- `signer_addr: [u8; 20]` - Polymer signer address for proof verification
- `signer_chain_id: u64` - Chain ID for the Polymer signer
- `mpc_account: AccountId` - NEAR account ID of the MPC contract

### `settle(escrow_proof, fill_proof, order, escrow_address, solver)`
Settle an order by validating proofs and requesting MPC signature:
- `escrow_proof: Vec<u8>` - Polymer proof of escrow transaction
- `fill_proof: Vec<u8>` - Polymer proof of fill transaction
- `order: StandardOrder` - The order being settled
- `escrow_address: [u8; 20]` - MPC-controlled EOA that received escrow
- `solver: [u8; 20]` - Solver address to receive released funds

### `validate_evm_tx_proof(proof)`
Validate a single EVM transaction proof (for testing/debugging).

## How to Build

Install [`cargo-near`](https://github.com/near/cargo-near) and run:

```bash
cargo near build
```

## How to Test

Run unit tests:
```bash
cargo test
```

Run integration tests (requires cargo-near CLI):
```bash
cargo test --test test_basics -- --ignored
```

## How to Deploy

Install [`cargo-near`](https://github.com/near/cargo-near) and run:

```bash
# Debug deployment
cargo near deploy build-non-reproducible-wasm <account-id>

# Production deployment
cargo near deploy build-reproducible-wasm <account-id>
```

## Sandbox Server

A local HTTP server for testing the full settlement flow:

```bash
cargo run --features server --bin sandbox-server
```

Endpoints:
- `GET /info` - Contract IDs and configuration
- `POST /tx/:contract_name` - Execute transaction
- `POST /tx_async/:contract_name` - Execute async transaction (handles MPC flow)
- `POST /view/:contract_name` - Call view method
- `GET /escrow/evm` - Get derived EVM escrow address

## LIF-Simplified Order Types

This contract uses a simplified version of the OIF StandardOrder and MandateOutput types. The following fields from the original OIF types are **not used** in LIF:

**MandateOutput (removed fields):**
- `oracle` - LIF uses Polymer proofs directly, no separate oracle contract
- `settler` - LIF has no OutputSettler contracts, fills are direct transfers
- `callbackData` - Would require on-chain settler, breaks lean approach
- `context` - Order types (dutch auction, exclusive) not yet supported

**Why simplified?** LIF intentionally avoids on-chain contracts on destination chains. Instead of using OutputSettler contracts, solvers fill orders via direct transfers and the fill is proven via Polymer to NEAR.

## Project Structure

```
src/
├── lib.rs              # Main contract with settle() method
├── evm_tx.rs           # EVM transaction construction and signing
├── tx_proof.rs         # Polymer proof parsing and verification
├── standard_order.rs   # Simplified OIF StandardOrder/MandateOutput types
├── mpc.rs              # MPC contract interface types
└── bin/
    └── sandbox-server.rs  # Local HTTP server for testing

tests/
├── test_basics.rs      # Integration tests
├── common.rs           # Test utilities and MPC helpers
└── generate_testdata.rs # Synthetic proof generation
```
