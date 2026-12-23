# FlowCode Contributor & Agent Handoff

Official handoff state for continuing **FlowCode**, the self-hosted native x86-64 programming language for Flowork OS.

## 1. Core Identity & Mission

FlowCode is an independent, self-hosted native language with 8 static W^X ELF64 binaries persisted in `bin/` (total `1,634,331` B). The authoritative current sizes and hashes are in [`doc/RELEASE_MANIFEST.md`](../doc/RELEASE_MANIFEST.md).

Current priorities tracked in `doc/ROADMAP.md`:
1. Complete the **57 remaining inventory entries** (`0 PARTIAL` + `57 DEFERRED`).
2. Close open work in **Phase 4, Phase 5, Phase 6, Phase 7D, and Phase 8** as tracked in [`doc/ROADMAP.md`](../doc/ROADMAP.md). Phases 9 and 10 are complete.

## 2. Current Verified Toolchain Baseline (`bin/`, total `1,634,331` B)

| Binary | Size (B) | SHA-256 | Role |
|---|---:|---|---|
| `flow` | 17,819 | `2f85256b37878a56ba9115fb6cec2878a0cf25b1e7d91d09d06f1333f4733fc3` | Unified CLI driver (`FLOW_BIN_DIR` sibling resolution) |
| `flowc` | 1,240,429 | `cca83f85b50f2545180bfd3de0262d84ef0f9ce17bcc9030f25ad734ead89486` | Self-hosted compiler; current feature details in `doc/RELEASE_MANIFEST.md` |
| `flow_fmt` | 17,227 | `9c1a91ff8c708f0356b98e3d61413076552335c79a328933744d8eaae268c405` | Deterministic 4-space formatter |
| `flow_test` | 25,147 | `e6e3926febaacf114d0e71bb4faf0d83918cf5e8ad0e9fe7054acec016568a9e` | Native test runner (`#[test]` / `@test_*`, `--json`) |
| `flow_debug` | 146,241 | `651fd35c5d4455e439b63ab67f81179a046b517407b3b293010bab81f41e872a` | Bytecode inspector, disassembler, VM, debugger, symbol maps |
| `flow_lsp` | 60,837 | `0e10ca801f13148055fe570514756a39d65b2b917205b5d0d1465d86190329b0` | JSON-RPC 2.0 stdio LSP server |
| `flow_pkg` | 50,471 | `7125dd709db455a67ac623582ccaa88d88470f567d031647b1d6d5ba9b0cc163` | Deterministic `FLPK` v2 packager with SHA-256, signature-slot diagnostics, and legacy v1 compatibility |
| `flow_freestanding` | 76,160 | `5a389258670293a3e8df382ea8b629badd6efd2af092062f6ebf322950c391d3` | `@no_std` / `@kernel` Multiboot2 + PVH ELF64, UEFI PE32+, `--flat`, hardware intrinsics, and fixed-address globals |

Latest logged suite results are dated `2026-12-23` in [`doc/TEST_RESULTS.md`](../doc/TEST_RESULTS.md):
- `sh scripts/verify.sh` → **`12/12` PASS**
- `python3 scripts/conformance.py` → **`FLOWCODE_CONFORMANCE=PASS`** (`74/74` examples, `164/164` supported entries)
- `python3 scripts/fuzz_smoke.py` → **`FUZZ_SMOKE total=220 crashes=0 FUZZ_SMOKE=PASS`**

## 3. Repository Layout (`skill/` vs `doc/`)

- `skill/` — **Agent-only guides:** `SKILL.md`, `RULES.md`, `HANDOFF.md`.
- `doc/` — **User-facing English documentation:** `REQUIREMENT.md` (mandatory dev prerequisites & install steps), `README.md`, `ROADMAP.md`, `DONE.md`, `RELEASE_MANIFEST.md`, `TEST_RESULTS.md`, `FEATURE_MATRIX.md`, `FLOWCODE_V1_SPEC.md`, `RUNTIME_ABI_V1.md`, `NATIVE_ABI_V1.md`, `FFI_ABI_V1.md`, `PORTABILITY_MATRIX.md`, `FREESTANDING_SPEC.md`, `SELF_HOSTING.md`, `THREAT_MODEL_V1.md`.
- `archive/` — Frozen historical bootstrap records outside the active build path.

## 4. Non-Negotiable Constraints

- **Install prerequisites first:** before developing FlowCode or running roadmap QC, verify every tool in `doc/REQUIREMENT.md` (incl. `qemu-system-x86_64 7.2.22`, EDK2 **OVMF** `2022.11` at `$HOME/.local/share/OVMF/`, `nasm`, `gcc`, `node`, `rustc`/`cargo` + `wasm32-unknown-unknown`) and install any missing item.
- **Record every new dependency (mandatory):** whenever adding or upgrading **any** library, package, SDK, component, tool, firmware image, target triple, or external dependency, you **MUST** update `doc/REQUIREMENT.md` (exact version, install steps, and health check) in the **exact same change**. Undocumented dependencies fail QC.
- Always rebuild `compiler_fc/flowc.flow` with `bin/flowc` (or `bin/flow`).
- Always verify W^X ELF64 headers and regenerate `bin/SHA256SUMS` after rebuilding any binary.
- Never claim native ELF64 binaries are an OS sandbox for untrusted code.
- Never fabricate test results, hashes, or QEMU/OVMF boot evidence.
