# Stage 0 Rust Bootstrap Archive (`bootstrap-rust-stage0`)

Archived on 2026-12-21 with project owner approval after the zero-Rust native
FlowCode toolchain (`FLOW-CODE/bin/`) passed `verify-zero-rust.sh` (`11/11`) and
`conformance-zero-rust.py` (`61/61` differential parity + `138/138` supported
feature conformance checks) under `env -i PATH=/usr/bin:/bin`.

Active `FLOW-CODE/` root no longer contains `Cargo.toml`, `Cargo.lock`, `src/`,
`tests/`, `benches/`, or `target/`. All daily operations (`build`, `run`, `check`,
`emit`, `fmt`, `test`, `debug`, `pkg`, `lsp`, `freestanding`) run purely on
`FLOW-CODE/bin/flow`.

## Archive Contents
- `Cargo.toml`
- `Cargo.lock`
- `src/` (22 historical Rust source files)
- `tests/` (26 historical Rust test files)
- `benches/` (37 historical Rust benchmark files)
- `flowcode` (historical Stage 0 Rust release binary, kept only for archival differential checks)

## Tagging in Git (when connected to a Git repository)
No `.git` metadata was present in this workspace container when archiving.
Once pushed/imported into Git:

```sh
git tag -a bootstrap-rust-stage0 -m "Archive Stage 0 Rust bootstrap reference"
```

## Restoring Stage 0 Rust (emergency reference only)
```sh
mv FLOW-CODE/archive/bootstrap-rust-stage0/Cargo.toml FLOW-CODE/
mv FLOW-CODE/archive/bootstrap-rust-stage0/Cargo.lock FLOW-CODE/
mv FLOW-CODE/archive/bootstrap-rust-stage0/src FLOW-CODE/
mv FLOW-CODE/archive/bootstrap-rust-stage0/tests FLOW-CODE/
mv FLOW-CODE/archive/bootstrap-rust-stage0/benches FLOW-CODE/
```
