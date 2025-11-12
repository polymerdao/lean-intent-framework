use std/log 
use ./utils.nu 

export-env {
    log info "[evm_contracts.nu] export-env"
    main
}

# EVM contracts related cmds
export def main [] {
    utils show-mod-help evm_contracts "EVM contracts"
}

const contract_repo = path self "../evm_contracts"
const testdata_dir = $contract_repo | path join "testdata"
const init_env = $testdata_dir | path join ".env"
const forge_env = $contract_repo | path join ".env"
const anvil_state_file = $testdata_dir | path join "anvil-state.json"

# Run anvil chain, deploy ERC20 and polymer prover contracts, submit txs to generate events for testing.
# Output include:
# - dumped chain state $anvil_state_file for testing later.
# - Deployed contracts are saved to .env
export def generate-dump-state [] {
    cd $contract_repo
    let chain_routine = { start-chain } | utils make-routine "chain" 
    do $chain_routine {
        ensure-setup
        sleep 200ms
        log info "Deploying contracts to all chains..."
        utils run [forge script script/deploy.s.sol:Deploy --broadcast --rpc-url http://127.0.0.1:8545] 

        # merge deployments.json to project .env
        let deployments = open ($testdata_dir | path join "deployments.json") 
            | transpose key value | each { $"($in.key)=($in.value)" }
        $deployments | save --append $init_env

        log info $"Deployed contracts results saved to ($init_env)"
    }
}

# Load env vars as a record, same as the one used by forge cmds
export def get-env [] {
    open $forge_env | lines | split column '=' | transpose --header-row --as-record
}

# Clean up testdata and env file, same as a fresh start.
export def clean [] {
    cd $contract_repo
    rm -rf $testdata_dir
    rm -rf $forge_env
}

# Start a chain from a saved state file with emitted events for testing.
def start-chain-from-state [] {
    let chain_routine = { job spawn { 
        anvil --load-state $anvil_state_file 
    } } | utils make-routine "chain"
    do $chain_routine {
        log info "Press Ctrl+D to stop chain"
        cat 
    }
}


# test base64 encoded EVM proof with prover contract
export def test-proof-base64 [
    proofBase64: string, # base64 encoded proof
    signerAddress: string = "0x0000000000000000000000000000000000000000", # signer address as hex string
    chainId: int = 901 # chain id, default to 901 for devnet
    --verbose (-v) # verbose output for debugging
] {
    cd $contract_repo
    $env.PROOF = $proofBase64 | str trim | decode base64 | encode hex
    $env.SIGNER_ADDRESS = $signerAddress
    $env.CHAIN_ID = $chainId

    log info $"Testing proof: ($env.PROOF)"
    log info $"Signer address: ($env.SIGNER_ADDRESS)"
    log info $"Chain ID: ($env.CHAIN_ID)"

    let vflags = if $verbose { "-vvvv" } else { "" }
    forge test --match-test test_Proof $vflags
}

# test base64 encoded SVM proof with prover contract
export def test-proof-base64-svm [
    proofBase64: string, # base64 encoded proof
    signerAddress: string = "0x0000000000000000000000000000000000000000", # signer address as hex string
    chainId: int = 901 # chain id, default to 901 for devnet
    --verbose (-v) # verbose output for debugging
] {
    cd $contract_repo
    $env.PROOF = $proofBase64 | str trim | decode base64 | encode hex
    $env.SIGNER_ADDRESS = $signerAddress
    $env.CHAIN_ID = $chainId

    log info $"Testing proof: ($env.PROOF)"
    log info $"Signer address: ($env.SIGNER_ADDRESS)"
    log info $"Chain ID: ($env.CHAIN_ID)"

    let vflags = if $verbose { "-vvvv" } else { "" }
    forge test --match-test test_SvmProof $vflags
}

########################################################
# Internal functions
########################################################

def start-chain [] {
    job spawn { 
        log info $"Start chain: anvil --dump-state ($anvil_state_file)"
        anvil --chain-id 902 --dump-state $anvil_state_file 
    }
}

def ensure-setup [] {
    ensure-testdata-init
    ensure-forge-env
}

# Generate private keys and save it as .env file
def ensure-testdata-init [] {
    if ($init_env | path exists) { return }
    # no error if it already exists
    mkdir $testdata_dir

    # generate dev wallets for testing
    log info "Generating development wallets..."
    let envItems = [
        $"PolymerDeployerPK=(get-private-key 0)",
        $"SequencerPK=(get-private-key 1)",
        $"PolymerEscrowPK=(get-private-key 2)",
        $"SwapperPK=(get-private-key 3)",
        $"SolverPK=(get-private-key 4)",
    ]
    $envItems | save -f $init_env
}

def ensure-forge-env [] {
    if not ($forge_env | path exists) {
        ln -s $init_env $forge_env
    }
}

# mnemonic for testing
const junk = 'test test test test test test test test test test test junk'

def get-private-key [index: int] {
    let pk = cast wallet pk --mnemonic $junk --mnemonic-index $index
    $pk
}