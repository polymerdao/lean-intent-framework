# Ways to run make file
# nu -e 'overlay use --prefix make.nu' (enter an interactive shell session)
# Then run `make` to see the help menu or `make {cmds}...` to run the commands
# Or run `overlay use --prefix make.nu' to reload main script after `make.nu` or its deps are modified
# Or run `exit` to exit the interactive shell session

use std/log
export use scripts/utils.nu 
export use scripts/evm_contracts.nu 
export use scripts/db_service.nu 
export use scripts/db.nu 
export use scripts/dev.nu 

export-env {
    log info "[make.nu] export-env"
    set-env
    main
}

export def main [] {
    utils show-mod-help make "Task runner powered by Nushell"
}

def --env set-env [] {
    $env.NU_LOG_LEVEL = "debug"
}

# Initialize local dev env. Run once only
export def init [] {
    git submodule update --init --recursive
}

########################################################
# Aliases  
########################################################

# EVM contracts "evm_contracts"
export alias ec = evm_contracts 
# Database service "db_service"
export alias dbs = db_service 