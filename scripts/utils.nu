
use std/log 

# run and log cmds
export def run [args:list<any>] {
    $args | str join ' ' | log debug $in
    let result = run-external ...$args | complete
    if $result.exit_code != 0 {
        [ ($args | str join ' ') ($result | to yaml) ] | str join (char newline) | log error $in
        error make --unspanned { msg: $"Failed to run external command"}
    }
    $result.stdout
}

# Show module help, listing subcommands that start with the module name
export def show-mod-help [name:string, description:string = ""] {
    let desc = if $description == "" { $"module/overlay ($name)" } else { $description }
    color-text default_bold $desc | print
    print ""

    color-text green "Usage:" | print
    print $"  > ($name) {subcommand} ..."
    print ""

    color-text green "Subcommands" | print
    scope commands | where name =~ $'^($name) ' or name =~ $'make ($name) ' | each { |c| print $"  (color-text blue $c.name) - ($c.description)" } | ignore

    let mod_aliases = scope aliases | where name =~ $'^($name) '
    if ($mod_aliases | is-not-empty) {
        print ""
        color-text green "Aliases" | print
        $mod_aliases | each { |c| print $"  (color-text blue $c.name) - ($c.description)" } | ignore
    }
}


# Wrap text in ANSI color codes, ie. reset after text
# Eg. color-text red "Apple", color-text green_bold "Leaves"
export def color-text [color:string, text:string] {
    $"(ansi $color)($text)(ansi reset)"
}


# post a jsonrpc request to url with method and params
export def jsonrpc [
    url: string,
    method: string,
    --headers (-h): list<string> = [],
    --raw-body (-r),
    --curl,
    --dry-curl
] {
    let params = $in | default [] 
    let body = match $raw_body {
        true => $params
        false => { method: $method, params:$params, jsonrpc:"2.0", id:(random int 1..1000) }
    }
    
    log debug $"jsonrpc request: ($method) to ($url)"
    log debug $"($body | to json)"
    
    # Build curl command if using curl backend
    if $curl or $dry_curl {
        let json_body = $body | to json
        let header_args = $headers | each { |h| ["-H" $h] } | flatten
        let curl_cmd = ["curl" "-X" "POST" "-H" "Content-Type: application/json"] ++ $header_args ++ ["-d" $json_body $url]
        
        if $dry_curl {
            # Format curl command with backslashes for readability
            let json_body = $body | to json
            let header_lines = $headers | each { |h| $"-H '($h)'" }
            
            let lines = [
                "curl -X POST",
                "-H 'Content-Type: application/json'"
            ] ++ $header_lines ++ [
                $"-d '($json_body)'",
                $url
            ]
            
            let formatted_cmd = $lines | str join " \\
  "
            print $formatted_cmd
            return
        } else if $curl {
            run-external "curl" ...$curl_cmd
        }
    } else {
        http post --allow-errors --content-type application/json --headers $headers $url $body
    }
}

# construct jsonrpc request
export def jsonrpc-request [method:string, params = [], id:int = 1] {
    { method: $method, params:$params, jsonrpc:"2.0", id:$id }
}

# run N concurrent jobs with timing and return statistics
export def timeit-par [n: int, closure: closure] {
    if $n <= 0 {
        error make { msg: "N must be positive" }
    }
    
    print $"Running ($n) parallel executions..."
    
    # Record start time for overall timing
    let start_time = date now
    
    # Use par-each to run timing measurements concurrently
    let times = 1..$n | par-each { |i|
        timeit { do $closure }
    }
    
    let total_time = (date now) - $start_time
    print $"Total execution time: ($total_time)"
    
    # Convert durations to nanoseconds for calculations
    let times_ns = $times | each { |t| $t / 1ns }
    
    # Calculate statistics
    let sorted_times = $times_ns | sort
    let count = $sorted_times | length
    let min_time = $sorted_times | first
    let max_time = $sorted_times | last
    let avg_time = $sorted_times | math avg
    let med_time = if ($count mod 2) == 0 {
        ($sorted_times | skip (($count // 2) - 1) | take 2 | math avg)
    } else {
        $sorted_times | skip ($count // 2) | first
    }
    
    # Return results in duration format
    {
        runs: $n,
        total_time: $total_time,
        min: ($min_time * 1ns),
        max: ($max_time * 1ns),
        avg: ($avg_time * 1ns),
        median: ($med_time * 1ns),
        speedup: (($avg_time * $n) / ($total_time / 1ns)),
        all_times: $times
    }
}

# Make a Routine from pipe input $in, and return a new Routine closure.
# A Routine is a job controller template with its own background jobs, and a param foreground job in the middle.
# 1. Start Routine backgournd jobs (defined by Routine); 
# 2. Run foreground job (passed in a param); 
# 3. FG job finishes successfully or with an error;
# 4. Terminate Routine BG jobs
# Routine terminates early if step 1 fails
#
# Example:
# ```
# let routine =  {
#     job spawn { anvil --port 9001 --chain-id 9001 --block-time 2 }
# } | make-routine "chain"
# do $routine {
#    print "this block defines the foreground job"
#    print "useful testing logic that requires an anvil chain running on port 9001"
# }
# # chain process is terminated regardless of the foreground job's success or failure
# ```
export def make-routine [
    name:string, # name of the routine
    cleanup?:closure # cleanup function to run after the routine finishes, defaults to `cleanup-routine` which kills a single job OR a list of job ids if applicable
]: closure -> closure {
    let bg = $in
    { |fg:closure|
        log info $"[routine: ($name)] starting"
        let jobReturn = do $bg
        try {
            do $fg
        } catch { |err|
            log error $"($err.name? | default $err)"
        }
        log info $"[routine: ($name)] finishing"
        if $cleanup == null {
            cleanup-routine $name $jobReturn
        } else {
            do $cleanup $name $jobReturn
        }
        log debug $"[routine: ($name)] cleaned up"
    }
}

export def cleanup-routine [name:string, return_values] {
    let jobIds = match ($return_values | describe) {
        "int" => [$return_values],
        "list<int>" => $return_values,
        _ => {
            log warning "No job ids detected in Routine return values"
            []
        }
    }
    $jobIds | each { |jb|
        log debug $"killing job: ($jb)"
        # ignore errors from `job kill`
        try { kill-job-processes $jb --name $name } catch { |e|
            log warning $"error killing job [($jb)]: ($e.msg)"
        }
    }
}

# Chain a list of Routines from left to right, where the left-most is run first, and the right-most last
# Return a new Routine closure.
# Example:
# ```
# let routine1 = { job spawn { anvil --port 9001 --chain-id 9001 --block-time 2 } } | make-routine "chain1"
# let routine2 = { job spawn { anvil --port 9002 --chain-id 9002 --block-time 2 } } | make-routine "chain2"
# let chained = chain-routines $routine1 $routine2
# do $chained {
#    print "useful testing logic that requires an anvil chain running on port 9001 and 9002"
# }
# # chain2 is cleaned up first, then chain1
# ```
# Example is for demo only. We can simply start multi chains in one Routine instead.
# Normally you'd want to only chain heterogenous routines, e.g. a chain and a db server.
export def chain-routines [...routines: closure]: nothing -> closure {
    $routines | reduce { |item, acc|
        { |fg: closure|
            do $acc { do $item $fg }
        }
    }
}

# Kill all processes associated with a job.
export def kill-job-processes [job_id: int, signal?:int = 15, --name:string = ""] {
    # kill all processes associated with a job
    let pids = job list | where id == $job_id | get pids | flatten | sort -r
    $pids | each { |pid| 
        kill-process $pid $signal --name $name 
    }
    # kill the job itself, which may already be terminated
    if (job list | where id == $job_id | length) > 0 {
        log debug $"killing job: ($job_id) ($name)"
        job kill $job_id
    } 
}

# Kill a process by PID and its descendants
# If the process is not killed after 10 attempts, log a warning.
export def kill-process [pid: int, signal?:int = 15, --name:string = ""] {
    # Get a process and all its descendants
    def get-procs [] {
        let descendants = get-descendants $pid
        let self = ps -l | where pid == $pid
        $self ++ $descendants | sort-by pid -r
    }
    # get immediate children of a process
    def get-children [pid: int]: nothing -> list<record> {
        ps -l | where ($it.ppid == $pid) 
    }
    # get all descendants of a process
    def get-descendants [pid: int]: nothing -> list<record> {
        mut descendants = []
        mut children = get-children $pid
        while ($children | length) > 0 {
            $descendants ++= $children
            $children = $children | each { |c| get-children $c.pid } | flatten
        }
        $descendants
    }

    let procs = get-procs
    log debug $"Killing root process: pid:($pid), name:($name), ($procs | length) related processes: \n($procs.command | str join (char newline))"
    if ($procs | length) == 0 {
        log warning $"Process may have terminated or not started. pid:[($pid)]:($name) not found"
        return
    } else {
        log debug $"Killing ($procs | length) processes related to pid [($pid)]:($name)"
    }
    mut attempt = 0
    let max_attempts = 5
    while $attempt < $max_attempts {
        safe-kill $procs $signal
        $attempt += 1
        sleep 500ms
        if (get-procs | length) == 0 {
            log debug $"Process ($pid) and its children killed"
            break
        }
    }
    if $attempt >= $max_attempts {
        log error $"Process ($pid) not killed after ($max_attempts) attempts"
    }
}

# Kill a list of processes safely.
def safe-kill [procs: list<record>, signal?:int = 15] {
    $procs | each { |p| 
        # ensure it's the same processes
        if (ps -l | where ($it.pid == $p.pid and $it.start_time == $p.start_time) | length) > 0 {
            try { kill -s $signal $p.pid } 
        }
    }
}

# Wait until a testing condition is met.
# Return true if the condition is met, false otherwise.
# The condition is a closure that returns a boolean, or throws an error if the condition is not met.
# The max_attempts is the maximum number of attempts to check the condition.
# The interval is the time to wait between attempts.
export def wait-until [
    testing_condition: closure, 
    max_attempts: int = 10, 
    interval: duration = 200ms
]: nothing -> bool {
    mut attempt = 0
    while $attempt < $max_attempts {
        sleep $interval
        let ready = try { 
            do $testing_condition 
        } catch { |e| 
            false 
        }
        if $ready {
            return true
        }
        $attempt += 1
    }
    false
}

# Wait until a worker closure returns a non-null result.
# Return the result if it is not null, otherwise return null.
# If the worker throws an error, return the error early.
# Expected output of the worker is one of the 3:
# 1. null: the result is not ready
# 2. error: abort the work and throw the error
# 3. result: the result is ready
# The max_attempts is the maximum number of attempts to check the result if no error is thrown.
# The interval is the time to wait between attempts.
export def wait-result [worker: closure, max_attempts: int = 10, interval: duration = 200ms] {
    mut attempt = 0
    while $attempt < $max_attempts {
        let next = $attempt + 1
        let result = try { do $worker } catch { |e| 
            if $next == $max_attempts {
                log error (view source $worker)
                error make $e
            }
        }
        if $result != null {
            return $result
        }
        sleep $interval
        $attempt = $next
    }
    return null
}