use std/log
use ./utils.nu

# Configuration
const RAM_SIZE = 2GB
const DISK_NAME = "PostgresRAM"
const PG_VERSION = "16"
# path to the RAM disk which contains PostgreSQL data and other test files
export const DISK_PATH = $"/Volumes/($DISK_NAME)"
const PGDATA = $"($DISK_PATH)/pgdata"

# PostgreSQL RAM Disk Manager - High-performance PostgreSQL on RAM disk
#
# This tool creates a RAM disk and runs PostgreSQL on it for maximum performance.
# All data is lost when stopped - perfect for testing and development.
#
# Configuration:
# - RAM Size: 2GB
# - Disk Name: PostgresRAM
# - Connection: psql -h localhost -U postgres
#
# ⚠️  Warning: All data is lost when stopped!
export def main [] {
    utils show-mod-help db_service "PostgreSQL Service RAM Disk Manager Commands"
}

# Create RAM disk and start PostgreSQL server
export def start [] {
    if not (is-disk-mounted) {
        create-ram-disk
    }

    if not (is-db-init) {
        init-postgresql
    }

    start-server
}

# restart the database service
export def restart [] {
    stop
    start
}

# reset and restart the database service
export def reset-restart [] {
    stop-reset-db
    start
}

# Stop PostgreSQL only (preserve RAM disk and data)
export def stop [] {
    log info "Stopping PostgreSQL server only..."
    if (stop-postgresql) {
        print "✅ PostgreSQL stopped (RAM disk and data preserved)"
        print $"🔄 Run 'start' to restart with existing data"
    }
}

# Stop PostgreSQL and remove database directory (but keep RAM disk)
export def stop-reset-db [] {
    log info "Stopping PostgreSQL and removing database directory..."

    stop-postgresql

    # Remove the database directory
    if ($PGDATA | path exists) {
        rm -rf $PGDATA
        print "🗑️  Database directory removed"
    }

    print "✅ PostgreSQL stopped and database reset (RAM disk preserved)"
    print "🔄 Run 'start' to create a fresh database"
}

# Stop PostgreSQL and eject RAM disk completely
export def stop-eject-ramdisk [] {
    log info "Stopping PostgreSQL and ejecting RAM disk..."

    stop-postgresql

    print "Ejecting RAM disk..."

    # Eject the RAM disk
    eject-ram-disk
}

# Check PostgreSQL and RAM disk status
export def status [] {
    if ($PGDATA | path exists) {
        print "📊 PostgreSQL Status:"
        print "─────────────────────"

        # Get PostgreSQL status
        let status = (
            pg_ctl -D $PGDATA status
            | complete
        )

        if $status.exit_code == 0 {
            print $status.stdout

            # Show disk usage
            print ""
            print "💾 RAM Disk Usage:"
            print "─────────────────"
            let disk_info = (
                df -h | lines
                | where { |line| $line | str contains $DISK_NAME }
                | first
            )

            if ($disk_info | is-not-empty) {
                let parts = ($disk_info | split row -r '\s+')
                print $"Size:  ($parts.1)"
                print $"Used:  ($parts.2)"
                print $"Avail: ($parts.3)"
                print $"Use%:  ($parts.4)"
            }

            # Show connection info
            print ""
            print "🔌 Connection Info:"
            print "─────────────────"
            print "psql -h localhost -U postgres"

        } else {
            print "⚠️  PostgreSQL is not running"
            print $status.stdout
        }
    } else {
        print "❌ RAM disk not found at /Volumes/($DISK_NAME)"
        print $"Run 'start' to create it"
    }
}

########################################################
# Additional utility functions
########################################################

# Run PostgreSQL performance benchmark
export def bench [] {
    ensure-db-ready

    print "🏃 Running PostgreSQL benchmark..."
    print "─────────────────────────────────"

    # Create test database
    let bench_sql = [
        "DROP DATABASE IF EXISTS benchtest;"
        "CREATE DATABASE benchtest;"
        "\\c benchtest"
        "CREATE TABLE test (id serial PRIMARY KEY, data text, num integer);"
        "\\timing on"
        "INSERT INTO test (data, num)"
        "  SELECT md5(random()::text), (random() * 1000)::integer"
        "  FROM generate_series(1, 100000);"
        "ANALYZE test;"
        "SELECT COUNT(*) FROM test;"
        "SELECT AVG(num) FROM test;"
        "\\c postgres"
        "DROP DATABASE benchtest;"
    ] | str join "\n"

    # Run benchmark
    let start_time = (date now)

    $bench_sql
    | psql -h localhost -U postgres
    | lines
    | each { |line| print $line }

    let duration = ((date now) - $start_time)
    print ""
    print $"✅ Benchmark completed in ($duration)"
}

# Show PostgreSQL configuration details
export def info [] {
    ensure-db-ready

    print "📋 PostgreSQL Configuration:"
    print "────────────────────────────"

    # Show key configuration parameters
    let config_sql = [
        "SELECT name, setting, unit, category"
        "FROM pg_settings"
        "WHERE name IN ("
        "  'shared_buffers', 'fsync', 'synchronous_commit',"
        "  'max_wal_size', 'work_mem', 'max_connections'"
        ")"
        "ORDER BY category, name;"
    ] | str join " "

    psql -h localhost -U postgres -c $config_sql
    | lines
    | each { |line| print $line }
}

########################################################
# Internal functions
########################################################

# Check if the disk volume is mounted
def is-disk-mounted [] {
    $DISK_PATH | path exists
}

def is-db-init [] {
    (is-disk-mounted) and ($PGDATA | path exists)
}

# Ensure the database is ready to be used. Otherwise, error.
def ensure-db-ready [] {
    if not (is-db-init) {
        error make {msg: "❌ RAM disk not found. Run 'start' first"}
    }
}

# Start PostgreSQL server. Disk must be mounted and db directory must exist
def start-server [] {
    # Check if PostgreSQL is already running
    let status = (
        pg_ctl -D $PGDATA status
        | complete
    )
    
    if $status.exit_code == 0 {
        print "✅ PostgreSQL is already running!"
        print $"📍 Data directory: ($PGDATA)"
        print "🔌 Connect with: psql -h localhost -U postgres"
        return true
    } else {
        print "🔄 PostgreSQL not running, starting it..."
        # Start PostgreSQL
        pg_ctl -D $PGDATA -l $"($PGDATA)/log/postgres.log" start
        | complete
        | if $in.exit_code != 0 {
            log error $"pg_ctl -D ($PGDATA) -l ($PGDATA)/log/postgres.log start"
            log error $status.stdout
            log error $status.stderr
            # ask if user wants to remove the log
            let answer = (input "Do you want to remove the log file? (y/N): ")
            if ($answer | str downcase) == "y" {
                rm $"($PGDATA)/log/postgres.log"
                log info "Log file removed. Try your cmd again."
            }
            error make {msg: "Failed to start PostgreSQL"}
        }
        
        print "✅ PostgreSQL started on existing RAM disk!"
        print $"📍 Data directory: ($PGDATA)"
        print "🔌 Connect with: psql -h localhost -U postgres"
        return true
    }
}


# Create RAM disk
def create-ram-disk [] {
    log info $"Creating ($RAM_SIZE) RAM disk..."

    # Create RAM disk (convert filesize to sectors - 512 bytes each)
    let sectors = ($RAM_SIZE / 512b)
    let device = (
        hdiutil attach -nomount $"ram://($sectors)"
        | complete
        | get stdout
        | str trim
    )

    # Format the RAM disk
    diskutil erasevolume HFS+ $DISK_NAME $device
    | complete
    | if $in.exit_code != 0 {
        error make {msg: "Failed to create RAM disk"}
    }
}

# Stop PostgreSQL server with optional sleep
def stop-postgresql [sleep_duration: duration = 1sec] {
    # Check if RAM disk exists
    if not (is-disk-mounted) {
        log warning "❌ RAM disk not found"
        return false 
    }

    
    pg_ctl -D $PGDATA stop
    | complete
    | if $in.exit_code != 0 {
        print "⚠️  PostgreSQL may not be running"
        return false
    } else {
        sleep $sleep_duration
        return true
    }
}

# Eject the RAM disk
def eject-ram-disk [] {
    diskutil eject $DISK_PATH
    | complete
    | if $in.exit_code != 0 {
        error make {msg: "Failed to eject RAM disk"}
    }
    log info "✅ RAM disk removed. All data lost (as intended)!"
}

# Initialize PostgreSQL on the RAM disk
def init-postgresql [] {
    log info "Initializing PostgreSQL on RAM disk..."

    # Initialize PostgreSQL
    initdb -D $PGDATA -U postgres --auth=trust
    | complete
    | if $in.exit_code != 0 {
        error make {msg: "Failed to initialize PostgreSQL"}
    }

    # Apply performance configurations
    let config = [
        ""
        "# RAM Disk Performance Settings"
        "fsync = off"
        "synchronous_commit = off"
        "full_page_writes = off"
        "wal_level = minimal"
        "max_wal_senders = 0"
        "shared_buffers = 256MB"
        "wal_buffers = 64MB"
        "max_wal_size = 1GB"
        "checkpoint_completion_target = 0.9"
        "autovacuum = off"
    ] | str join "\n"

    $config | save -a $"($PGDATA)/postgresql.conf"

    # Configure trust authentication
    [
        "local all all trust"
        "host all all 127.0.0.1/32 trust"
        "host all all ::1/128 trust"
    ] | str join "\n" | save -f $"($PGDATA)/pg_hba.conf"

    # Create log directory
    mkdir $"($PGDATA)/log"

    # Start PostgreSQL
    pg_ctl -D $PGDATA -l $"($PGDATA)/log/postgres.log" start
    | complete
    | if $in.exit_code != 0 {
        error make {msg: "Failed to start PostgreSQL"}
    }

    print "✅ PostgreSQL started on RAM disk!"
    print $"📍 Data directory: ($PGDATA)"
    print "🔌 Connect with: psql -h localhost -U postgres"
    print "Or simply run: psql -h localhost -U postgres -c 'select version();'"
    print ""
    print "⚠️  Remember: All data will be lost when stopped!"
}


