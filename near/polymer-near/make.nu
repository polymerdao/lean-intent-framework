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
export def "sandbox settle" [proof: string, --hash-only] {
    if $hash_only {
        sandbox call polymer settle --async-status {proof: (hex-to-bytes $proof)}
    } else {
        sandbox call polymer settle --async {proof: (hex-to-bytes $proof)}
    }
}

# submit settlement proof to polymer.settle
export def "sandbox validate-proof" [proof: string] {
    sandbox call polymer validate_evm_tx_proof {proof: (hex-to-bytes $proof)}
}

export def "sandbox settle-testdata" [--hash-only] {
    let proof = (open testdata/evm-tx-proof.json | get proof)
    if $hash_only {
        sandbox settle $proof --hash-only
    } else {
        sandbox settle $proof
    }
}

export def "sandbox validate-testdata" [] {
    let proof = (open testdata/evm-tx-proof.json | get proof)
    sandbox validate-proof $proof
}

export def "sandbox call" [contract: string, method: string, --async(-a), --async-status(-s), params?: any] {
    mut url = $"http://localhost:8010/call-($contract)"
    if $async {
        $url = $url ++ "/async"
    } else if $async_status {
        $url = $url ++ "/async-status"
    }
    http post --content-type application/json $url {method: $method, params: $params}
}

def hex-to-bytes [hex: string] {
    $hex | str replace -r '^0x' '' | decode hex
}