# Ways to run make file
# nu -e 'overlay use --prefix make.nu' (enter an interactive shell session)
# Then run `make` to see the help menu or `make {cmds}...` to run the commands
# Or run `overlay use --prefix make.nu' to reload main script after `make.nu` or its deps are modified
# Or run `exit` to exit the interactive shell session

use std/log
use ../scripts/utils.nu 

export-env {
    set-env
}

export def main [] {
    utils show-mod-help make "Task runner powered by Nushell"
}

def --env set-env [] {
    $env.NU_LOG_LEVEL = "debug"
}

const wd = path self "./polymer-near"

# run integration tests
export def "test" [
    --verbose (-v) # show stdout
    ...patterns: string  # test patterns can be test func names or file names
] {
    cd $wd
    let patterns = if ($patterns | length) > 0 { $patterns } else { [test_basics test_settle] }
    mut args = [cargo test --test ...$patterns]
    if $verbose {
        $args = $args ++ [-- --nocapture]
    }
    run-external ...$args
}

# build polymer-near contract
export def "build" [] {
    cd $wd
    cargo near build non-reproducible-wasm 
}

# run sandbox server
export def "sandbox server" [] {
    cd $wd
    cargo run --features server --bin sandbox-server
}

const mpc_dir = path self "./mpc"

# Build the MPC contract and generate wasm artifact
export def "mpc build" [] {
    cd $mpc_dir
    cargo near build non-reproducible-wasm --features abi --profile release-contract --manifest-path crates/contract/Cargo.toml
    let wasm_path = $mpc_dir | path join "mpc/target/near/mpc_contract/mpc_contract.wasm"
    log info $"MPC contract wasm artifact generated at: ($wasm_path)"
}