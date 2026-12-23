# FlowCode Documentation

User-facing specifications, roadmap, completion archive, feature matrix, and verification logs for **FlowCode**, the self-hosted native programming language for Flowork OS.

*(Contributor and AI agent workflow instructions live separately in [../skill/SKILL.md](../skill/SKILL.md).)*

## Index

| Document | Purpose |
|---|---|
| [REQUIREMENT.md](./REQUIREMENT.md) | **Mandatory developer prerequisites & install steps** (core host, QEMU, EDK2 OVMF, `nasm`, `gcc`, `node`, `rustc`/`cargo` + `wasm32`) |
| [ROADMAP.md](./ROADMAP.md) | **Open `[ ]` items only** (the 57 remaining inventory entries and open Phase 4–8 work) |
| [DONE.md](./DONE.md) | Completed milestones and 164 `Supported` features |
| [RELEASE_MANIFEST.md](./RELEASE_MANIFEST.md) | Active 8-binary SHA-256 manifest and verification summary |
| [TEST_RESULTS.md](./TEST_RESULTS.md) | Verification runs, conformance checks, and memory measurements |
| [FEATURE_MATRIX.md](./FEATURE_MATRIX.md) | Canonical 221-entry feature audit (`164` Supported · `0` Partial · `57` Deferred) |
| [FLOWCODE_V1_SPEC.md](./FLOWCODE_V1_SPEC.md) | FlowCode v1 language and standard-library contract |
| [RUNTIME_ABI_V1.md](./RUNTIME_ABI_V1.md) | `.flowc` (`FLWC` v1/v2) artifact wire format and VM runtime ABI |
| [NATIVE_ABI_V1.md](./NATIVE_ABI_V1.md) | Linux `x86_64` ELF64 W^X ABI, calling convention, and GC internals |
| [FFI_ABI_V1.md](./FFI_ABI_V1.md) | Draft opaque C embedding ABI declaration (not implemented) |
| [PORTABILITY_MATRIX.md](./PORTABILITY_MATRIX.md) | Target OS/arch syscall audit and WASM/ARM64/Windows porting matrix |
| [FREESTANDING_SPEC.md](./FREESTANDING_SPEC.md) | Bare-metal `@no_std` / `@kernel` specification (Phase 7D) |
| [SELF_HOSTING.md](./SELF_HOSTING.md) | Self-hosting fixed-point rebuild and verification guide |
| [THREAT_MODEL_V1.md](./THREAT_MODEL_V1.md) | Security scope, boundaries, and operational guidance |
| [IP_SHIELD_SPEC.md](./IP_SHIELD_SPEC.md) | Locked v1.0 execution blueprint for selective IP Shield & anti-clone protection (Phase 10) |

## Quick Verification

From `FLOW-CODE/`:

```sh
./bin/flow version
./bin/flow run examples/phase1/11-task-summary.flow
./bin/flow check examples/phase2/08-queues.flow --no-warnings
./bin/flow fmt examples/phase1/01-hello.flow --check
./bin/flow test examples/phase1/01-hello.flow --json
./bin/flow pkg pack examples/phase4/task_counter -o /tmp/app.flowpkg --name task_counter --version 0.1.0 --entry flowapp.toml --caps 12
./bin/flow pkg verify /tmp/app.flowpkg
./bin/flow freestanding examples/kernel/boot.flow /tmp/kernel.elf
sh scripts/verify.sh
python3 scripts/conformance.py
```

## Product Direction

1. **Daily native CLI & toolchain (`bin/`):** complete (`flow`, `flowc`, `flow_fmt`, `flow_test`, `flow_debug`, `flow_lsp`, `flow_pkg`, `flow_freestanding`).
2. **Desktop / GUI applications (Phase 4):** the native Slint host and task-counter package install/launch/restart/uninstall lifecycle are implemented and verified.
3. **Hardening & security (Phase 5):** integrate audited signatures into the shipped package toolchain, publish and observe AFL++ fuzz CI, and close aggregate memory limits.
4. **Portability, kernel, and backend (Phases 6–8):** implement self-hosted WASM/C embedding rather than relying on archived prototypes, then address the remaining packed-runtime features, kernel work, register allocation, and measured SIMD. GPU/distributed evaluation remains conditional on a concrete target and benchmark.

## Safety Note

FlowCode v1 is **not** a complete OS-level sandbox for untrusted programs. See [THREAT_MODEL_V1.md](./THREAT_MODEL_V1.md) for current bounds and [ROADMAP.md](./ROADMAP.md) for remaining hardening work.
