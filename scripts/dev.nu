use std/log
use std/assert 

use ./db_service.nu 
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
export def "evm start" [] {
    log info "Starting evm stack..."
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
        job spawn { anvil --port $port --chain-id $chain.chain_id --block-time 1 --load-state $anvil_state_file }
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