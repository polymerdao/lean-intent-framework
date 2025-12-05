# TX Prove API & Polymer Near Prover Contract

This document describes our internal exploratory work and provides details of two main components of the Polymer proof verification system:

- **Prove API:** A JSON-RPC service for requesting and retrieving cryptographic proofs of Ethereum transactions and logs across multiple chains.
- **Near Polymer Tx Prover Contract:** A Near smart contract that validates these proofs and extracts verified EIP-1559 transaction data

**NOTE:** Our live production system is focused on EVM/SVM log proofs verified on EVM and Solana chains. See [Polymer official docs](https://docs.polymerlabs.org/docs/category/prove-api-1) for more details.

## Status

| Proof Source                    | Proof API Support     | Near Prover Support | EVM/SVM Prover | Status        |
| ------------------------------- | --------------------- | ------------------- | -------------- | ------------- |
| **EVM Log <br/>Solana Log**     | ✅ Live               | N/A                 | ✅ Live        | ✅ Live       |
| **EVM Tx <br/>(Ethereum, L2s)** | ✅ Implemented        | ✅ Implemented      | ❌ Not started | **Live Soon** |
| **Solana Tx**                   | 🚧 Partial (API only) | ❌ Not started      | ❌ Not started | Future        |
| **Bitcoin Tx**                  | ❌ Not started        | ❌ Not started      | ❌ Not started | Future        |
| **Cosmos Tx**                   | ❌ Not started        | ❌ Not started      | ❌ Not started | Future        |
| **Aptos/Sui Tx**                | ❌ Not started        | ❌ Not started      | ❌ Not started | Future        |

# Prove API - Transaction and Log Proof Endpoints

## Overview

The Polymer Prove API provides methods to request and query proofs for Ethereum transactions and logs. All methods use JSON-RPC 2.0 format and require authorization headers.

**Endpoint:** `https://api.polymer.zone/v1/`

**Protocol:** JSON-RPC 2.0 over HTTP POST

**Required Headers:**

- `Authorization`: Bearer token
- `Content-Type`: application/json
- `Accept`: application/json

## Methods

### 1. Request Transaction/Log Proof

Request a proof for a specific Ethereum transaction or log event. The API supports two types of proof requests:

### 1a. Transaction Proof Request

Request a proof for a specific Ethereum transaction by its transaction hash.

**Method:** `proof_request`

**Request Parameters:**

| Parameter    | Type   | Required | Description                                                          |
| ------------ | ------ | -------- | -------------------------------------------------------------------- |
| `srcChainId` | int64  | Yes      | Source chain ID (e.g., 1 for Ethereum mainnet, 11155111 for Sepolia) |
| `txHash`     | string | Yes      | Transaction hash (hex string with 0x prefix)                         |

**Example Request:**

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "method": "proof_request",
  "params": [
    {
      "srcChainId": 11155111,
      "txHash": "0x1234567890abcdef1234567890abcdef1234567890abcdef1234567890abcdef"
    }
  ]
}
```

**Example Response:**

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "result": {
    "jobId": "12345"
  }
}
```

### 1b. Global Log Proof Request

Request a proof for a specific log event using the global log index (commonly used by RPC services).

**Method:** `proof_request`

**Request Parameters:**

| Parameter        | Type   | Required | Description                                                          |
| ---------------- | ------ | -------- | -------------------------------------------------------------------- |
| `srcChainId`     | int64  | Yes      | Source chain ID (e.g., 1 for Ethereum mainnet, 11155111 for Sepolia) |
| `srcBlockNumber` | uint64 | Yes      | Block number containing the log                                      |
| `globalLogIndex` | uint32 | Yes      | Global log index within the block                                    |

**Example Request:**

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "method": "proof_request",
  "params": [
    {
      "srcChainId": 11155420,
      "srcBlockNumber": 26421705,
      "globalLogIndex": 15
    }
  ]
}
```

**Example Response:**

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "result": {
    "jobId": "67890"
  }
}
```

### 2. Query Proof Status

Query the status of a previously requested proof using the job ID returned from the proof request. This method works the same way for all proof types (transaction proofs, log proofs, etc.).

**Method:** `proof_query`

**Request Parameters:**

| Parameter | Type   | Required | Description                            |
| --------- | ------ | -------- | -------------------------------------- |
| `jobId`   | string | Yes      | Job ID returned from the proof request |

**Example Request:**

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "method": "proof_query",
  "params": [
    {
      "jobId": "12345"
    }
  ]
}
```

**Response Fields:**

| Field    | Type   | Description                                                        |
| -------- | ------ | ------------------------------------------------------------------ |
| `status` | string | Proof status: `complete`, `pending`, or `error`                    |
| `proof`  | string | Base64 encoded proof data (only present when status is `complete`) |

**Example Response (Pending):**

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "result": {
    "status": "pending"
  }
}
```

**Example Response (Complete):**

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "result": {
    "status": "complete",
    "proof": "base64_encoded_proof_data_here"
  }
}
```

## Usage Example

Here's a complete example demonstrating how to request transaction and log proofs and poll for their completion using axios:

```jsx
const axios = require("axios")

const API_URL = "<https://api.polymer.zone/v1/>"
const BEARER_TOKEN = "your_bearer_token_here"

// Configure axios instance
const api = axios.create({
  baseURL: API_URL,
  headers: {
    Authorization: `Bearer ${BEARER_TOKEN}`,
    "Content-Type": "application/json",
    Accept: "application/json",
  },
})

// Request a transaction proof
async function requestTxProof(srcChainId, txHash) {
  const response = await api.post("", {
    jsonrpc: "2.0",
    id: 1,
    method: "proof_request",
    params: [
      {
        srcChainId: srcChainId,
        txHash: txHash,
      },
    ],
  })

  return response.data.result.jobId
}

// Request a log proof
async function requestLogProof(srcChainId, srcBlockNumber, globalLogIndex) {
  const response = await api.post("", {
    jsonrpc: "2.0",
    id: 1,
    method: "proof_request",
    params: [
      {
        srcChainId: srcChainId,
        srcBlockNumber: srcBlockNumber,
        globalLogIndex: globalLogIndex,
      },
    ],
  })

  return response.data.result.jobId
}

// Query proof status (same for all proof types)
async function queryProof(jobId) {
  const response = await api.post("", {
    jsonrpc: "2.0",
    id: 1,
    method: "proof_query",
    params: [
      {
        jobId: jobId,
      },
    ],
  })

  return response.data.result
}

// Poll for proof completion
async function waitForProof(jobId, maxAttempts = 10, delayMs = 1000) {
  for (let i = 0; i < maxAttempts; i++) {
    const result = await queryProof(jobId)

    if (result.status === "complete") {
      return result.proof
    } else if (result.status === "error") {
      throw new Error("Proof generation failed")
    }

    // Wait before next poll
    await new Promise((resolve) => setTimeout(resolve, delayMs))
  }

  throw new Error("Proof generation timed out")
}

// Example: Request a transaction proof
async function exampleTxProof() {
  try {
    const jobId = await requestTxProof(11155111, "0x1234567890abcdef1234567890abcdef1234567890abcdef1234567890abcdef")
    console.log("Transaction Proof Job ID:", jobId)

    const proof = await waitForProof(jobId)
    console.log("Transaction Proof:", proof)
  } catch (error) {
    console.error("Error:", error.message)
  }
}

// Example: Request a log proof
async function exampleLogProof() {
  try {
    const jobId = await requestLogProof(11155420, 26421705, 15)
    console.log("Log Proof Job ID:", jobId)

    const proof = await waitForProof(jobId)
    console.log("Log Proof:", proof)
  } catch (error) {
    console.error("Error:", error.message)
  }
}
```

## Error Handling

The API will return errors in the standard JSON-RPC format:

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "error": {
    "code": -32600,
    "message": "Invalid Request: srcChainId is required"
  }
}
```

## Notes

- **Transaction Proofs**: Transaction hashes must be valid 32-byte hex strings with the `0x` prefix
- **Log Proofs**: Use the global log index provided by your RPC service for the specified block
- The proof generation process may take several seconds to minutes depending on chain and network conditions, although in most cases proof generation is < 1 sec
- Job IDs are unique identifiers for tracking proof requests across all proof types
- Proofs are returned as base64-encoded data when the status is `complete`
- The `proof_query` endpoint works identically for all proof types - simply provide the job ID received from any proof request

---

# Near Polymer Tx Prover Contract

## Overview

The Near Polymer Tx Prover Contract verifies transaction proofs generated by the Polymer Prove API service. It validates the cryptographic proof and constructs EIP-1559 transaction objects from the verified data.

## Method: `validate_evm_tx_proof`

Validates an EVM transaction proof and returns the verified transaction details.

### Input Parameters

| Parameter | Type      | Description                                                            |
| --------- | --------- | ---------------------------------------------------------------------- |
| `proof`   | `Vec<u8>` | Raw bytes of the proof generated by Polymer Prove API (base64-decoded) |

### Return Value

Returns a `ValidationResult` struct containing:

| Field      | Type        | Description                                                |
| ---------- | ----------- | ---------------------------------------------------------- |
| `msg_hash` | `[u8;32]`   | The transaction message hash (keccak256 of RLP-encoded tx) |
| `tx`       | `TxEip1559` | EIP-1559 transaction object (see details below)            |

**Note:** `msg_hash` should be the payload sent to [Near MPC contract](https://docs.near.org/chain-abstraction/chain-signatures#multichain-smart-contract) for signing. See an example below.

```rust
 // Request MPC signature
let req = SignRequestArgs {
    payload_v2: Some(Payload::from_legacy_ecdsa(msg_hash.into())),
    path: "derivation_path".to_string(),
    domain_id: Some(DomainId::legacy_ecdsa_id()),
    ..Default::default()
};
log!("Signing request: {:?}", req);

let promise = env::promise_create(
    self.mpc_account.clone(), // this should be the official MPC contract
    "sign",
    serde_json::json!({"request": req})
        .to_string()
        .into_bytes()
        .as_slice(),
    NearToken::from_yoctonear(1),
    Gas::from_tgas(15),
);
```

### TxEip1559 Structure

The `TxEip1559` type is an EIP-1559 transaction with the following Near-compatible fields:

| Field                      | Type                  | Description                                        |
| -------------------------- | --------------------- | -------------------------------------------------- |
| `chain_id`                 | `u64`                 | EIP-155 chain identifier for replay protection     |
| `nonce`                    | `u64`                 | Number of transactions sent by the sender          |
| `gas_limit`                | `u64`                 | Maximum gas units allowed for execution            |
| `max_fee_per_gas`          | `u128`                | Maximum total fee per gas unit (in wei)            |
| `max_priority_fee_per_gas` | `u128`                | Maximum priority fee per gas unit (in wei)         |
| `to`                       | `Option<[u8; 20]>`    | Recipient address (None for contract creation)     |
| `value`                    | `[u8; 32]`            | Wei to transfer (U256 as 32-byte big-endian array) |
| `input`                    | `Vec<u8>`             | Transaction calldata or contract init code         |
| `access_list`              | `Vec<AccessListItem>` | EIP-2930 access list (addresses/storage keys)      |

### AccessListItem Structure

| Field          | Type            | Description                                |
| -------------- | --------------- | ------------------------------------------ |
| `address`      | `[u8; 20]`      | Account address                            |
| `storage_keys` | `Vec<[u8; 32]>` | Storage slot keys (B256 as 32-byte arrays) |

### What It Does

1. Decodes the proof bytes into `EVMTxProofArgs`
2. Verifies the proof signature against the configured signer address and chain ID
3. Constructs an EIP-1559 transaction from the verified proof data
4. Returns the transaction hash and serialized transaction object

### Usage Examples

### Near CLI

```bash
# Call validate_evm_tx_proof with a proof file
near call <contract-account-id> validate_evm_tx_proof \\
  --args '{"proof": [<proof-bytes-array>]}' \\
  --accountId <your-account-id> \\
  --gas 300000000000000

# Example with actual proof data (proof bytes must be provided as array)
near call polymer.testnet validate_evm_tx_proof \\
  --args-file proof-args.json \\
  --accountId user.testnet \\
  --gas 300000000000000

```

Where `proof-args.json` contains:

```json
{
  "proof": [10, 32, 145, 67, ...]
}

```

### TypeScript with near-api-js

```tsx
import { connect, keyStores, Contract, Account } from "near-api-js"

interface ValidationResult {
  msg_hash: string
  tx_json: string
}

interface PolymerContract extends Contract {
  validate_evm_tx_proof(args: { args: { proof: number[] }; gas: string }): Promise<ValidationResult>
}

async function validateTxProof(account: Account, contractId: string, proofBase64: string): Promise<ValidationResult> {
  const contract = new Contract(account, contractId, {
    viewMethods: [],
    changeMethods: ["validate_evm_tx_proof"],
  }) as PolymerContract

  // Decode base64 proof to bytes
  const proofBytes = Buffer.from(proofBase64, "base64")

  const result = await contract.validate_evm_tx_proof({
    args: {
      proof: Array.from(proofBytes),
    },
    gas: "300000000000000",
  })

  return result
}

// Usage
async function main() {
  const keyStore = new keyStores.UnencryptedFileSystemKeyStore("/path/to/.near-credentials")

  const config = {
    networkId: "testnet",
    keyStore: keyStore,
    nodeUrl: "<https://rpc.testnet.near.org>",
  }

  const near = await connect(config)
  const account = await near.account("user.testnet")

  // Get proof from Polymer API
  const proofBase64 = "CiCRQwxL..." // From proof_query result

  const result = await validateTxProof(account, "polymer.testnet", proofBase64)

  console.log("Message Hash:", result.msg_hash)

  // Parse the transaction JSON
  const tx = JSON.parse(result.tx_json)
  console.log("Transaction:", tx)
}
```

### Integration with Polymer Prove API

Complete workflow for getting a proof and validating it on Near:

```tsx
import axios from "axios"
import { connect, keyStores, Contract } from "near-api-js"

// Step 1: Request proof from Polymer API
async function requestAndValidateProof(srcChainId: number, txHash: string, nearAccount: any, nearContractId: string) {
  // Configure Polymer API client
  const polymerApi = axios.create({
    baseURL: "<https://api.polymer.zone/v1/>",
    headers: {
      Authorization: `Bearer ${process.env.POLYMER_API_KEY}`,
      "Content-Type": "application/json",
    },
  })

  // Request transaction proof
  const proofRequest = await polymerApi.post("", {
    jsonrpc: "2.0",
    id: 1,
    method: "proof_request",
    params: [{ srcChainId, txHash }],
  })

  const jobId = proofRequest.data.result.jobId
  console.log("Proof job ID:", jobId)

  // Poll for proof completion
  let proof: string | null = null
  for (let i = 0; i < 10; i++) {
    const queryResult = await polymerApi.post("", {
      jsonrpc: "2.0",
      id: 1,
      method: "proof_query",
      params: [{ jobId }],
    })

    if (queryResult.data.result.status === "complete") {
      proof = queryResult.data.result.proof
      break
    }

    await new Promise((resolve) => setTimeout(resolve, 1000))
  }

  if (!proof) {
    throw new Error("Proof generation timeout")
  }

  console.log("Proof received")

  // Validate proof on Near contract
  const contract = new Contract(nearAccount, nearContractId, {
    viewMethods: [],
    changeMethods: ["validate_evm_tx_proof"],
  })

  const proofBytes = Buffer.from(proof, "base64")
  const result = await (contract as any).validate_evm_tx_proof({
    args: { proof: Array.from(proofBytes) },
    gas: "300000000000000",
  })

  console.log("Validation result:", result)
  return result
}
```

### Error Handling

The contract will panic with an error message if:

- The proof bytes are invalid or corrupted
- The signature verification fails
- The signer address or chain ID doesn't match
- The transaction construction fails

Example error messages:

- `"InvalidProof"`: Proof decoding or format error
- `"InvalidSignature"`: Signature verification failed
- `"InvalidPayload"`: Failed to construct EIP-1559 transaction

---

## Integration with Near Polymer Prover Contract

There are two main approaches for integrating the Polymer Prover contract into your Near smart contract:

### Approach 1: Cross-Contract Call (Recommended for Most Cases)

Cross-contract calls allow you to keep your contract separate from the Polymer Prover contract. This is recommended when you want to use a shared, deployed instance of the prover.

**Key Points:**

- All Near cross-contract calls are asynchronous
- Requires defining a callback function to process the validation result
- The callback receives the result via `Promise` mechanism

### Example: Cross-Contract Call Integration

```rust
use near_sdk::{env, near, Promise, PromiseError, Gas, NearToken, log};

#[near(serializers=[borsh, json])]
pub struct ValidationResult {
    pub msg_hash: String,
    pub tx: TxEip1559,  // Will be tx_json: String until type change is implemented
}

#[near(serializers=[borsh, json])]
pub struct TxEip1559 {
    pub chain_id: u64,
    pub nonce: u64,
    pub gas_limit: u64,
    pub max_fee_per_gas: u128,
    pub max_priority_fee_per_gas: u128,
    pub to: Option<[u8; 20]>,
    pub value: [u8; 32],
    pub input: Vec<u8>,
    pub access_list: Vec<AccessListItem>,
}

#[near(serializers=[borsh, json])]
pub struct AccessListItem {
    pub address: [u8; 20],
    pub storage_keys: Vec<[u8; 32]>,
}

#[near(contract_state)]
pub struct MyContract {
    polymer_prover: AccountId,
}

#[near]
impl MyContract {
    /// Validate an EVM transaction proof via cross-contract call
    pub fn validate_proof(&self, proof: Vec<u8>) -> Promise {
        // Call the Polymer Prover contract
        Promise::new(self.polymer_prover.clone())
            .function_call(
                "validate_evm_tx_proof".to_string(),
                serde_json::to_vec(&serde_json::json!({
                    "proof": proof
                })).unwrap(),
                NearToken::from_yoctonear(0),  // No deposit required
                Gas::from_tgas(50),  // 50 TGas for validation
            )
            .then(
                // Callback to process the result
                Promise::new(env::current_account_id())
                    .function_call(
                        "on_proof_validated".to_string(),
                        vec![],
                        NearToken::from_yoctonear(0),
                        Gas::from_tgas(10),  // 10 TGas for callback
                    )
            )
    }

    /// Callback to handle validation result
    #[private]
    pub fn on_proof_validated(
        &mut self,
        #[callback_result] result: Result<ValidationResult, PromiseError>
    ) {
        match result {
            Ok(validation_result) => {
                log!("Proof validated successfully!");
                log!("Message hash: {}", validation_result.msg_hash);

                // Process the validated transaction
                // Note: Currently tx is tx_json: String, so you'd need to parse it
                // After the type change, you can access fields directly:
                // log!("Chain ID: {}", validation_result.tx.chain_id);
                // log!("Nonce: {}", validation_result.tx.nonce);

                // Your business logic here
                self.process_validated_transaction(validation_result);
            }
            Err(e) => {
                log!("Proof validation failed: {:?}", e);
                // Handle validation failure
            }
        }
    }

    fn process_validated_transaction(&mut self, result: ValidationResult) {
        // Implement your business logic
        // Example: Store the transaction hash, execute conditional logic, etc.
    }
}

```

### JavaScript Integration with Cross-Contract Call

```tsx
import { connect, Contract } from "near-api-js"

interface MyContract extends Contract {
  validate_proof(args: { proof: number[] }): Promise<void>
}

async function validateProofViaContract(myContractId: string, proofBase64: string) {
  const near = await connect(config)
  const account = await near.account("user.testnet")

  const contract = new Contract(account, myContractId, {
    viewMethods: [],
    changeMethods: ["validate_proof"],
  }) as MyContract

  const proofBytes = Buffer.from(proofBase64, "base64")

  // This triggers the cross-contract call
  // The result will be processed in the callback
  await contract.validate_proof({
    proof: Array.from(proofBytes),
  })

  console.log("Validation initiated, check callback for result")
}
```

### Approach 2: Embed as Dependency (For Tight Integration)

If you need synchronous access or want to avoid cross-contract call overhead, you can embed the Polymer Prover logic directly into your contract.

**Pros:**

- Synchronous execution (no callbacks needed)
- Lower gas costs (no cross-contract call overhead)
- Single transaction execution

**Cons:**

- Increases your contract size
- Need to redeploy your contract for prover updates
- Duplicates code if multiple contracts need validation

### Example: Embedded Integration

Add to your `Cargo.toml`:

```toml
[dependencies]
polymer-near = { path = "../polymer-near" }
# Or from git:
# polymer-near = { git = "<https://github.com/polymerdao/>...", branch = "main" }

```

In your contract:

```rust
use near_sdk::{near, log};
use polymer_near::tx_proof::{EVMTxProofArgs, Result};
use polymer_near::evm_tx::{UnsignedEvmTx, ValidationResult};
use alloy::primitives::Bytes;

#[near(contract_state)]
pub struct MyContract {
    signer_addr: [u8; 20],
    signer_chain_id: u64,
}

#[near]
impl MyContract {
    /// Validate proof directly (synchronous)
    #[handle_result]
    pub fn validate_proof_embedded(&self, proof: Vec<u8>) -> Result<ValidationResult> {
        // Decode and verify proof
        let args = EVMTxProofArgs::try_from(Bytes::from(proof))?;
        args.verify_tx(self.signer_chain_id, &self.signer_addr)?;

        // Construct transaction
        let evm_tx = UnsignedEvmTx::from_args(args)?;

        log!("Validated tx hash: 0x{}", hex::encode(evm_tx.msg_hash()));

        // Can immediately use the result in the same call
        let result: ValidationResult = evm_tx.into();

        // Process synchronously
        self.process_transaction(&result);

        Ok(result)
    }

    fn process_transaction(&self, result: &ValidationResult) {
        // Your business logic here
        log!("Processing tx: {}", result.msg_hash);
    }
}

```

### Comparison: Cross-Contract vs Embedded

| Aspect            | Cross-Contract Call                   | Embedded                              |
| ----------------- | ------------------------------------- | ------------------------------------- |
| **Execution**     | Asynchronous (requires callback)      | Synchronous                           |
| **Gas Cost**      | Higher (cross-contract overhead)      | Lower                                 |
| **Contract Size** | Smaller                               | Larger                                |
| **Upgradability** | Use latest prover without redeploying | Must redeploy for updates             |
| **Code Reuse**    | Shared prover instance                | Duplicated per contract               |
| **Complexity**    | Moderate (callback handling)          | Simple (direct function call)         |
| **Best For**      | Multiple contracts sharing validation | Single contract, performance-critical |

### Recommendation

- **Use Cross-Contract Call** if:
  - Multiple contracts need proof validation
  - You want to use a shared, maintained prover instance
  - Contract size is a concern
- **Use Embedded** if:
  - You need synchronous validation
  - Performance/gas optimization is critical
  - Your contract is standalone and size permits

---

# Future Work: Multi-Chain Support

Currently, the Polymer Prove API and Near Polymer Prover Contract support **EVM transaction and log proofs only**. Support for additional blockchain ecosystems is planned as future work.

## Planned Chain Support

### 1. Solana Transaction Proofs

Solana uses a different transaction model based on versioned transactions with account-based state changes.

### Proof API Request Type: `SolanaTxProofRequest`

**Method:** `proof_request`

**Request Parameters:**

| Parameter     | Type   | Required | Description                                                           |
| ------------- | ------ | -------- | --------------------------------------------------------------------- |
| `srcChainId`  | int64  | Yes      | Solana chain ID (2 for mainnet)                                       |
| `txSignature` | string | Yes      | Base58-encoded transaction signature (64 bytes)                       |
| `programId`   | string | No       | Base58-encoded program ID to filter for specific program interactions |

**Example Request:**

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "method": "proof_request",
  "params": [
    {
      "srcChainId": 2,
      "txSignature": "5VERv8NMvzbJMEkV8xnrLkEaWRtSz9CosKDYjCJjBRnbJLgp8uirBgmQpjKhoR4tjF3ZpRzrFmBV6UjKdiSZkQUW",
      "programId": "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA"
    }
  ]
}
```

### Near Prover Contract Method: `validate_solana_tx_proof`

**Input:**

- `proof: Vec<u8>` - Raw Solana transaction proof bytes

**Return Value:**

Returns a `SolanaValidationResult` struct:

| Field          | Type                | Description                                        |
| -------------- | ------------------- | -------------------------------------------------- |
| `tx_signature` | `[u8; 64]`          | Transaction signature                              |
| `tx`           | `SolanaTransaction` | Validated Solana transaction (see structure below) |

### SolanaTransaction Structure

Solana's versioned transaction format (v0) with Address Lookup Tables:

| Field        | Type            | Description                                             |
| ------------ | --------------- | ------------------------------------------------------- |
| `version`    | `u8`            | Transaction version (0 for versioned, legacy otherwise) |
| `signatures` | `Vec<[u8; 64]>` | Array of ed25519 signatures                             |
| `message`    | `SolanaMessage` | Transaction message containing instructions             |

### SolanaMessage Structure

| Field                            | Type                      | Description                                            |
| -------------------------------- | ------------------------- | ------------------------------------------------------ |
| `num_required_signatures`        | `u8`                      | Number of required signatures                          |
| `num_readonly_signed_accounts`   | `u8`                      | Number of readonly signed accounts                     |
| `num_readonly_unsigned_accounts` | `u8`                      | Number of readonly unsigned accounts                   |
| `account_keys`                   | `Vec<[u8; 32]>`           | Array of account public keys (32-byte ed25519 pubkeys) |
| `recent_blockhash`               | `[u8; 32]`                | Recent blockhash for transaction validity              |
| `instructions`                   | `Vec<SolanaInstruction>`  | Array of program instructions                          |
| `address_table_lookups`          | `Vec<AddressTableLookup>` | Address lookup tables (v0 only)                        |

### SolanaInstruction Structure

| Field              | Type      | Description                                 |
| ------------------ | --------- | ------------------------------------------- |
| `program_id_index` | `u8`      | Index into account_keys for program         |
| `accounts`         | `Vec<u8>` | Indices of accounts required by instruction |
| `data`             | `Vec<u8>` | Instruction data                            |

### 2. Bitcoin Transaction Proofs

Bitcoin uses a UTXO-based model with inputs referencing previous outputs and witness data for SegWit transactions.

### Proof API Request Type: `BtcTxProofRequest`

**Method:** `proof_request`

**Request Parameters:**

| Parameter     | Type   | Required | Description                                           |
| ------------- | ------ | -------- | ----------------------------------------------------- |
| `srcChainId`  | int64  | Yes      | Bitcoin chain ID (e.g., 0 for mainnet, 1 for testnet) |
| `txHash`      | string | Yes      | Bitcoin transaction hash (32-byte hex with 0x prefix) |
| `blockHeight` | uint64 | No       | Block height for faster proof generation              |

**Example Request:**

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "method": "proof_request",
  "params": [
    {
      "srcChainId": 0,
      "txHash": "0x1a2b3c4d5e6f7890abcdef1234567890abcdef1234567890abcdef1234567890",
      "blockHeight": 800000
    }
  ]
}
```

### Near Prover Contract Method: `validate_btc_tx_proof`

**Input:**

- `proof: Vec<u8>` - Raw Bitcoin transaction proof bytes

**Return Value:**

Returns a `BtcValidationResult` struct:

| Field     | Type             | Description                                         |
| --------- | ---------------- | --------------------------------------------------- |
| `tx_hash` | `[u8; 32]`       | Transaction hash (double SHA256)                    |
| `tx`      | `BtcTransaction` | Validated Bitcoin transaction (see structure below) |

### Btc Transaction Structure

Bitcoin transaction with SegWit support:

| Field      | Type                     | Description                                   |
| ---------- | ------------------------ | --------------------------------------------- |
| `version`  | `u32`                    | Transaction version (1 or 2)                  |
| `marker`   | `Option<u8>`             | SegWit marker (0x00 for witness transactions) |
| `flag`     | `Option<u8>`             | SegWit flag (0x01 for witness transactions)   |
| `inputs`   | `Vec<TxInput>`           | Transaction inputs (UTXOs being spent)        |
| `outputs`  | `Vec<TxOutput>`          | Transaction outputs (new UTXOs)               |
| `witness`  | `Option<Vec<TxWitness>>` | Witness data for SegWit transactions          |
| `locktime` | `u32`                    | Transaction locktime                          |

### TxInput Structure

| Field               | Type       | Description                        |
| ------------------- | ---------- | ---------------------------------- |
| `prev_tx_hash`      | `[u8; 32]` | Hash of previous transaction       |
| `prev_output_index` | `u32`      | Index of output being spent (vout) |
| `script_sig`        | `Vec<u8>`  | Unlocking script (ScriptSig)       |
| `sequence`          | `u32`      | Sequence number                    |

### TxOutput Structure

| Field           | Type      | Description                   |
| --------------- | --------- | ----------------------------- |
| `value`         | `u64`     | Output value in satoshis      |
| `script_pubkey` | `Vec<u8>` | Locking script (ScriptPubKey) |

### TxWitness Structure

| Field         | Type           | Description                                     |
| ------------- | -------------- | ----------------------------------------------- |
| `stack_items` | `Vec<Vec<u8>>` | Witness stack items (signatures, pubkeys, etc.) |

### 3. Other Planned Chains

Future support may include:

- **Cosmos SDK Chains**: IBC-enabled chains using Tendermint consensus
- **Aptos/Sui**: Move VM-based chains with different transaction models
- **Polkadot Parachains**: Substrate-based chains with extrinsic format
- **NEAR**: Native NEAR transaction proofs (for cross-NEAR-shard validation)

## Design Considerations

### Chain-Specific Challenges

1. **Solana**:
   - Ed25519 signature verification (different from ECDSA)
   - Program-specific instruction parsing
2. **Bitcoin**:
   - UTXO model requires tracking input/output relationships
   - SegWit witness data handling
   - SPV (Simplified Payment Verification) proof generation
3. **Cross-Chain Unification**:
   - Different signature schemes (ECDSA, EdDSA, Schnorr)
   - Different hash functions (Keccak256, SHA256, Blake2)
   - Different address formats (hex, base58, bech32)
   - Different state models (account-based vs UTXO)

### Near Contract Architecture

The Near Polymer Prover Contract may evolve to support multiple validation methods:

```rust
// Future contract interface
pub trait MultiChainProver {
    // Current
    fn validate_evm_tx_proof(&self, proof: Vec<u8>) -> Result<ValidationResult>;

    // Future
    fn validate_solana_tx_proof(&self, proof: Vec<u8>) -> Result<SolanaValidationResult>;
    fn validate_btc_tx_proof(&self, proof: Vec<u8>) -> Result<BtcValidationResult>;
    fn validate_cosmos_tx_proof(&self, proof: Vec<u8>) -> Result<CosmosValidationResult>;
}

```
