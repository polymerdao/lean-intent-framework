# Test Commands

Test and build commands for the lean-intent-framework project.

- `near/polymer-near` is our own repo
- `near/mpc` is the Near MPC we depend on

## Show Available Commands

```bash nmake-help
cd near && nmake
```

## NEAR Polymer Contract Build

```bash test-near-build
cd near && nmake build
```

## NEAR Polymer Contract Test

```bash test-near-test
cd near && nmake test
```

## NEAR Polymer Contract Test (Verbose)

```bash test-near-test-verbose
cd near && nmake test --verbose
```

## NEAR Polymer Contract Test (Specific Pattern)

```bash test-near-test-pattern
cd near && nmake test test_settle
```

## NEAR MPC Contract Build

```bash test-mpc-build
cd near && nmake mpc build
```
