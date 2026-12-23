# FlowCode Runtime ABI v1 & Platform Matrix

This document specifies the active `.flowc` artifact wire contract, capability bitmask, supported target matrix, and toolchain boundary. It does not define an implemented public C embedding API.

> **Scope note:** This document specifies the active `.flowc` v1/v2 wire format and capability semantics used by the self-hosted toolchain in `compiler_fc/`. Historical Rust runtime and embedding implementations live in `archive/bootstrap-rust-stage0/` and are not the current implementation. The proposed C embedding API in [FFI_ABI_V1.md](./FFI_ABI_V1.md) is declaration-only. This document does **not** certify FlowCode as a hostile-code sandbox (see [THREAT_MODEL_V1.md](./THREAT_MODEL_V1.md)).

## 1. Supported Target Triple & Platform Matrix

| Tier | Target / Environment | Status | Components Supported | Notes |
|---|---|---|---|---|
| **Tier 1 (Primary)** | `x86_64-unknown-linux-gnu` | Active & tested | Unified CLI (`bin/flow`), self-hosted compiler (`bin/flowc`), `flow_fmt`, `flow_test`, `flow_debug`, `flow_lsp`, `flow_pkg`, `flow_freestanding`, `O_NOFOLLOW` write guard | Verified via `sh scripts/verify.sh` (`12/12` PASS) on Linux `x86_64`. |
| **Tier 2 (Bytecode Runner)** | Linux `x86_64` (`bin/flow_debug`) | Active on the primary host | `.flowc` v1/v2 inspection, disassembly, and VM execution | The shipped VM is not currently a cross-platform runtime. The separate WASM bridge is an archived Rust stage-0 experiment. |
| **Bare-Metal (7D)** | Freestanding Multiboot2 ELF64, UEFI PE32+, and `--flat` (`flow_freestanding`) | Active; QEMU/OVMF boot verified | `@no_std` / `@kernel`, port I/O, volatile MMIO, x86-64 control/barrier/cache intrinsics, checked pointer arithmetic, zero OS syscalls | See [FREESTANDING_SPEC.md](./FREESTANDING_SPEC.md) and [TEST_RESULTS.md](./TEST_RESULTS.md) for the supported list and verification evidence. |
| **Future / Planned** | `wasm32-*` (browser/WASI), ARM64, Windows | Planned (Phase 6) | Not yet native-emitted | Tracked in [ROADMAP.md](./ROADMAP.md). |

## 2. Deterministic `.flowc` Artifact Wire Contract (`FLWC`)

All multi-byte integers are **little-endian**. There are no timestamps, host environment variables, or absolute build paths anywhere in the payload.

### Header & Trailer

| Offset / Position | Field | Type | Value / Rule |
|---|---|---|---|
| `0..4` | `magic` | `[u8; 4]` | ASCII `"FLWC"` (`[70, 76, 87, 67]`) |
| `4..6` | `format_version` | `u16` | `1` (`FORMAT_VERSION`, enum-free) or `2` (`FORMAT_VERSION_V2`, includes enum table & opcodes 39–41) |
| `6..8` | `abi_version` | `u16` | `1` (`ABI_VERSION`) |
| `8..12` | `capabilities` | `u32` | Bitmask of bits `0..=6`; higher bits are rejected by the current artifact decoder |
| `12..16` | `entry` | `u32` | Zero-based function index in `functions` table (`entry < functions.len()`) |
| `16..end-8` | Tables | sequence | `strings`, `constants`, `structs`, (`enums` if `format_version == 2`), `functions` |
| `end-8..end` | `checksum` | `u64` | FNV-1a 64-bit over bytes `0..end-8` (offset basis `0xcbf29ce484222325`, prime `0x0100000001b3`). Detects accidental corruption only, **not** cryptographic authentication. |

### Tables (in exact order)

1. `strings`: `u32 count`, then `count` UTF-8 strings (`u32 byte_len` + raw UTF-8 bytes).
2. `constants`: `u32 count`, each tagged with `u8`:
   - `0`: `Unit`
   - `1`: `Int(i64)`
   - `2`: `Float(f64)` (IEEE-754 bits)
   - `3`: `Bool(u8)` (`0` or `1`)
   - `4`: `String(str)`
3. `structs`: `u32 count`, each `name: str`, `u32 field_count`, `fields: [str]`.
4. `enums` *(only when `format_version == 2`)*: `u32 count`, each `name: str`, `u32 variant_count`, each `variant_name: str`, `u32 field_count`.
5. `functions`: `u32 count`, each:
   - `name: str`
   - `param_count: u32`
   - `local_count: u32`
   - `local_names`: `u32 count`, `[str]` (may be `0` when stripped with `--release` / `--strip-debug`)
   - `instructions`: `u32 op_count`, `[Opcode]` (tags `1..=41`; see the self-hosted compiler and debugger sources in `compiler_fc/`)
   - `spans`: `u32 span_count` (must equal `op_count`), each `(source_id: u32, line: u32, column: u32)`

### Validation Guarantees Before Execution

The current artifact loader rejects malformed artifacts before execution, including:
- Truncated files, magic mismatch, unsupported format/ABI version, unknown capability bits, or checksum mismatch.
- `format_version == 1` containing enum metadata.
- Trailing bytes after the function table.
- Out-of-bounds `entry`, constant/string/struct/enum/function/local indices, jump targets, or mismatched `spans.len() != instructions.len()`.
- Format-v2 artifacts remain backward-compatible with v1 decoders only for enum-free programs (which emit v1 automatically).

## 3. Capability Bitmask & Host Runtime Contract

| Bit | Constant | Mask | Capability | Host Mapping |
|---:|---|---:|---|---|
| `0` | `BIT_FILESYSTEM` | `1` | `fs.*` read/write/dir/metadata | Confined to canonical project root; `fs.write`/`fs.write_bytes` refuse leaf symlinks and use `O_NOFOLLOW` on Linux. |
| `1` | `BIT_PROCESS` | `2` | `sys.run` | **Default-deny.** Requires explicit host grant (`--allow-process` and manifest grant for `flow app`). Direct argv (no shell), `10 s` timeout (kill), `1 MiB`/stream capture cap, cleared env + `SUBPROCESS_ENV_ALLOWLIST`. |
| `2` | `BIT_STDIN` | `4` | `io.ask` | Line-buffered UTF-8 stdin; strips LF/CRLF; EOF/invalid UTF-8 return typed errors. |
| `3` | `BIT_STDOUT` | `8` | `io.show`, `io.write`, `io.flush` | Separate host stdout writer; `io.show` appends `\n`, `io.write` writes raw UTF-8. |
| `4` | `BIT_STDERR` | `16` | `io.show_error`, `debug.print` | Separate host stderr writer; never mixed with stdout. |
| `5` | `BIT_CLOCK` | `32` | `sys.now`, `sys.wait` | `sys.now` is wall-clock Unix epoch ms (not monotonic); `sys.wait` validates bounded non-negative ms. |
| `6` | `BIT_CLI_ARGS` | `64` | `sys.args` | Receives **only** explicit UTF-8 arguments after `--`; ambient process argv is never leaked; non-UTF-8 arguments are rejected explicitly. |

### Additional Runtime Contracts

- **`sys.target_os()`**: Returns the compile-time target OS string of the host runtime binary (e.g., `"linux"`). Does not probe the host OS dynamically.
- **Project root**: For `flow run <entry.flow>`, root is the canonical directory of `<entry.flow>`. For `flow exec <out.flowc>`, root is the canonical directory of `<out.flowc>`. For `flow app`, root is the canonical directory of `flowapp.toml`.
- **Execution limits**: current native fuel, watchdog, and opt-in memory-quota behavior is documented in [THREAT_MODEL_V1.md](./THREAT_MODEL_V1.md). The archived Rust embedding API's cancellation and per-call limits are not part of the shipped native toolchain.
- **Error format & diagnostics**: Runtime failures preserve `(source_id, line, column)` from the `spans` table and emit structured call-stack frames (`EmbedStackFrame` / `debugger::format_stack_trace`) without panicking the host process.
- **CLI exit status**: `0` on success (and when all discovered `flow test` tests pass); non-zero (`1` for compile/runtime/test/decode failures, `2` or non-zero for invalid CLI usage) on failure.
- **Embedding ABI (`EMBED_API_VERSION = 1`)**: External hosts interact only through versioned opaque handles and DTOs without exposing internal AST, runtime value layouts, or compiler internals (see [FFI_ABI_V1.md](./FFI_ABI_V1.md)).

## 4. Toolchain Boundary

| Role | Required Tools | What It Runs |
|---|---|---|
| **FlowCode Compiler / Toolchain Maintainer** | Prebuilt `FLOW-CODE/bin/` toolchain + POSIX `sh` + `python3` | Rebuilds `compiler_fc/flowc.flow` to a byte-identical fixed point and runs `sh scripts/verify.sh` + `python3 scripts/conformance.py`. |
| **FlowCode Application Author / End User** | Prebuilt `FLOW-CODE/bin/flow` toolchain only | `flow build/run/check/emit/fmt/test/debug/pkg/lsp/freestanding` and deterministic `.flowc`/`.flowpkg` artifacts. |
| **Freestanding Kernel Author** | `flow_freestanding` (+ `qemu-system-x86_64` and OVMF for live boot tests) | `@no_std` / `@kernel` Multiboot2 ELF64, UEFI PE32+, and `--flat` raw binaries with zero hosted OS syscalls. |

## 5. Compatibility & Versioning Policy

- Minor additive runtime capabilities must not reuse existing capability bits or opcode tags.
- Breaking changes to header layout, table order, opcode encodings, or capability semantics must increment `FORMAT_VERSION` / `FORMAT_VERSION_V2` or `ABI_VERSION` and be rejected cleanly by older decoders.
- Prototype `.flowc` versions are frozen for `ABI_VERSION = 1`; cross-release long-term stability begins only when Phase 5A signs off on package/ABI versioning.
