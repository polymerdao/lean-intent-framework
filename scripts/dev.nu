use std/log
use std/assert 

use ./db_service.nu 
use ./db.nu 
use ./utils.nu 

export def main [] {
    utils show-mod-help dev "Local Development Commands"
}

# root dir of the project
const root_dir = path self "../"

export const PayloadSignerConfig = {
    port: 8000,
    url: "http://localhost:8000",
    # This is a dummy private key derived from default junk mnemonic
    attestor_key: "59c6995e998f97a5a0044966f0945389dc9e86dae88c7a8412f4603b6b78690d"
}

export const ProofApiConfig = {
    port: 8080,
    url: "http://localhost:8080",
}

# Start evm stack including chains, proof-api, payload-signer, and relayer
export def "evm start" [
    --preserve-db(-p) # do not reset the db, ie. previous proof jobs are preserved
] {
    log info "Starting evm stack..."
    if not $preserve_db {
        db_service restart
        db create-db --force
    }
    let routines = utils chain-routines ...[
        (routine-start-evm-chains)
        ({start-proof-api} | utils make-routine "proof-api")
        ({evm start-payload-signer} | utils make-routine "payload-signer")
        ({evm start-relayer} | utils make-routine "relayer")
    ]
    do $routines {
        check-proof-api-ready
        check-payload-signer-ready
        log info "Press Ctrl+D to stop evm stack"
        cat 
    }
}

# Test evm stack
export def "evm test" [] {
    # success evm log cases 
    log info "Testing evm stack..."
    let block = random int 1..50
    evm submit-and-validate-proof 902 $block 0
    log info "✅ Success cases passed"

    # failure evm log cases 
    let bignum = 999999 + (random int 1..10000)
    evm test-failure-proof "request log block number too large" 902 $bignum 0
    evm test-failure-proof "invalid global log index" 902 $block $bignum
    log info "✅ Failure cases passed"
}

# Test evm tx proof and save test data for Near contract testing
export def "evm test-evm-tx" [tx_hash?: string] {
    let test_chain_id = 902
    # find tx from deploy results
    let deploy_results = open ($root_dir | path join $"evm_contracts/broadcast/deploy.s.sol/($test_chain_id)/run-latest.json")
    let tx_hash = $tx_hash | default {
        let txs = $deploy_results.transactions 
        let index = random int 0..($txs | length)
        let result = $txs | get $index | get hash
        log info $"Randomly select tx at index: ($index): ($result)"
        $result
    }
    let job_id = proofapi request-evm-tx $test_chain_id $tx_hash
    let resp = proofapi query-proof $job_id --must-find
    assert ($resp != null) $"Proof not found for job_id: ($job_id)"
    assert ($resp.status == "complete") $"Proof status is not complete: ($resp)"
    log info $"✅ EVM tx proof validated successfully: ($resp)"

    let proof = $resp.proof | decode base64 | encode hex | $"0x($in)"
    let test_data_idr = $root_dir | path join "near/polymer-near/testdata"
    mkdir $test_data_idr

    let tx_found = try { $deploy_results.transactions | filter { $in.hash == $tx_hash } | first } 
    assert ($tx_found != null) $"Tx ($tx_hash) not found in deploy results: ($deploy_results)"

    let receipt_found = try { $deploy_results.receipts | filter { $in.transactionHash == $tx_hash } | first } 
    let tx_out = $tx_found.transaction | upsert tx_index $receipt_found.transactionIndex 
    let env_vars = evm_contracts get-env

    let txs = {tx_hash: $tx_hash, tx: $tx_out, proof: $proof, signer_address: $env_vars.SequencerAddr}
    let output = $test_data_idr | path join "evm-tx-proof.json"
    $txs | to json --indent 2 | save -f $output
    log info $"✅ EVM tx proof saved to: ($output)"
}

export def "evm submit-and-validate-proof" [chain_id:int, block_number:int, log_index:int] {
    timeit {
        let job_id = proofapi request-evm-log $chain_id $block_number $log_index
        log info $"Submitted proof request for job_id: ($job_id)"
        evm validate-proof $job_id
    }
}

# Request an invalid proof and check the failure reason
export def "evm test-failure-proof"  [err: string, chain_id:int, block_number:int, log_index:int] {
    let job_id = proofapi request-evm-log $chain_id $block_number $log_index
    let proof = proofapi query-proof $job_id --must-find
    assert ($proof != null)
    assert ($proof.failureReason =~ $err) $"Failure reason mismatch: ($proof.failureReason) != ($err)"
}

export def "evm validate-proof" [job_id:int] {
    let sig =  "validateEvent(bytes calldata proof)(uint32 chainId, address emittingContract, bytes memory topics, bytes memory unindexedData)"
    let prover_address = "0x5FbDB2315678afecb367f032d93F642f64180aa3"
    let proof_str = proofapi get-hex-proof $job_id
    let chain_url = "http://localhost:8002"
    log info $"Validating EVM proof with EVM prover contract: ($prover_address) at ($chain_url)"
    let out = cast call -r $chain_url $prover_address $sig $proof_str
    let out_names = ["chainId", "emittingContract", "topics", "unindexedData"]
    let out_record = $out | lines | zip $out_names | each { |pair|
        { $pair.1: $pair.0 }
     } | into record
    log info $"✅ Validation output: \n($out_record | to json --indent 2)"
}

# Start evm chains in background
export def "start-evm-chains" [] {
    let chains_closure = routine-start-evm-chains
    do $chains_closure { 
        log info "Press Ctrl+D to stop evm chains"
        cat 
    }
}

export def "start-proof-api" [] {
    log info "Starting proof-api..."
    cd ($root_dir | path join "repos/proof-api")
    let db_name = $env.DB_NAME? | default "test-db"
    $env.PROOF_API_AUTH_HTTP_PATH = "dev-no-auth"
    $env.PROOF_API_DISABLE_PROTECTED_ROUTES = "true"
    $env.PROOF_API_DISABLE_TRACING = "true"
    $env.PROOF_API_DB_FULL_PATH = $"postgresql://postgres@localhost:5432/($db_name)?sslmode=disable"
    job spawn { 
        run-external ...[
            go run ./cmd server
        ] o+e> ($db_service.DISK_PATH | path join "proof-api.log") 
    }
}

export def "evm start-payload-signer" [] {
    log info "Starting payload signer..."
    cd ($root_dir | path join "repos/payload-signer")
    $env.PAYLOAD_SIGNER_ATTESTOR_KEY = $PayloadSignerConfig.attestor_key
    job spawn { 
        run-external ...[
            go run ./cmd --http-host=0.0.0.0 
            $"--http-port=($PayloadSignerConfig.port)"
            --chain-configs ($root_dir | path join "scripts/evm/payload-signer-config.yaml")
        ] o+e> ($db_service.DISK_PATH | path join "payload-signer-evm.log") 
    }
}

export def "evm start-relayer" [] {
    log info "Starting relayer..."
    cd ($root_dir | path join "repos/relayer")
    $env.PAYLOAD_SIGNER_URL = $PayloadSignerConfig.url
    job spawn { 
        run-external ...[
            go run ./cmd/relayer server 
            --config ($root_dir | path join "scripts/evm/prove-api-relayer-config.yaml")
        ] o+e> ($db_service.DISK_PATH | path join "relayer-evm.log") 
    }
}

# Call proofapi json rpc directly
export def "proofapi raw" [method: string] {
    let headers = ["X-Forwarded-For", "127.0.0.1"]
    let api_key = $env.API_KEY? | default "47bfcc33-6d99-4f53-9626-130225131c16"
    let headers = if not ($api_key | is-empty) {
        $headers ++ ["Authorization", $"Bearer ($api_key)"]
    }

    let response = $in | utils jsonrpc $ProofApiConfig.url $method --headers $headers
    
    if $response.error? != null {
        log error $"($response)"
        return ($response.error)
    }
    $response.result
}

# Request an evm log proof from proof-api
# Return job ID on success; or error on failure
export def "proofapi request-evm-log" [
    src_chain_id: int,          # Source chain ID
    src_block_number: int,      # Source block number 
    log_index: int,             # Log index
] {
    [{
        srcChainId: $src_chain_id,
        srcBlockNumber: $src_block_number,
        globalLogIndex: $log_index
    }] | proofapi raw "proof_request"
}

# Request an evm tx proof from proof-api
# Return job ID on success; or error on failure
export def "proofapi request-evm-tx" [
    src_chain_id: int,
    tx_hash: string,
] {
    [{
        srcChainId: $src_chain_id,
        txHash: $tx_hash
    }] | proofapi raw "proof_request"
}

# Request a svm/Solana proof from proof-api
export def "proofapi request-svm-proof" [
    tx_signature: string, # Transaction signature
    program_id: string, # ID of the program that emitted the log for dest chain to verify
    src_chain_id: int = 2, # Solana chain ID
] {
    [{
        srcChainId: $src_chain_id,
        txSignature: $tx_signature,
        programID: $program_id
    }] | proofapi raw "proof_request"
}

# Query proof status by job ID
# Return {status, jobID, proof, proofRequest, createdAt, updatedAt, failureReason}
# or null if proof is not found
export def "proofapi query-proof" [
    job_id: int, # Job ID returned from proof request
    max_attempts: int = 3, # maximum number of attempts to query proof before giving up
    wait:duration = 200ms, # time to wait between attempts
    --must-find(-m), # caller confirms the job_id is valid and wait until proof is found; useful for getting a previously submitted proof
] {
    let result = try { [$job_id] | proofapi raw "proof_queryJob" } catch { return null }
    if $result != null and not $must_find {
        return $result
    }
    sleep $wait # wait for proof request to be processed
    utils wait-result {
        let result = try { [$job_id] | proofapi raw "proof_queryJob" } catch { return null }
        match $result.status? {
            "not_found" => null
            _ => $result
        }
    } $max_attempts $wait
}

# Get connected chains information
export def "proofapi info-chains" [] {
    [] | proofapi raw "info_getConnectedChains"
}

# Get proof encoded as hex string by job ID
export def "proofapi get-hex-proof" [
    job_id: int,                # Job ID returned from proof request
    retry: int = 3,
    wait:duration = 200ms
] {
    # proof is a base64 encoded 
    let proof = proofapi query-proof $job_id --must-find
    assert ($proof != null)  $"Proof not found for job_id: ($job_id)"
    # convert base64 to hex
    assert ($proof.proof != null) $"Proof error: ($proof)"
    let proof_str = $proof.proof | decode base64 | encode hex
    log debug $"Proof: 0x($proof_str)"
    $proof_str
}

########################################################
# Internal functions
########################################################

def routine-start-evm-chains [] {
    let config_file = $root_dir | path join "scripts/evm/chains.yaml"
    let config = open $config_file 
    let anvil_state_file = $root_dir | path join "evm_contracts/testdata/anvil-state.json"
    assert ($anvil_state_file | path exists) $"Anvil state file not found: ($anvil_state_file)"
    { start-evm-anvil-chains $config.chains $anvil_state_file } | utils make-routine "evm-chains"
}

# Start anvil chains which simulate EVM chains
def start-evm-anvil-chains [
    chains_config: list<record>, # list of chain records
    anvil_state_file: string, # path to anvil state file
] {
    let anvil_jobs = pgrep -f "anvil" | lines | length
    if $anvil_jobs > 0 {
        # confirm with user
        if (input $"Found ($anvil_jobs) anvil job\(s) running, kill them? \(y/n)") == "y" {
            pkill -f "anvil"
        } else {
            log info "Aborting..."
            exit 1
        }
    }
    # load chain state for testing events
    let job_ids = $chains_config | each { |chain|
        let port = $chain.rpc_url | split column ':' | get ($in | columns | last) | first
        job spawn { 
            log debug ([anvil --port $port --chain-id $chain.chain_id --block-time 1 --load-state $anvil_state_file] | str join ' ')
            anvil --port $port --chain-id $chain.chain_id --block-time 1 --load-state $anvil_state_file 
        }
    }
    sleep 20ms
    log info $"Started ($chains_config | length) chains in background"
    $job_ids
}

def check-proof-api-ready [] {
    let check = {
        let result = http get $"($ProofApiConfig.url)/health"
        log info $"Payload signer health: ($result)"
        $result == "ok"
    }
    let ready = utils wait-until $check 30 1sec
    if $ready {
        log info "✅ proof-api is ready"
    } else {
        log error "❌ proof-api is not ready"
    }
}

def check-payload-signer-ready [] {
    let check = {
        utils jsonrpc $PayloadSignerConfig.url "health_check"
        true
    }
    let ready = utils wait-until $check 30 1sec
    if $ready {
        log info "✅ payload-signer is ready"
    } else {
        log error "❌ payload-signer is not ready"
    }
}