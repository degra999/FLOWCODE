---
name: flowcode-roadmap
description: Step-by-step engineering skill for completing the FlowCode self-hosted language, toolchain, packaging, GUI, security, portability, and bare-metal kernel roadmap. Read this before modifying compiler_fc/, bin/, or doc/ROADMAP.md.
---

# FlowCode Roadmap Execution Skill

Use this guide whenever continuing development on **FlowCode** — the self-hosted native x86-64 programming language for Flowork OS.

## 1. Where to Start (Mandatory Reading Order)

Read these files in order before making any code change:

1. `doc/REQUIREMENT.md` — **MANDATORY FIRST STEP:** verify every required tool, firmware image (including `qemu-system-x86_64`, **OVMF**, `nasm`, `gcc`, `node`, `rustc`/`cargo` + `wasm32-unknown-unknown`), and install anything missing **before** editing code or running roadmap checks.
2. `skill/RULES.md` — engineering, honesty, verification, and documentation-sync rules.
3. `skill/HANDOFF.md` — current verified 8-binary toolchain state and exact SHA-256 baseline.
4. `ARCHITECT.md` — subsystem map, `compiler_fc/` module sizes, `.flowc` format, x86-64 ABI, GC layout, and `FLPK` v2 format.
5. `doc/ROADMAP.md` — **open `[ ]` items only** (single source of truth for remaining work).
6. `doc/FEATURE_MATRIX.md` — canonical 221-entry inventory (`164` Supported, `0` Partial, `57` Deferred).
7. `doc/TEST_RESULTS.md` — latest verified test and memory-usage baseline.

## 2. Tools & Applications to Prepare (Mandatory Gate)

> **STOP if any required tool is missing:** follow **[`doc/REQUIREMENT.md`](../doc/REQUIREMENT.md)** to run the health check and install **all** core and development/verification dependencies (`qemu-system-x86_64`, **EDK2 OVMF**, `nasm`, `gcc`, `node`/`npm`, `rustc`/`cargo` + `wasm32-unknown-unknown`, `binutils`, `python3`, `coreutils`) **before** starting development on FlowCode.
>
> **STRICT RULE — New Dependencies:** If your work adds or upgrades **any** library, package, SDK, component, tool, firmware image, or compiler target, you **MUST** record it in `doc/REQUIREMENT.md` (version, install steps, and health check) in the **exact same change**. Undocumented dependencies fail QC.

| Group | Required Tool(s) | Purpose |
|---|---|---|
| **Core Toolchain & Verification** | Linux `x86_64`, POSIX `sh`/`coreutils`, `binutils` (`readelf`, `objdump`), `python3` | Executes static W^X ELF64 binaries, runs `scripts/verify.sh`, `conformance.py`, `fuzz_smoke.py`, `gen-flowc.py`. |
| **Phase 6 prototypes (WASM & C interop)** | `node` v22+, `npm`, `gcc` (`-std=c11`, ASan/UBSan), `rustc`/`cargo` + `wasm32-unknown-unknown` | Runs the archived Rust stage-0 WASM experiment, the Rust-host-to-C math example, and `bridge.mjs`. The declared FlowCode embedding ABI is not implemented. |
| **Phase 7D (Bare-Metal & UEFI)** | `qemu-system-x86_64` `7.2+`, **EDK2 `OVMF`** (`$HOME/.local/share/OVMF/`), `nasm` | Live boots Multiboot2 + PVH kernels (L1–L5) and `--uefi` PE32+ images; assembles x86-64 stubs. |
| **Phase 4 native host** | Rust crates `slint` / `slint-build` `1.19.1`, locked `serde_json` `1.0.157`, X11 development libraries, `slint-viewer` `1.19.1` | Builds and runs the Slint host for `examples/phase4/task_counter/`; dependency setup and checks are recorded in `doc/REQUIREMENT.md`. |
| **Phase 5 / extended fuzzing** | AFL++ `4.09c` with QEMU mode (Phase 5.3), audited Ed25519/PQC C library + NIST KAT (Phase 5.4/5.7) | Install when starting those specific milestones (details in `doc/REQUIREMENT.md`). |

## 3. Exact Execution Order for the Roadmap

Follow this priority sequence unless the project owner overrides it:

1. **Work through the 57 `DEFERRED` entries** in the dependency order and with the acceptance criteria in [`doc/ROADMAP.md`](../doc/ROADMAP.md):
   - Language core: `#005`, `#019`, `#025`.
   - Collections & iterators: `#106`, `#107`, `#111`, `#112`.
   - Memory, ownership, and attributes: `#091`, `#101`, `#131`, `#148`, `#152–160`, `#191–195`, `#197`, `#199`, `#202`, `#203`.
   - Concurrency & networking: `#162–173`, `#182–184`.
   - FFI, raw memory, and fatal recovery: `#026–030`, `#211–220`.
2. **Complete remaining Phase 4, 5, 6, 7D, and 8 work** listed in `doc/ROADMAP.md`. Phases 9 and 10 are complete; do not reopen them without new evidence.

## 4. Known Compiler Quirks & Rebuild Workflow

Keep these hard-won facts in mind when editing `compiler_fc/*.flow`:

- **`compiler_fc/flowc.flow` is generated from the compiler sources:** always compile it with `bin/flowc` (or `bin/flow`) and take current sizes from the release manifest rather than stale copied metrics.
- **Merging `flowc.flow`:** when you change `compiler_fc/main.flow` or `compiler_fc/native_x64.flow`, regenerate `compiler_fc/flowc.flow` via `python3 scripts/gen-flowc.py` first, then run a fixed-point rebuild:
  ```sh
  ./bin/flowc build compiler_fc/flowc.flow -o /tmp/flowc_new1 --native
  /tmp/flowc_new1 build compiler_fc/flowc.flow -o /tmp/flowc_new2 --native
  cmp /tmp/flowc_new1 /tmp/flowc_new2 && sha256sum /tmp/flowc_new2
  ```
- **Stdlib quirks in `native_x64.flow`:**
  - `text.bytes_to_string` is not supported — use an `@ascii_table` lookup helper (see `compiler_fc/flow_pkg.flow` or `flow_debug.flow`).
  - `collections.add alen + 1` fails — compute the intermediate local first (e.g. `alen + 1 -> next_len`), then pass `next_len`.
  - Unwrap `fs.exists` explicitly with `| false`.
  - Avoid compound comparisons inside `and`/`or` expressions; split into sequential `if` guards or intermediate `bool` bindings.
- **Rebuilding any standalone tool (`flow`, `flow_fmt`, `flow_test`, `flow_debug`, `flow_lsp`, `flow_pkg`, `flow_freestanding`):**
  ```sh
  ./bin/flowc build compiler_fc/<tool>.flow -o bin/<tool> --native
  ```
  Then regenerate `bin/SHA256SUMS`:
  ```sh
  sha256sum bin/flow bin/flowc bin/flow_fmt bin/flow_test bin/flow_debug bin/flow_lsp bin/flow_pkg bin/flow_freestanding > bin/SHA256SUMS
  ```

## 5. Mandatory Verification Before Closing Any Item

Always run all three suites under a clean minimal environment after binary or compiler changes:

```sh
env -i PATH=/usr/bin:/bin sh scripts/verify.sh
python3 scripts/conformance.py
python3 scripts/fuzz_smoke.py
```

Required gates:
- `verify.sh`: **`12/12` PASS** (including `SHA256SUMS 8/8`, `W^X 8/8`, fixed-point `flowc`, Phase 1 `11/11`, Phase 2 `62/62`, Phase 3, GC `400k` RSS, `flow fmt` + `flow test --json`, `flow debug` + `flow lsp`, `flow freestanding`, and `flow pkg`).
- `conformance.py`: **`FLOWCODE_CONFORMANCE=PASS`** (`74/74` examples, `164/164` Supported features; see the latest dated run in `doc/TEST_RESULTS.md`).
- `fuzz_smoke.py`: **`FUZZ_SMOKE total=220 crashes=0 FUZZ_SMOKE=PASS`**.

## 6. Documentation Sync Checklist

Every completed task MUST keep these files synchronized:

1. Move verified `[x]` items out of `doc/ROADMAP.md` and into `doc/DONE.md` (`ROADMAP.md` stays open-only).
2. Update the exact row(s) in `doc/FEATURE_MATRIX.md` with honest status and real test evidence.
3. Append exact command, date, sizes, SHA-256 sums, and pass/fail outcomes to `doc/TEST_RESULTS.md`.
4. Update `doc/RELEASE_MANIFEST.md` and `bin/SHA256SUMS` whenever any binary in `bin/` changes.
5. Update `ARCHITECT.md` whenever a subsystem, module, wire format, calling convention, GC structure, syscall, or verification gate changes.
6. **Update `doc/REQUIREMENT.md` (mandatory, no exceptions)** in the same change whenever adding, replacing, or upgrading **any** library, package, component, SDK, tool, firmware image, target triple, or dependency (including exact version, root/non-root install steps, and Section 1 health check).
7. Keep **all active files in `doc/` in English** and **free of legacy/other-language framing** — FlowCode stands on its own.
