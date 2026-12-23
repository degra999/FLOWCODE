# FlowCode Architecture Specification

This document is the authoritative technical architecture reference for **FlowCode**, a self-hosted native programming language and x86-64 toolchain built for **Flowork OS**. It details every subsystem, compiler source module, binary artifact, wire format, runtime ABI, memory manager, security boundary, and verification gate in the active repository.

For a user-facing overview and quick start, see [README.md](./README.md).

---

## 1. High-Level System Architecture

```text
                           FlowCode Source (.flow)
                                     |
                                     v
                         +------------------------+
                         |  bin/flow (CLI driver) |
                         +------------------------+
                           |   |   |   |   |   |
        +------------------+   |   |   |   |   +---------------------+
        |                      |   |   |   |                         |
        v                      v   |   v   v                         v
+---------------+   +-----------+  |  +-----------+        +-------------------+
|  bin/flowc    |   | flow_fmt  |  |  | flow_lsp  |        | flow_freestanding |
| Self-Hosted   |   | Formatter |  |  | JSON-RPC  |        | @no_std /         |
| Compiler + GC |   +-----------+  |  | stdio LSP |        | @kernel          |
+---------------+                  |  +-----------+        +-------------------+
   |         |                     v                          |             |
   |         |               +-----------+                    v             v
   |         |               | flow_test |             Multiboot2 ELF64   --flat
   |         |               | #[test] & |             (0xE85250D6, 0     raw bin
   |         |               | --json    |              OS syscalls)
   |         |               +-----------+
   |         |
   |         +-------------------------------+
   v                                         v
FLWC v1/v2 Bytecode (.flowc)       Static W^X Linux x86-64 ELF64
   |                                  (PT_LOAD R E + PT_LOAD R W,
   v                                   direct Linux syscalls,
bin/flow_debug                         conservative mark-sweep GC)
(info, disasm, VM runner,                    |
 interactive bt/locals debugger)             v
                                     bin/flow_pkg (FLPK v2; v1 compatibility)
                                     (pack, inspect, verify, unpack)
```

### Design Pillars

1. **Zero runtime dependencies:** Every binary in `bin/` is a static two-segment W^X Linux `x86_64` ELF64 executable (`ET_EXEC`, `EM_X86_64`) with no dynamic linker, no `DT_NEEDED`, and no external libc dependency.
2. **Self-hosted fixed point:** `bin/flowc` compiles its own merged source (`compiler_fc/flowc.flow`, `1,976,098` B) into a byte-identical binary (`1,240,429` B).
3. **Explicit capabilities & failure semantics:** Side effects flow through explicit standard-library modules (`io`, `fs`, `sys`, `debug`). Errors and absence are represented explicitly via `Option<T>` and `Result<T, E>` with `| propagate` or lazy fallbacks.
4. **Strict freestanding isolation:** Hardware intrinsics (`port.*`, `mmio.*`, `cpu.*`) and fixed-address `@global` bindings exist exclusively inside `flow_freestanding`; hosted OS modules and syscalls are rejected at compile time. Global bindings alias caller-selected physical addresses and do not allocate or validate the kernel memory map.
5. **Deterministic outputs:** `.flowc` (`FLWC` v1/v2), formatted source (`flow_fmt`), and `.flowpkg` (`FLPK` v2 with v1 compatibility) use canonical encoding/order and integrity checks.

---

## 2. Active Repository & Module Inventory

### 2.1 Self-Hosted Sources (`compiler_fc/`, total `76,282` lines)

| File | Lines | Size (B) | Responsibility |
|---|---:|---:|---|
| `compiler_fc/flow.flow` | 243 | 14,170 | Unified CLI dispatcher (`bin/flow`); resolves sibling tools and routes compiler, formatter, test, debugger, package, LSP, and freestanding commands. |
| `compiler_fc/flowc.flow` | 34,454 | 1,976,098 | Merged self-hosted compiler (`main.flow` + `native_x64.flow`) generated via `scripts/gen-flowc.py`. |
| `compiler_fc/main.flow` | 10,590 | 714,883 | Lexer, indentation-aware parser, module loader, type checker, compile-time preprocessing, and deterministic `FLWC v1`/`v2` bytecode emitter. |
| `compiler_fc/native_x64.flow` | 23,306 | 1,243,305 | Native Linux `x86_64` ELF64 machine-code backend, runtime/GC emitter, optimization passes, and execution-budget support. |
| `compiler_fc/flow_fmt.flow` | 288 | 8,854 | Deterministic 4-space indentation formatter. |
| `compiler_fc/flow_test.flow` | 267 | 9,840 | Native test runner for `#[test]` and `@test_*` functions. |
| `compiler_fc/flow_debug.flow` | 3,184 | 232,743 | `.flowc` inspector, disassembler, VM, interactive debugger, and symbolication. |
| `compiler_fc/flow_lsp.flow` | 1,419 | 60,438 | Zero-dependency JSON-RPC 2.0 Language Server over stdio. |
| `compiler_fc/flow_pkg.flow` | 985 | 35,138 | Deterministic `FLPK` v2 packager with SHA-256, crypto-agile signature slot, legacy v1 compatibility, and path guards. |
| `compiler_fc/flow_freestanding.flow` | 1,546 | 70,826 | Freestanding `@no_std` / `@kernel` compiler for Multiboot2, PVH, UEFI PE32+, raw `--flat`, and fixed-address globals. |

### 2.2 Prebuilt Release Toolchain (`bin/`, total `1,634,331` B)

| Binary | Size (B) | SHA-256 |
|---|---:|---|
| `bin/flow` | 17,819 | `2f85256b37878a56ba9115fb6cec2878a0cf25b1e7d91d09d06f1333f4733fc3` |
| `bin/flowc` | 1,240,429 | `cca83f85b50f2545180bfd3de0262d84ef0f9ce17bcc9030f25ad734ead89486` |
| `bin/flow_fmt` | 17,227 | `9c1a91ff8c708f0356b98e3d61413076552335c79a328933744d8eaae268c405` |
| `bin/flow_test` | 25,147 | `e6e3926febaacf114d0e71bb4faf0d83918cf5e8ad0e9fe7054acec016568a9e` |
| `bin/flow_debug` | 146,241 | `651fd35c5d4455e439b63ab67f81179a046b517407b3b293010bab81f41e872a` |
| `bin/flow_lsp` | 60,837 | `0e10ca801f13148055fe570514756a39d65b2b917205b5d0d1465d86190329b0` |
| `bin/flow_pkg` | 50,471 | `7125dd709db455a67ac623582ccaa88d88470f567d031647b1d6d5ba9b0cc163` |
| `bin/flow_freestanding` | 76,160 | `5a389258670293a3e8df382ea8b629badd6efd2af092062f6ebf322950c391d3` |

Checksums are verified continuously against `bin/SHA256SUMS`.

### 2.3 Supporting Directories

| Directory | Role |
|---|---|
| `examples/` | Runnable validation programs: `phase1/` (11 files), `phase2/` (50 `.flow` files + `50-module-import-alias/`), `phase3/01-enum-match.flow`, `phase4/task_counter/` (Flowork OS manifest, `.slint` UI, FlowCode NDJSON worker, and Node bridge), `phase4/task_counter_host/` (pinned Rust/Slint host plus verified per-user package install/launch/uninstall controller), `kernel/` (`boot.flow`, `io_probe.flow`), plus isolated `wasm/` and `ffi-c/` interoperability experiments. |
| `scripts/` | `verify.sh` (12-gate toolchain suite), `conformance.py` (74 examples + `164/164` Supported matrix coverage), `bench.sh` (5-workload native benchmark baseline), `fuzz_smoke.py` (220-case deterministic harness), `fuzz_afl.py` (four AFL++ QEMU-mode parser campaigns), `gen-flowc.py`, `measure-memory.sh`, and `push-github.sh`. |
| `.github/workflows/` | Local `fuzz.yml` source defines deterministic smoke and scheduled/push/PR AFL++ QEMU-mode campaigns with artifact upload. Hosted GitHub Actions execution is not yet verified, and the workflow has not been confirmed present on the remote repository. |
| `doc/` | English user-facing specifications, `ROADMAP.md` (open items only), `DONE.md`, `RELEASE_MANIFEST.md`, `FEATURE_MATRIX.md` (221 entries), `TEST_RESULTS.md`, `FREESTANDING_SPEC.md`, `SELF_HOSTING.md`. |
| `skill/` | Agent and contributor execution playbook (`SKILL.md`, `RULES.md`, `HANDOFF.md`) separated from user-facing docs. |
| `editors/vscode/` | VS Code TextMate grammar, indentation rules, and commands invoking `bin/flow`. |
| `dashboard/` | Standalone local developer explorer web UI & Express backend bound to `127.0.0.1`. |
| `tools/upload/` | Auxiliary repository handoff and upload scripts. |
| `archive/` | Frozen historical bootstrap snapshot and legacy records (excluded from active build/runtime). |

The task-counter native host in `examples/phase4/task_counter_host/` compiles the app's `ui/app.slint` with Slint `1.19.1`, runs a separately compiled FlowCode worker, and exchanges one request/response at a time over NDJSON on stdin/stdout. Worker errors are rendered in the window; closing the window or selecting **Close** stops the UI event loop, sends `shutdown`, and waits up to two seconds for graceful worker exit before reporting a forced stop.

---

## 3. Compilation Pipeline (Source → Artifact → Native ELF64)

1. **CLI Routing (`bin/flow`):** Parses subcommand, validates argument presence, and invokes the sibling tool inside `bin/`.
2. **Module Loading (`flowc`):** Resolves local `.flow` imports relative to the entry project directory, rewrites `use module as alias` references, rejects import cycles and private (`_`-prefixed) member references.
3. **Lexing & Parsing:** Converts UTF-8 source into positioned tokens with significant 4-space indentation blocks (`INDENT`/`DEDENT`), string interpolation segments (`$id`), struct/enum declarations, pipelines (`->`), and `#[test]` attributes.
4. **Static Checking & Diagnostics:** Validates symbol scopes, immutability, function/stdlib signatures, `#Enum`/`match` exhaustiveness and duplicate-arm absence, and emits non-fatal unused-result warnings (`--no-warnings` suppresses warnings only, never errors).
5. **Deterministic Bytecode Emission (`FLWC` v1/v2):** Emits `FLWC v1` for enum-free programs and `FLWC v2` (adds `enums` table and opcodes `39..41`) when enums are declared. All counts and tables are ordered deterministically with zero timestamps or host paths.
6. **Two-Pass Native Type Pre-Pass (`native_x64.flow`):** Runs two inference passes across `Call` and callback opcodes (`32..=37`) to populate `en_field_tys`, `st_field_tys`, `fn_ret_tys`, and `fn_param_tys` without altering the `.flowc` wire format.
7. **x86-64 Codegen & Linkless ELF64 Emission:** Emits machine code directly into a flat RX buffer, resolves packed `list<int>` fixups via bottom-up stable merge sort + dedup + linear merge (`O(P log P + N)`), attaches the conservative mark-sweep GC runtime helpers, and writes a two-segment static W^X ELF64 executable (`chmod 0755`).

---

## 4. `.flowc` (`FLWC` v1/v2) Binary Wire Format

All multi-byte integers are **little-endian**. Detailed contract: [doc/RUNTIME_ABI_V1.md](./doc/RUNTIME_ABI_V1.md).

- **Header (16 bytes):** `magic` (`"FLWC"`), `format_version` (`u16`: `1` or `2`), `abi_version` (`u16`: `1`), `capabilities` (`u32` bitmask `0..=6`), `entry` (`u32` function index).
- **Tables (canonical order):**
  1. `strings`: `u32 count`, UTF-8 byte-length-prefixed strings.
  2. `constants`: `u32 count`, tagged (`0=Unit`, `1=Int(i64)`, `2=Float(f64)`, `3=Bool(u8)`, `4=String`).
  3. `structs`: `u32 count`, `(name, field_names[])`.
  4. `enums` *(v2 only)*: `u32 count`, `(name, variants[(name, field_count)])`.
  5. `functions`: `u32 count`, `(name, param_count, local_count, local_names[], instructions[], spans[])`.
- **Trailer (8 bytes):** FNV-1a64 checksum (`offset=0xcbf29ce484222325`, `prime=0x0100000001b3`) over bytes `0..end-8` (accidental corruption detection only, not cryptographic authentication).
- **VM & Debugger Coverage (`bin/flow_debug`):** Executes `FLWC` v1/v2 including arithmetic/control flow, list/struct/enum (`5, 7, 39..41`), `Option`/`Result` (`23..30`), `Propagate` (`31`), `LoopEachInit`/`LoopEachNext` (`20..21`), `text.*`, `math.*`, and `collections.*`, plus interactive `backtrace` and `locals` inspection.

---

## 5. Native Linux x86-64 ELF64 ABI & Conservative GC

Detailed contract: [doc/NATIVE_ABI_V1.md](./doc/NATIVE_ABI_V1.md).

### 5.1 W^X Segment Layout

| Program Header | Flags | Virtual Address | Contents |
|---|---|---|---|
| `PT_LOAD #1` | `PF_R \| PF_X` | `0x40_0000` | ELF64 header (64 B) + 2 PHDRs (112 B) + machine code + immutable rodata/string descriptors. Never writable. |
| `PT_LOAD #2` | `PF_R \| PF_W` | `page_align_up(0x40_0000 + rx_size)` | Zero-initialized 320-byte `.bss` state (`p_filesz=0`). Never executable. |

### 5.2 Calling Convention & Uniform 64-bit Value Word

- Every FlowCode value occupies **8 bytes** (`rax` return, stack locals at `[rbp - (slot+1)*8]`, args pushed left-to-right).
- Internal `_rt_*` runtime helpers follow System V register arguments (`rdi`, `rsi`, `rdx`, `rcx`) returning in `rax`.
- Representations:
  - `unit` / `bool` / `int`: immediate 64-bit words (`0`, `0|1`, signed `i64`).
  - `float`: IEEE-754 `f64` bit pattern processed via SSE2 instructions.
  - `string`: pointer to 16-byte immutable descriptor `{ ptr: u64, len: u64 }`.
  - `list<T>` / `set<T>`: pointer to `{ data_ptr, len }` with `[cap, filled_len]` prefix right before `data_ptr` for O(1)-amortized immutable `add`.
  - `map<string, T>`: pointer to `{ entries_ptr, len }` storing sorted UTF-8 `[key_desc, val]` pairs (copy-on-write on `put`).
  - `Option<T>` / `Result<T, E>`: pointer to 16-byte `{ tag: 0|1, payload }`.
  - `#Struct`: pointer to `field_count * 8` bytes.
  - `#Enum`: pointer to `(1 + payload_count) * 8` bytes (`[0]=variant_idx`).

### 5.3 Conservative Mark-Sweep Reclaiming GC

- **`.bss` layout (320 B):** `cur_ptr`, `end_ptr`, `init_argc`, `init_argv`, `stack_top`, `alloc_head`, `gc_bytes`, `gc_threshold`, `min_addr`, `max_addr`, **12 segregated `free_buckets`** (`+80..+175`), collection stats (`+176..+199`), `init_envp` (`+256`), and Phase 9 resource-budget slots: `fuel_remaining` (`+264`), `mem_budget_bytes` (`+272`), `mem_used_bytes` (`+280`), `deadline_ns` (`+288`), and `fuel_batch_ctr` (`+296`).
- **Block header (16 B):** `[next_alloc, meta]` encoding 16-byte aligned size and flags (`MARK=1`, `LARGE=2`, `FREE=4`).
- **Root scanning & lookup:** scans conservative stack roots from current `rsp` to `stack_top` plus registers; sorts allocated block addresses iteratively (heapsort) for `O(log N)` binary-search interior-pointer identification; marks transitively using a non-recursive worklist stack.
- **Reclamation:** small dead blocks return to their segregated free list; dead **large blocks (`> 4096` B)** are unmapped immediately via Linux `sys_munmap`.
- **Verified memory behavior (`scripts/verify.sh` & `scripts/conformance.py`):**
  - `400k` small-object churn: `rc=0`, `maxrss_kb=12,692`
  - `256 KiB` large-object churn: `rc=0`, `maxrss_kb=12,304`

### 5.4 Hosted Linux Syscalls Used

`sys_read` (`0`), `sys_write` (`1`), `sys_close` (`3`), `sys_stat` (`4`), `sys_lstat` (`6`), `sys_mmap` (`9`), `sys_munmap` (`11`), `sys_rename` (`82`), `sys_mkdir` (`83`), `sys_rmdir` (`84`), `sys_unlink` (`87`), `sys_getdents64` (`217`), `sys_clock_gettime` (`228`), `sys_openat` (`257` with `O_NOFOLLOW` on writes), `sys_exit` (`60`).

---

## 6. Deterministic Packaging Architecture (`FLPK` v2, `bin/flow_pkg`)

- **Canonical format:** current `bin/flow_pkg` writes deterministic `FLPK` v2 packages; the tool retains legacy v1 compatibility. The v2 format carries SHA-256 integrity data and a crypto-agile signature slot.
- **Integrity:** package integrity is verified by `inspect`, `verify`, and `unpack`; see `doc/RUNTIME_ABI_V1.md` and the release manifest for format details.
- **Safe extraction:** `unpack` rejects absolute paths, `..` traversal components, and malformed lengths before writing files.
- **Verified sample:** the task-counter package lifecycle and deterministic archive checks are recorded with current archive sizes and hashes in [doc/TEST_RESULTS.md](./doc/TEST_RESULTS.md).

---

## 7. Freestanding Bare-Metal Architecture (`bin/flow_freestanding`)

Detailed contract: [doc/FREESTANDING_SPEC.md](./doc/FREESTANDING_SPEC.md).

- Activated strictly for `@no_std` / `@kernel` sources via `flow freestanding <entry.flow> <out> [--flat|--uefi]`.
- Rejects hosted OS imports (`use fs`, etc.) and emits **zero Linux syscall instructions**.
- **Output formats:**
  - **Multiboot2 ELF64** (load `vaddr=0x100000`, header magic `0xE85250D6`, valid checksum, 32→64-bit long-mode trampoline). Sample `examples/kernel/boot.flow` emits `4,541` B writing `"FloworkOS\n"` to `COM1 (0x3F8)` and `"FloworkOS"` to VGA (`0xB8000`) before `cli; hlt`.
  - **UEFI PE32+:** emits EFI applications for UEFI firmware (`--uefi`).
  - **Raw `--flat` binary:** emits the flat Multiboot2 load segment directly.
- **Hardware intrinsics:** port I/O, volatile MMIO, x86-64 control/barrier/cache operations, and checked pointer arithmetic. See [doc/FREESTANDING_SPEC.md](./doc/FREESTANDING_SPEC.md) for the complete list.

---

## 8. Capability & Security Boundaries

Detailed threat model: [doc/THREAT_MODEL_V1.md](./doc/THREAT_MODEL_V1.md).

- **Capability bits (`FLWC` header `0..=6`):** `0` filesystem (`fs.*`), `1` subprocess (`sys.run`), `2` stdin (`io.ask`), `3` stdout (`io.show`/`write`/`flush`), `4` stderr (`io.show_error`/`debug.print`), `5` clock (`sys.now`/`wait`), `6` CLI args (`sys.args`).
- **Implemented protections:** W^X ELF64 segments (zero `RWE`), `O_NOFOLLOW` leaf-symlink guard on writes, path-traversal checks on `fs` and `flow pkg unpack`, FNV-1a64 corruption validation on `.flowc` and `FLPK` v1, SHA-256 integrity validation on `FLPK` v2, static type and exhaustiveness checks.
- **Explicit non-guarantees:** FlowCode v1 is **not** a hostile-code OS sandbox. Native binaries run with the invoking user's OS permissions. The standalone C crypto harness is not wired into `bin/flow_pkg`; signed-package lifecycle and first-run verification of the configured coverage-guided fuzz CI remain open in [doc/ROADMAP.md](./doc/ROADMAP.md).

---

## 9. Verification Architecture

| Command | Checks |
|---|---|
| `sh scripts/verify.sh` | **12 gates:** checksum and W^X checks for 8 binaries, fixed-point self-hosting, CLI, Phase 1/2/3 examples, GC, formatter/test runner, debugger/LSP, freestanding compiler, and package checks. The script accepts both the project root and its parent workspace; exact latest counts are in `doc/TEST_RESULTS.md`. |
| `python3 scripts/conformance.py` | Conformance examples, VM/native parity, LSP, freestanding outputs (including fixed-address globals), packaging, GC memory checks, and feature-matrix coverage. Latest logged run: `74/74` examples and `164/164` supported entries. |

---

## 10. Architecture Maintenance Rule

Update this document in the same change whenever a binary, compiler module, wire format, calling convention, GC structure, syscall, capability boundary, or verification gate is added, modified, or removed. Remove obsolete descriptions immediately so `ARCHITECT.md` always reflects the exact state of the active repository.
