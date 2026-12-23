# FlowCode WebAssembly Bridge (`examples/wasm`)

> **Status: archived-stage0 experiment, not part of the self-hosted FlowCode toolchain.** This bridge depends on the historical Rust implementation in `archive/bootstrap-rust-stage0/`. It does not compile or embed `compiler_fc/` and should not be presented as the production FlowCode compiler or runtime.

Builds a standalone `.wasm` module (`flowcode_wasm.wasm`) from the archived Rust compiler and stack VM. It has no external Rust crate dependencies beyond that local archived crate.

## Build & Run

```sh
rustup target add wasm32-unknown-unknown
cargo build --manifest-path examples/wasm/Cargo.toml --target wasm32-unknown-unknown --release
node examples/wasm/run.mjs
```

## Sandbox Policy

The WASM bridge allows in-memory stdout/stderr capture only; `fs.*`, `sys.run`, `io.ask`, `sys.now`, `sys.wait`, and `sys.args` are rejected with status `5` (`CapabilityDenied`).
