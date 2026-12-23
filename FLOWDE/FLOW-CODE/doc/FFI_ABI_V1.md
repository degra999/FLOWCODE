# FlowCode C Embedding ABI v1 (Draft)

> **Status: declaration only; not implemented.** [flowcode_ffi.h](./ffi-c/flowcode_ffi.h) declares a proposed opaque-handle ABI, but this repository has no current FlowCode runtime library implementing these symbols. The previous Rust implementation is preserved under `archive/bootstrap-rust-stage0/` and is not part of the self-hosted toolchain. Do not treat the declarations below as callable API or claim that external hosts can run `.flowc` through this interface.

## Proposed Contract (Not Yet Enforced)

1. **Opaque handles only:** Callers hold `FlowEngineHandle *` and never inspect AST, internal `Value`, `IrModule`, or VM stack layouts.
2. **Ownership & lifetimes:**
   - `flow_engine_new_from_artifact` allocates an engine handle and stores it in `*out_handle` on `FLOW_STATUS_OK`. Callers release it exactly once via `flow_engine_free(handle)`.
   - `flow_engine_call_main` populates caller-provided `FlowCBuffer` structs (`stdout`/`stderr`). Callers release each buffer exactly once via `flow_buffer_free(buf)`.
   - `flow_engine_last_error` returns a borrowed NUL-terminated UTF-8 string valid until the next call on `handle` or `flow_engine_free(handle)`.
3. **Default-deny capabilities:** Process execution (`sys.run`) is not exposed through this v1 C ABI entry point. `stdout`, `stderr`, `clock`, and `filesystem` are individually opt-in booleans, and `step_budget == 0` defaults to `1_000_000`.
4. **Error mapping:** All invalid pointers, invalid UTF-8 paths, malformed `.flowc` artifacts, capability denials, runtime errors, cancellations, and step-budget exhaustion map to `FlowCStatus` without unwinding across the C boundary. Unavailable OS/host capabilities on web/sandboxed targets return `FLOW_STATUS_UNSUPPORTED_CAP` (`-101`, mapped to `Result.Err("unsupported_capability:<name>")` in FlowCode).
5. **Threading & re-entrancy:** A single `FlowEngineHandle *` must not be invoked concurrently from multiple threads without external synchronization. Hosts may safely create separate handles per worker thread.
6. **Relation to inventory items (`#202`, `#203`, `#211–213`):**
   - Language-level `#[repr(C)]`, `#[no_mangle]`, `CStr`, `OsStr`, and raw C primitive declarations remain outside safe FlowCode v1 syntax.
   - This proposed host ABI does not implement language-level foreign-function calls.

## Separate C Interoperability Examples

The examples under `examples/ffi-c/` demonstrate a Rust host calling a small C math library; they do not embed or call FlowCode. The separate `tools/flpk_crypto/` test harness uses audited C libraries (`libsodium 1.0.18` + `liboqs 0.17.0`) to exercise package-signature and cryptographic primitives; it is not wired into `bin/flow_pkg`:
- `sig_alg_id = 1`: **Ed25519** (`crypto_sign_ed25519_*`, verified against RFC 8032 Section 7.1 Tests 1 & 2).
- `sig_alg_id = 2`: **Hybrid Ed25519 + ML-DSA-65 (FIPS 204)**.
- `sig_alg_id = 3`: **Hybrid Ed25519 + SLH-DSA-pure-SHA2-128s (FIPS 205)**.
- Symmetric / KDF / KEM: **ChaCha20-Poly1305-IETF (256-bit)**, **Argon2id**, and **Hybrid X25519 + ML-KEM-768 (FIPS 203)**.
- Constant-time / cleanup rules: all comparisons use `sodium_memcmp()` and all secret buffers are cleared via non-elidable `sodium_memzero()`. Native `@const_time` code generation is implemented; see [DONE.md](./DONE.md). The standalone crypto harness is still not integrated with the shipped package tool.
