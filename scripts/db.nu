use std/log
use ./utils.nu 

# dirs determined at script compile time
const repo_dir = path self "../repos"

# Configuration - can be overridden via environment variables
const DEFAULT_DB_HOST = "localhost"
const DEFAULT_DB_PORT = "5432"
const DEFAULT_DB_USER = "postgres"
const DEFAULT_TEMPLATE_NAME = "api-db-template"
const DEFAULT_SCHEMA_PATH = $repo_dir | path join "proof-api/db/schema.sql"
const DEFAULT_DB_NAME = "test-db" 


# Database Management Tool
#
# Configuration (environment variables only):
# - DB_HOST (default: localhost)
# - DB_PORT (default: 5432)  
# - DB_USER (default: postgres)
# - DB_TEMPLATE_NAME (default: api-db-template)
# - DB_SCHEMA_PATH (default: proof-api/db/schema.sql)
export def main [] {
    utils show-mod-help db "Database Commands"
    print "Assuming a database service is running, use 'dbs' or 'db_service' to manage it."
}

# Create database template from schema.sql
export def create-db-template [] {
    let config = get-config
    
    log info $"Creating database template '($config.template_name)' from schema file '($config.schema_path)'"
    
    # Check if schema file exists
    if not ($config.schema_path | path exists) {
        error make {msg: $"Schema file not found: ($config.schema_path)"}
    }
    
    # Drop template database if it exists
    if (db-exists $config.template_name) {
        log info $"Dropping existing template database '($config.template_name)'"
        let drop_sql = $"DROP DATABASE \"($config.template_name)\";"
        exec-sql $drop_sql "postgres" | ignore
    }
    
    # Create template database
    log info $"Creating template database '($config.template_name)'"
    let create_sql = $"CREATE DATABASE \"($config.template_name)\";"
    exec-sql $create_sql "postgres" | ignore
    
    # Apply schema to template database
    log info $"Applying schema from '($config.schema_path)'"
    exec-sql-file $config.schema_path $config.template_name | ignore

    # Apply River migrations to template database
    migrate-river $config.template_name

    migrate-prove-api $config.template_name
    
    print $"✅ Template database '($config.template_name)' created successfully!"
    print $"📍 Schema applied from: ($config.schema_path)"
    print $"🏗️  Template ready for cloning"
}


# Create new database from template (for testing)
export def create-db [
    db_name?: string  # Name for the new database
    --force(-f)  # Force creation by dropping existing database if it exists
] {
    let config = get-config
    let db_name = $db_name | default $config.db_name
    
    log info $"Creating database '($db_name)' from template '($config.template_name)'"
    
    # Check if template exists
    if not (db-exists $config.template_name) {
        # error make {msg: $"Template database '($config.template_name)' does not exist. Run 'main create-db-template' first."}
        create-db-template
    } else {
        log info $"Template database '($config.template_name)' already exists. Skip creating it."
    }
    
    # Check if target database already exists
    if (db-exists $db_name) {
        if $force {
            log info $"Database '($db_name)' already exists, dropping it due to --force flag"
            let drop_sql = $"DROP DATABASE \"($db_name)\";"
            exec-sql $drop_sql "postgres" | ignore
            print $"🗑️  Dropped existing database: ($db_name)"
        } else {
            error make {msg: $"Database '($db_name)' already exists. Use --force to drop it, or choose a different name."}
        }
    }
    
    # Create database from template
    log info $"Creating database '($db_name)' from template '($config.template_name)'"
    let create_sql = $"CREATE DATABASE \"($db_name)\" WITH TEMPLATE \"($config.template_name)\";"
    exec-sql $create_sql "postgres" | ignore
    
    print $"✅ Database '($db_name)' created successfully!"
    print $"📋 Cloned from template: ($config.template_name)"
    print $"🔌 Connect with: psql -h ($config.host) -p ($config.port) -U ($config.user) -d ($db_name)"
}

# List all databases
export def list-dbs [] {
    print "📋 Available databases:"
    
    let sql = "SELECT datname, pg_size_pretty(pg_database_size(datname)) as size FROM pg_database WHERE datistemplate = false ORDER BY datname;"
    print (exec-sql-parsed $sql)
}

# List schemas in a database
export def list-schemas [
    db_name?: string  # Name of the database to list schemas from
] {
    let db_name = $db_name | default (get-config).db_name
    # Check if database exists
    if not (db-exists $db_name) {
        error make {msg: $"Database '($db_name)' does not exist"}
    }
    
    print $"📋 Schemas in database '($db_name)':"
    
    let sql = "SELECT schema_name, schema_owner FROM information_schema.schemata WHERE schema_name NOT IN ('information_schema', 'pg_catalog', 'pg_toast', 'pg_temp_1', 'pg_toast_temp_1') ORDER BY schema_name;"
    print (exec-sql-parsed $sql $db_name)
}

# List all non-system tables in a database
export def list-tables [db_name?:string] {
    let db_name = $db_name | default (get-config).db_name
    let sql = "SELECT table_catalog, table_schema, table_name, table_type FROM information_schema.tables WHERE table_schema NOT IN ('information_schema', 'pg_catalog', 'pg_toast', 'pg_temp_1', 'pg_toast_temp_1') ORDER BY table_schema, table_name;"
    print (exec-sql-parsed $sql $db_name)
}

# Query a database with a SQL command
export def query [sql:string, db_name?:string] {
    let db_name = $db_name | default (get-config).db_name
    exec-sql-parsed $sql $db_name 
}

# Drop a database
export def drop [
    db_name: string  # Name of the database to drop
    --force(-f)  # Force drop without confirmation
] {
    # Check if database exists
    if not (db-exists $db_name) {
        error make {msg: $"Database '($db_name)' does not exist"}
    }
    
    # Confirm deletion unless forced
    if not $force {
        let answer = (input $"⚠️  Are you sure you want to drop database '($db_name)'? (y/N): ")
        if ($answer | str downcase) != "y" {
            print "❌ Database drop cancelled"
            return
        }
    }
    
    log info $"Dropping database '($db_name)'"
    let drop_sql = $"DROP DATABASE \"($db_name)\";"
    exec-sql $drop_sql "postgres" | ignore
    
    print $"✅ Database '($db_name)' dropped successfully!"
}

# Drop all user databases (excludes postgres, template0, template1)
export def drop-all [
    --force(-f)  # Force drop without confirmation
] {
    # Get list of user databases (exclude system databases)
    let sql = "SELECT datname FROM pg_database WHERE datistemplate = false AND datname != 'postgres' ORDER BY datname;"
    let user_dbs = (exec-sql-parsed $sql "postgres" | get datname)
    
    if ($user_dbs | length) == 0 {
        print "📋 No user databases found to drop"
        return
    }
    
    let db_count = ($user_dbs | length)
    print $"📋 Found ($db_count) user database\(s\) to drop:"
    $user_dbs | each { |db| print $"  - ($db)" }
    print ""
    
    # Confirm deletion unless forced
    if not $force {
        let answer = (input $"⚠️  Are you sure you want to drop ALL user databases? This cannot be undone! \(y/N): ")
        if ($answer | str downcase) != "y" {
            print "❌ Database drop cancelled"
            return
        }
    }
    
    # Drop each database
    $user_dbs | each { |db_name|
        log info $"Dropping database '($db_name)'"
        let drop_sql = $"DROP DATABASE \"($db_name)\";"
        exec-sql $drop_sql "postgres" | ignore
        print $"✅ Dropped: ($db_name)"
    }
    
    print ""
    print $"✅ Successfully dropped ($db_count) database\(s\)!"
}

# Show connection string and inspection command for a database
export def conn [
    db_name: string  # Name of the database to connect to
    --test(-t)  # Test the connection string
] {
    let config = get-config
    
    # Check if database exists
    if not (db-exists $db_name) {
        error make {msg: $"Database '($db_name)' does not exist"}
    }
    
    print $"🔌 Connection details for database '($db_name)':"
    print "════════════════════════════════════════════"
    print ""
    
    # Connection string
    print "📋 Connection String:"
    let conn_str = $"postgresql://($config.user)@($config.host):($config.port)/($db_name)?sslmode=disable"
    print $"   ($conn_str)"
    print ""
    
    # Additional testing-friendly connection strings
    print "🧪 Testing-Friendly Connection Variants:"
    print $"   # Fast connection \(no SSL, short timeout\):"
    print $"   postgresql://($config.user)@($config.host):($config.port)/($db_name)?sslmode=disable&connect_timeout=5"
    print ""
    print $"   # Verbose connection \(for debugging\):"
    print $"   postgresql://($config.user)@($config.host):($config.port)/($db_name)?sslmode=disable&application_name=db-testing"
    print ""
    print $"   # Connection with options:"
    print $"   postgresql://($config.user)@($config.host):($config.port)/($db_name)?sslmode=disable&connect_timeout=10&application_name=testing"
    print ""
    
    # psql command
    print "🖥️  psql Command:"
    let psql_cmd = $"psql -h ($config.host) -p ($config.port) -U ($config.user) -d ($db_name)"
    print $"   ($psql_cmd)"
    print ""
    
    # Database inspection commands
    print "🔍 Inspection Commands:"
    print $"   # List all tables:"
    print $"   ($psql_cmd) -c \"\\dt\""
    print ""
    print $"   # List all schemas:"
    print $"   ($psql_cmd) -c \"\\dn\""
    print ""
    print $"   # Database size:"
    print $"   ($psql_cmd) -c \"SELECT pg_size_pretty\(pg_database_size\('($db_name)'\)\);\""
    print ""
    print $"   # Interactive session:"
    print $"   ($psql_cmd)"
    
    # Test connection if requested
    if $test {
        print ""
        print "🧪 Testing Connection:"
        print "─────────────────────"
        
        # Test psql connection
        print "Testing psql connection..."
        let psql_test = (run-external "psql" $conn_str "-c" "SELECT version();" | complete)
        
        if $psql_test.exit_code == 0 {
            print "✅ psql connection successful!"
            let version_line = ($psql_test.stdout | lines | where { |line| $line | str contains "PostgreSQL" } | first)
            print $"   ($version_line)"
        } else {
            print "❌ psql connection failed!"
            print $"   Error: ($psql_test.stderr)"
        }
        
        print ""
        
        # Test with pg_isready if available
        print "Testing with pg_isready..."
        let pg_isready_test = (run-external "pg_isready" "-h" $config.host "-p" $config.port "-U" $config.user "-d" $db_name | complete)
        
        if $pg_isready_test.exit_code == 0 {
            print "✅ pg_isready check successful!"
            print $"   ($pg_isready_test.stdout | str trim)"
        } else {
            print "❌ pg_isready check failed (tool may not be installed)"
            print $"   ($pg_isready_test.stderr | str trim)"
        }
        
        print ""
        print "💡 Manual verification commands:"
        print $"   # Test with psql:"
        print $"   psql \"($conn_str)\" -c \"SELECT current_database(), current_user, version();\""
        print ""
        print $"   # Test with pg_isready:"
        print $"   pg_isready -h ($config.host) -p ($config.port) -U ($config.user) -d ($db_name)"
        print ""
        print "📝 Connection Parameter Benefits for Local Testing:"
        print "   • sslmode=disable        → Faster connections, no certificates needed"
        print "   • connect_timeout=5      → Fail fast on connection issues \(seconds\)"
        print "   • application_name=...   → Identify connections in pg_stat_activity"
        print "   • target_session_attrs=read-write → Ensure writable connection"
        print ""
        print "📝 Additional psql-specific options \(not in URI\):"
        print "   • PGCONNECT_TIMEOUT=5    → Environment variable for timeout"
        print "   • --set=statement_timeout=30s → Set via psql command"
        print ""
        print "⚠️  Note: Only use sslmode=disable for local development!"
        print "   Production should use sslmode=require or sslmode=verify-full"
    }
}

########################################################
# Internal functions
########################################################


# Get configuration with environment variable fallbacks
def get-config [] {
    {
        host: ($env.DB_HOST? | default $DEFAULT_DB_HOST),
        port: ($env.DB_PORT? | default $DEFAULT_DB_PORT),
        user: ($env.DB_USER? | default $DEFAULT_DB_USER),
        template_name: ($env.DB_TEMPLATE_NAME? | default $DEFAULT_TEMPLATE_NAME),
        schema_path: ($env.DB_SCHEMA_PATH? | default $DEFAULT_SCHEMA_PATH),
        db_name: ($env.DB_NAME? | default $DEFAULT_DB_NAME)
    }
}

# Build psql connection string
def build-psql-cmd [database?: string] {
    let config = get-config
    let db_arg = if ($database | is-not-empty) { ["-d" $database] } else { [] }
    ["psql" "-h" $config.host "-p" $config.port "-U" $config.user] ++ $db_arg
}

# Execute SQL command
def exec-sql [sql: string, database?: string, ...args] {
    let cmd = (build-psql-cmd $database) ++ ["-c" $sql] ++ $args
    log debug $"Executing SQL command: ($cmd | str join ' ')"
    let result = ($sql | run-external  ...($cmd) | complete)
    
    if $result.exit_code != 0 {
        error make {msg: $"SQL execution failed: ($result.stderr)"}
    }
    
    $result.stdout
}

# Execute SQL command and parse the result as CSV
def exec-sql-parsed [sql: string, database?: string, ...args] {
    exec-sql $sql $database "--csv" | from csv 
}

# Execute SQL file
def exec-sql-file [file_path: string, database?: string] {
    let cmd = (build-psql-cmd $database)
    let result = (run-external ($cmd | first) ...(($cmd | skip 1) ++ ["-f" $file_path]) | complete)
    
    if $result.exit_code != 0 {
        error make {msg: $"SQL file execution failed: ($result.stderr)"}
    }
    
    $result.stdout
}

# Check if database exists
def db-exists [db_name: string] {
    let sql = $"SELECT datname FROM pg_database WHERE datname = '($db_name)';"
    try {
        let result = (exec-sql $sql "postgres")
        # Check if the result contains the database name (not just headers)
        ($result | str contains $db_name)
    } catch {
        false
    }
}


# Migrate prove-api db
def "migrate-prove-api" [db_name: string] {
    log info $"Applying Prove API migrations to database '($db_name)'"
    let db_url = $"postgresql://postgres@localhost:5432/($db_name)?sslmode=disable"
    cd ($repo_dir | path join "relayer")

    let service_dir = "migrations/common"
    if ($service_dir | path exists ) {
        log info $"goose -no-versioning -dir ($service_dir) postgres ($db_url) up"
        goose -no-versioning -dir $service_dir postgres $db_url up
    }
    let service_dir = "migrations/prove-api"
    if ($service_dir | path exists ) {
        log info $"goose -no-versioning -dir ($service_dir) postgres ($db_url) up"
        goose -no-versioning -dir $service_dir postgres $db_url up
    }
    print $"✅ Prove API migrations applied successfully!"
}

# Migrate River tables with proof-api
def "migrate-river" [db_name: string] {
    log info $"Applying River migrations to database '($db_name)'"
    $env.DB_NAME = $db_name
    $env.PROOF_API_AUTH_HTTP_PATH = "dev-no-auth"
    $env.PROOF_API_DISABLE_PROTECTED_ROUTES = "true"
    $env.PROOF_API_DISABLE_TRACING = "true"
    $env.PROOF_API_DB_FULL_PATH = $"postgresql://postgres@localhost:5432/($db_name)?sslmode=disable"
    cd ($repo_dir | path join "proof-api")
    let routine =  { job spawn { 
        try { go run ./cmd server }
    }} | utils make-routine "proof-api"
    do $routine {
        utils wait-result {
            let resp = jsonrpc localhost:8080 info_getConnectedChains 
            $resp.result? != null
        } 5 1sec
    }
}