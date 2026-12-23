# FlowCode Roadmap (Open Work Only)

This document lists **only open `[ ]` items**. Completed milestones — including the self-hosted native toolchain (`flow`, `flowc`, `flow_fmt`, `flow_test`, `flow_debug`, `flow_lsp`, `flow_pkg`, `flow_freestanding`, `flow_wasm`), conservative mark-sweep GC, Phase 4 native host and verified task-counter package lifecycle, Phase 5.1–5.8 security primitives and headless package checks, Phase 5.4 audited Ed25519/trust-root signature verification helper protocol in `bin/flow_pkg` (Wave 36), Phase 6 C embedding runtime (`tools/ffi_runtime/`) and self-hosted WASM v1 backend (`compiler_fc/flow_wasm.flow` → `bin/flow_wasm`, plus Wave 32–36 bitwise/heap, `f64`, dynamic lists, `wasm_obj.*`, `wasm_map.*`, and mark-sweep `wasm_gc.*`), Phase 7D.1 (`@packed` + compile-time & runtime little-endian serialization), Phase 8 Wave 38 (`r13` loop fuel cache, `r14`/`r15` scalar `int` loop promotion, `flat_i64` contiguous buffers, SSE2 `paddq` reductions), Phase 9, Phase 10, Batch B1/B3/B4a/B4b/B5, Wave 29–37 (`#158` `rc.*` & `#160` `refcell.*`), freestanding fixed-address globals (`#005`), and **190 `Supported` inventory entries** — live in **[DONE.md](./DONE.md)**. Hosted AFL++ CI verification, Phase 5.2 multi-task limits, Phase 6.5 conditional GPU/distributed, Phase 7D.2 ring-3 preemption, and Phase 8 general-case optimization residuals remain open below.

- Verification & memory log: **[TEST_RESULTS.md](./TEST_RESULTS.md)**
- Canonical 221-entry matrix: **[FEATURE_MATRIX.md](./FEATURE_MATRIX.md)**
- System architecture: **[ARCHITECT.md](../ARCHITECT.md)**
- Contributor/agent workflow: **[skill/SKILL.md](../skill/SKILL.md)**

> **Checkbox rule:** only mark an item complete and move it to [DONE.md](./DONE.md) once implementation, documentation, and acceptance verification genuinely pass.

---

## Primary Priorities

1. **Close the 31 remaining inventory entries** (`0 PARTIAL` + `31 DEFERRED`) according to language, runtime, and OS priorities.
2. **Complete open items in Phases 5, 6, 7D.2, and 8** (Phases 4, 7D.1, 9, and 10 are complete and archived in [DONE.md](./DONE.md)).
3. **Advance Phase 8 (Native Backend Optimization)** to push runtime throughput, stack efficiency, and low-pause allocation toward top-tier systems performance while keeping binaries tiny and compile times fast.

---

## Phase 4 — Native GUI & Flowork OS Application Lifecycle

The protocol, worker, Slint schema, headless rendering, native Slint host, and task-counter package install/launch/restart/uninstall lifecycle are complete. The sample app controller validates the archive's exact capability mask and manifest's required `stdin`/`stdout` declarations before installation or launch; these preflight checks are not an OS sandbox.

## Phase 5 — Production Security, Hardening & Flowork OS Distribution (Execution Blueprint)

**Locked v1 defaults:** Linux `x86_64` initial distribution target · strict **default-deny** capability mask (`caps = 0` grants no fs/proc/env/net/ui privileges) · **crypto-agile `FLPK` signature block** (`alg_id` + `version` + variable `sig_len` trailing block, keeping unsigned v1 archives backward-compatible) · security digests = **256-bit cryptographic hash** (`SHA-256` or `BLAKE3`; `FNV-1a64` stays non-security corruption check only) · symmetric data encryption = **256-bit** (`ChaCha20-Poly1305` / `AES-256-GCM`) · **never** hand-roll unverified PQC math in `compiler_fc`.

**Target files:** `compiler_fc/main.flow` (`@cap_bit` L76, `@compile_source` L1349), `compiler_fc/native_x64.flow`, `compiler_fc/flow_pkg.flow` (`@cmd_pack` L281, `@load_and_verify` L429), `doc/FFI_ABI_V1.md`, `doc/THREAT_MODEL_V1.md`, `examples/phase4/task_counter/`.

- [ ] **Step 5.3 residual — Continuous coverage-guided fuzzing:** publish and review the first successful AFL++ QEMU-mode CI campaign on pull request, push, and scheduled runners; investigate any saved crash or hang before accepting the gate. The workflow file exists in this local checkout but is not present on the configured GitHub remote. Four 60-second local campaigns passed with zero crashes/hangs; retain the deterministic 220-case smoke harness as the fast local gate.
- [ ] **Step 5.2 (residual) — Aggregate multi-task memory limits (`native_x64.flow`, `doc/THREAT_MODEL_V1.md`):** add aggregate cross-task memory limits once multi-task concurrency (Batch B7) lands *(relative `openat2(RESOLVE_BENEATH)`, **full `FLOW_CONFINE_ABS=1` across all `fs.*` helpers** via shared `rt_path_confined` in Wave 21, opt-in per-task memory quotas, and synced `THREAT_MODEL_V1.md` live in [DONE.md](./DONE.md); keep `64 MiB` cap opt-in since `flowc` self-hosting peaks near `~481 MiB` RSS)*.
- [ ] **Step 5.4 note (hybrid PQC build):** audited `libsodium` Ed25519 + trust-root helper verification (`--pubkey`, `--trust`, `--verifier`, fail-closed, downgrade-resistant) is shipped and verified in `bin/flow_pkg` (Wave 36); hybrid ML-DSA-65 / SLH-DSA (`sig_alg_id=2/3`) requires building `tools/flpk_crypto/flowpkg_crypto.c` with `liboqs 0.17.0` on a host where `liboqs` is installed.

## Phase 6 — WebAssembly, C FFI & Portability (Execution Blueprint)

**Locked v1 defaults:** Primary web target = **browser WebAssembly** first (server backend remains native Linux `x86_64`) · Unavailable OS/host APIs return structured error code `ERR_UNSUPPORTED_CAP` (`-101` in `doc/ffi-c/flowcode_ffi.h`, `Result.Err("unsupported_capability:<name>")` in FlowCode). Both the C embedding runtime (`tools/ffi_runtime/flowcode_ffi.c` over `bin/flowc emit`) and the self-hosted WASM v1 core backend (`compiler_fc/flow_wasm.flow` → `bin/flow_wasm`, zero dependency on `archive/bootstrap-rust-stage0/`) are complete and verified.

**Target files:** `compiler_fc/flow_wasm.flow`, `doc/FFI_ABI_V1.md`, `doc/ffi-c/flowcode_ffi.h`, `tools/ffi_runtime/`, `examples/wasm_selfhosted/`, `examples/ffi-c/`, `examples/wasm/`, and the corresponding build/verification scripts.

- [ ] **Step 6.5 — Conditional GPU/distributed evaluation:** do **not** implement GPU/distributed backends until a concrete device target and measurable benchmark fixture are committed to the repo.

## Phase 7D — Flowork OS Bare-Metal Kernel Foundation (Execution Blueprint)

**Locked v1 defaults:** Primary first-boot format = **Multiboot2 ELF64** at `0x100000` (already emitted by `compiler_fc/flow_freestanding.flow`), followed by UEFI PE32+ as Step 7D.3 · Zero Linux syscalls (`0x0F 0x05` forbidden) · First boot asserts exact ASCII `"FloworkOS"` on `COM1 (0x3F8)` and VGA (`0xB8000`).

**Target files:** `compiler_fc/flow_freestanding.flow` (`@build_multiboot2_segment` L201, `@build_multiboot2_elf64` L274, `@compile_kernel_body` L346, `@main` L509), `examples/kernel/boot.flow`, `examples/kernel/io_probe.flow`, `doc/FREESTANDING_SPEC.md`.

- [ ] **Step 7D.2 (residual) — Kernel hardware intrinsics (`flow_freestanding.flow`):** full ring-3 preemption and bare-metal hardware drivers *(Waves 19–21 & 26 added 32 `nasm`/`objdump`-verified intrinsics including dynamic register-passed `cpu.lgdt_reg`/`lidt_reg`/`sgdt_reg`/`sidt_reg`/`invlpg_reg`, `cpu.rdmsr_reg`/`wrmsr_reg`, `cpu.iretq_frame`, and overflow/bounds-checked `ptr.add_checked` in [DONE.md](./DONE.md); Step 7D.1 `@packed` layout + runtime masking/sign-extension + little-endian buffer read/write helpers completed in Waves 27, 29 & 30)*.

## Phase 8 — Native Backend Optimization & Performance Parity (Execution Blueprint)

Goal: preserve FlowCode's **tiny static binaries**, **fast cold startup**, and **fast compilation** while closing the CPU throughput and latency gap against optimizing ahead-of-time systems compilers.

**Target files:** `compiler_fc/main.flow` (`@compile_source` L1349), `compiler_fc/native_x64.flow` (`@emit_rt_gc_alloc` L10155, `@compile_flowc_to_elf64_with_source` L10263), `scripts/gen-flowc.py`, `doc/TEST_RESULTS.md`.

- [ ] **Step 8.3 (residual) — Loop-invariant hoisting & full SSA IR (`native_x64.flow`):** loop-invariant code motion and full SSA IR *(Waves 13–15, 20, 22, 26, & **38** peephole, in-place RMW `add/sub qword [rbp+disp32]`, register-to-register/imm `r14`/`r15` 4-op fusions, `r13` fuel caching, constant folding, `ConstInt+Neg`, self-assign elimination, `StoreLocal+LoadLocal` fusion, compact `push imm8/imm32`, safe DCE, `Jump(ip+1)` skip, intra-block integer constant propagation, `r12` LoopCount register caching, and peephole-fused leaf inlining live in [DONE.md](./DONE.md))*.
- [ ] **Step 8.4 (residual) — General linear-scan register allocator (`native_x64.flow`):** extend register allocation across general locals and multi-loop/cross-call functions while preserving GC conservative root scanning invariants *(Wave 22 added `r12` LoopCount counter caching; **Wave 38** added `r13` fuel-counter register caching and `r14`/`r15` promotion for top-2 hot scalar `int` locals in clean non-nested pure loops, cutting `int_sum` **`20.73 → 16.03 ms`** (`-22.7%`) and `mix_loop` **`23.42 → 21.67 ms`** (`-7.5%`); general cross-function linear-scan regalloc remains open)*.
- [ ] **Step 8.6 (residual) — Automatic SoA layouts & compiler-managed flat collections (`main.flow` / `native_x64.flow`):** automatic SoA field layouts for hot struct batches and replacing pointer-chasing `collections` lists when element type is proven unboxed *(Wave 27 completed escape analysis for unboxed local structs; **Wave 38** shipped contiguous GC-managed `flat_i64` buffers (`new`, `zeros`, `len`, `get`, `set`, `push`, `fill`, `sum_scalar`, `sum`, `add_into`, `dot`), **`3.83×` faster** than `collections.sum` on `200k × 50`; see [DONE.md](./DONE.md) & [TEST_RESULTS.md](./TEST_RESULTS.md))*.
- [ ] **Step 8.8 (residual) — General loop auto-vectorization & AVX2 evaluation (`native_x64.flow`):** compiler-emitted SIMD for arbitrary contiguous numeric loops and AVX2/runtime-dispatch evaluation *(**Wave 38** shipped nasm-verified **SSE2** 4× unrolled `paddq` `flat_i64.sum` — **`1.96×` faster** L2-resident `16k × 2000` (`31.37 → 16.01 ms`) and **`1.21×` faster** 8 MB DRAM-bound `1M × 50` (`52.07 → 43.15 ms`) — plus SSE2 `flat_i64.add_into` (`88.67 ms` for `20 × 1M` elements))*.

---

## Locked Cross-Cutting Defaults (No Re-Debate Required)

| Topic | Reference | Locked v1 Choice |
|---|---|---|
| Primary bare-metal boot target | Phase 7D | **Multiboot2 ELF64** at `0x100000` first; UEFI PE32+ follows as Step 7D.3 |
| Initial target triple & distribution | Phase 5 | **Linux `x86_64`** only for initial Flowork OS release; ARM64/Windows deferred to Phase 6 audit |
| Primary web target | Phase 6 | **Browser WebAssembly** first; unavailable OS APIs return `ERR_UNSUPPORTED_CAP` (`-101`) |
| Language expansion order v2+ | `#016–019`, `#025`, `#106–107`, `#111–112` | (1) Tuples/pairs → (2) lazy iterators → (3) closures → (4) user generics/traits & methods |
| Concurrency & networking | `#162–173`, `#182–184` | Message-passing worker lanes (aligned with Phase 9) before shared-memory locks; capability-gated sockets with mandatory timeouts |
| Anti-freeze budget policy | Phase 9 | **Hybrid** (`auto-stop` exit `98` background/untrusted, pause hook UI); `10_000_000` steps batched per `1024`; `64 MiB` task arena; `@turbo` opt-in |
| Hybrid execution & memory layout | Phases 8 & 9 | Monolithic default for small/stateful/locked work; lock-free worker lanes (`<= cpu_cores`) for independent heavy CPU & I/O; contiguous flat arrays / SoA over pointer chasing |
| IP Shield release defaults | Phase 10 | `--release` strips only; `--shield` enables ARX string encryption, `SplitMix64` polymorphism, Fisher-Yates `@shield` micro-VM, self-hash exit `97`, watermark, `.flowi` stubs (anti-clone only — **not** data encryption) |
| Quantum & supercomputer readiness | Phase 5 | Crypto-agile `alg_id` + variable `sig_len`; **SHA-256/BLAKE3** for security digests; **256-bit** symmetric + **Argon2id**; Hybrid **Ed25519 + ML-DSA/SLH-DSA** & **X25519 + ML-KEM** via audited C FFI + NIST KAT vectors |

---

## Gate Checklist Before Closing Any Item

- [ ] **Never assume or fabricate:** verify every symbol, line number, hash, and test output by actually running the command (`scripts/verify.sh`, `scripts/conformance.py`, `readelf`, `cmp`, `qemu-system-x86_64`).
- [ ] For every `PARTIAL` or `DEFERRED` entry opened for implementation: lock syntax/API, types and errors, capabilities, runnable example under `examples/`, and positive/negative tests; update `doc/FEATURE_MATRIX.md` in the same commit/turn.
- [ ] For every compiler change in `compiler_fc/main.flow` or `compiler_fc/native_x64.flow`: regenerate `compiler_fc/flowc.flow` via `python3 scripts/gen-flowc.py`, run double fixed-point rebuild (`cmp /tmp/flowc_new1 /tmp/flowc_new2`), and update `bin/SHA256SUMS` + `doc/RELEASE_MANIFEST.md`.
- [ ] For every measurable feature or optimization: compare equivalent workloads (identical output verified before timing) and record median/mean and environment in [TEST_RESULTS.md](./TEST_RESULTS.md).
- [ ] Before closing any milestone: confirm `env -i PATH=/usr/bin:/bin sh scripts/verify.sh` (`12/12` PASS), `python3 scripts/conformance.py` (`FLOWCODE_CONFORMANCE=PASS`), `./bin/flow fmt examples/phase1/01-hello.flow --check`, and `./bin/flow test examples/phase1/01-hello.flow --json`.

---

## 31 Remaining Inventory Entries (`0 PARTIAL` · `31 DEFERRED`)

Paired 1:1 with the **190 completed entries** in [DONE.md](./DONE.md) (`190 + 31 = 221` unique sequential IDs, synchronized with [FEATURE_MATRIX.md](./FEATURE_MATRIX.md)).

### Mandatory Execution Order & File Mapping (Prevent Wrong Assumptions)

Do **not** implement entries out of dependency order. Always follow these 4 remaining cohesive batches, implementing in `compiler_fc/main.flow` + `compiler_fc/native_x64.flow` (then `python3 scripts/gen-flowc.py` + double rebuild) and updating `doc/FEATURE_MATRIX.md` + `scripts/conformance.py`:

| Batch | Entry IDs | Target Area | Implementation Prerequisite |
|---|---|---|---|
| **B4 — Language Core v2+** | `025` | Move closures *(fixed-address kernel globals `005`, B4a `004`/`018`/`034`/`045–047`, B4b `016`/`017`/`020`/`023`/`043`, Wave 29 `019`, and Wave 30 Batch B5 `106`/`107`/`111`/`112` completed)* | Keep v1 `.flowc` backward-compatible |
| **B6 — Memory, Traits & Attrs** | `091`, `101`, `131`, `152`, `159`, `191–195` | Refs/borrows, `Drop`, `Arc`, operators *(Wave 29 completed `153`, `154`, `197`, `199`; Wave 31 completed `156`, `202`, `203`; Wave 34 completed `148` `mem.clone_*`, `157` `box.*`; Wave 37 completed `158` `rc.*`, `160` `refcell.*`)* | Keep Safe Core GC intact unless explicit ownership mode is locked |
| **B7 — Concurrency & Networking** | `162–163`, `166–168`, `170–173` | OS threads/channels/sync *(Wave 29 completed `165`; Wave 30 completed `164`; Wave 34 completed `169` hardware `atomic.*`; Wave 35 completed `182–184` loopback TCP/UDP sockets)* | Align scheduler & cancellation with **Phase 9** worker lanes & thread-safe GC |
| **B8 — FFI, Raw & Fatal Recovery** | `026–030`, `214–219` | `async`, FFI syntax, raw pointers (`unsafe`/kernel), `catch_fatal` *(Wave 32 completed `213`; Wave 33 completed `211`, `220`; Wave 34 completed `212` `os_str.*`)* | Keep raw memory strictly outside Safe Core (confined to `@kernel`/`unsafe`) |

- [ ] `DEFERRED` 025 — Force anonymous functions (closures) to capture outer bindings by move (deferred: function values, capture, and ownership semantics absent)
- [ ] `DEFERRED` 026 — Take references inside pattern matching (deferred: pattern ref-binding contract unavailable)
- [ ] `DEFERRED` 027 — Permit unchecked low-level memory operations (deferred: raw memory is excluded from safe core)
- [ ] `DEFERRED` 028 — Define and await asynchronous functions (deferred: scheduler/future/cancellation semantics absent)
- [ ] `DEFERRED` 029 — Call foreign language code via FFI (e.g., C) (deferred: FFI ABI and host capability boundary not yet exposed in language syntax)
- [ ] `DEFERRED` 030 — Mark behavior objects for dynamic dispatch (deferred: trait-object/dynamic dispatch model absent)
- [ ] `DEFERRED` 091 — Take immutable or mutable references to values (deferred: runtime lacks reference types and lifetime tracking)
- [ ] `DEFERRED` 101 — Borrow, mutably borrow, or move collection elements (deferred: borrow checker, move rules, and borrow lifetimes unspecified)
- [ ] `DEFERRED` 131 — Borrow the payload inside `Option`/`Result` (deferred pending reference/borrow model)
- [ ] `DEFERRED` 152 — Explicitly drop a value early (deferred: memory is managed by the FlowCode runtime GC without source-level deterministic drop)
- [ ] `DEFERRED` 159 — Atomic multi-thread reference counting API (`Arc`) (deferred: no cross-thread ownership model)
- [ ] `DEFERRED` 162 — Spawn a new thread returning a handle (deferred: thread-safe GC, ownership, cancellation, and shutdown contracts absent)
- [ ] `DEFERRED` 163 — Join a thread and retrieve its result (deferred: lifecycle prerequisites pending)
- [ ] `DEFERRED` 166 — Mutual exclusion lock (`Mutex`) (deferred: thread-safe GC & ownership/poisoning contract pending)
- [ ] `DEFERRED` 167 — Reader-writer lock (`RwLock`) (deferred: ownership/reentrancy contract pending)
- [ ] `DEFERRED` 168 — Inter-thread channel (deferred: backpressure/cancellation contract pending)
- [ ] `DEFERRED` 170 — Thread-safe write-once global cell (deferred: init/failure contract pending)
- [ ] `DEFERRED` 171 — Thread-safe lazy global initialization (deferred: cycle/failure contract pending)
- [ ] `DEFERRED` 172 — Thread barrier synchronization (deferred: barrier lifecycle contract pending)
- [ ] `DEFERRED` 173 — Condition variable signaling (deferred: lost-wakeup/cancellation contract pending)
- [ ] `DEFERRED` 191 — Custom destructor on scope exit (`Drop`) (deferred: ownership/drop-order contract absent)
- [ ] `DEFERRED` 192 — Overload dereference behavior (deferred: no smart-pointer/reference types)
- [ ] `DEFERRED` 193 — Cross-thread sendability marker trait (deferred: no thread execution model)
- [ ] `DEFERRED` 194 — Cross-thread shared-reference marker trait (deferred: no concurrency/shared-ref model)
- [ ] `DEFERRED` 195 — Operator overloading for `+`, `-`, `*`, `/`, and `[]` (deferred: operator resolution/coherence contract absent)
- [ ] `DEFERRED` 214 — Create null raw pointer (deferred: raw pointers disallowed in safe core)
- [ ] `DEFERRED` 215 — Read/write raw memory addresses (deferred: raw memory disallowed in safe core)
- [ ] `DEFERRED` 216 — `memmove` / `memcpy` equivalents (deferred: raw memory disallowed in safe core)
- [ ] `DEFERRED` 217 — Raw bit reinterpretation (`transmute`) (deferred: excluded from safe core)
- [ ] `DEFERRED` 218 — Memory pinning primitive (deferred: async foundation absent)
- [ ] `DEFERRED` 219 — Catch fatal runtime errors without terminating process (deferred: no `catch_fatal` runner contract)
