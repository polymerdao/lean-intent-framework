# Run this make file via `nmake [cmd/args]...`

use std/log
use ../../scripts/utils.nu 

export def main [] {
    utils show-mod-help make "Task runner powered by Nushell"
}

# run integration tests
export def "test" [
    --verbose (-v) # show stdout
    ...patterns: string  # test patterns can be test func names or file names
] {
    let patterns = if ($patterns | length) > 0 { $patterns } else { [test_basics test_settle] }
    mut args = [cargo test --test ...$patterns]
    if $verbose {
        $args = $args ++ [-- --nocapture]
    }
    run-external ...$args
}

# build polymer-near contract
export def "build" [] {
    cargo near build non-reproducible-wasm 
}

# run sandbox server
export def "sandbox server" [] {
    cargo run --features server --bin sandbox-server
}

# compile sandbox server
export def "sandbox compile" [] {
    cargo check --features server --bin sandbox-server
}


# submit settlement proof to polymer.settle
export def "sandbox settle" [proof: string] {
    let order = {
        input_chain_id: 901,
        input_escrow_address: 0..20,
        input_value: 0..32,
        output_chain_id: 902,
        output_recipient: 0..20,
        output_value: 0..32,
        solver_address: 0..20,
    }
    sandbox call polymer settle --async {proof: (hex-to-bytes $proof), order: $order}
}

# submit settlement proof to polymer.settle
export def "sandbox validate-proof" [proof: string] {
    sandbox call polymer validate_evm_tx_proof {proof: (hex-to-bytes $proof)}
}

export def "sandbox settle-testdata" [] {
    let proof = (open testdata/evm-tx-proof.json | get proof)
    sandbox settle $proof
}

export def "sandbox validate-testdata" [] {
    let proof = (open testdata/evm-tx-proof.json | get proof)
    sandbox validate-proof $proof
}

export def "sandbox call" [contract: string, method: string, --async(-a), --view(-v), params?: any] {
    mut url = if $view {
        $"http://localhost:8010/view/($contract)"
    } else if $async {
        $"http://localhost:8010/tx_async/($contract)"
    } else {
        $"http://localhost:8010/tx/($contract)"
    }
    http post --content-type application/json $url {method: $method, params: $params} | to yaml 
}

def hex-to-bytes [hex: string] {
    $hex | str replace -r '^0x' '' | decode hex
}