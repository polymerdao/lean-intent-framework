# nmake cmd

A cmd similar to make, but powered by Nushell for readability & maintainability.

All other cmds assume `nmake` is set up correctly.

## how to run `nmake`

Put following script in a file named `nmake` and place it under your $PATH

```nu
#!/usr/bin/env -S nu --stdin

export def --wrapped main [ ...args: string] {
    if $args.0? != 'help' {
        nu -c $'overlay use --prefix make.nu; make ($args | str join " ")'
    } else {
        nu -c $'overlay use --prefix make.nu; help make ($args | skip 1 | str join " ")'
    }
}
```

Once `nmake` is set up, you can run cmds in `make.nu` simply by adding make targets, eg. `nmake build`, `nmake test --verbose`
