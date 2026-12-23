# FlowCode Self-Hosting & Fixed-Point Verification Guide

> **Status:** FlowCode is **self-hosted native x86-64** with 8 static W^X ELF64 binaries persisted in `bin/` (total `1,634,331` B). `bin/flowc` compiles its own source (`compiler_fc/flowc.flow`) to a byte-identical fixed point (`1,240,429` B, SHA-256 `cca83f85b50f2545180bfd3de0262d84ef0f9ce17bcc9030f25ad734ead89486`). See [RELEASE_MANIFEST.md](./RELEASE_MANIFEST.md) for the authoritative complete binary inventory.

## 1. Self-Hosted Toolchain (`FLOW-CODE/bin/`)

| Binary | Size (bytes) | SHA-256 | Role |
|---|---:|---|---|
| `flow` | `17,819` | `2f85256b37878a56ba9115fb6cec2878a0cf25b1e7d91d09d06f1333f4733fc3` | Unified CLI driver |
| `flowc` | `1,240,429` | `cca83f85b50f2545180bfd3de0262d84ef0f9ce17bcc9030f25ad734ead89486` | Self-hosted compiler + ELF64 emitter + mark-sweep GC |
| `flow_fmt` | `17,227` | `9c1a91ff8c708f0356b98e3d61413076552335c79a328933744d8eaae268c405` | Deterministic formatter |
| `flow_test` | `25,147` | `e6e3926febaacf114d0e71bb4faf0d83918cf5e8ad0e9fe7054acec016568a9e` | Native test runner (`#[test]` + `--json`) |
| `flow_debug` | `146,241` | `651fd35c5d4455e439b63ab67f81179a046b517407b3b293010bab81f41e872a` | Bytecode inspector, disassembler, VM, debugger, and symbolication |
| `flow_lsp` | `60,837` | `0e10ca801f13148055fe570514756a39d65b2b917205b5d0d1465d86190329b0` | JSON-RPC 2.0 LSP server over stdio |
| `flow_pkg` | `50,471` | `7125dd709db455a67ac623582ccaa88d88470f567d031647b1d6d5ba9b0cc163` | Deterministic `FLPK` v2 packager |
| `flow_freestanding` | `76,160` | `5a389258670293a3e8df382ea8b629badd6efd2af092062f6ebf322950c391d3` | `@no_std` Multiboot2, PVH, UEFI, `--flat`, and fixed-address global kernel compiler |

## 2. Tagged-Union `enum` + Exhaustive `match`

FlowCode's self-hosted pipeline supports tagged-union enums with positional payloads and exhaustive `match`:

```flow
#Token
    Int value:int
    Text value:string
    Eof

tok -> match
    Int v ->
        v -> io.show
    Text s ->
        s -> io.show
    Eof ->
        "eof" -> io.show
```

- Enum-free programs emit `FLWC v1`; programs declaring enums emit `FLWC v2` (`enums` table + opcodes `39`/`40`/`41`).
- Exhaustiveness and duplicate-arm rejection are enforced statically.

## 3. Rebuilding `flowc` to a Fixed Point

From `FLOW-CODE/`:

```sh
./bin/flowc build compiler_fc/flowc.flow -o /tmp/flowc_new1 --native
/tmp/flowc_new1 build compiler_fc/flowc.flow -o /tmp/flowc_new2 --native
cmp /tmp/flowc_new1 /tmp/flowc_new2 && sha256sum /tmp/flowc_new2
```

When regenerating `compiler_fc/flowc.flow` from `compiler_fc/main.flow` + `compiler_fc/native_x64.flow`, run `python3 scripts/gen-flowc.py` before performing the fixed-point rebuild above, then update `bin/SHA256SUMS` and run both verification suites:

```sh
sh scripts/verify.sh
python3 scripts/conformance.py
```

## 4. Integrity & Verification Practices

- Verify ELF headers are static W^X (`LOAD R E` + `LOAD RW`, no `RWE`, no dynamic section) via `readelf -lW -dW`.
- Always verify `bin/SHA256SUMS` before executing releases.
- Run rebuilds under a clean minimal environment (`env -i PATH=/usr/bin:/bin`).
- Keep historical bootstrap artifacts isolated in `FLOW-CODE/archive/` outside the active build path.

## 5. Next Milestones

All completed self-hosting milestones are archived in [DONE.md](./DONE.md). Remaining work (58 deferred inventory entries plus open Phase 5–8 items) is tracked in [ROADMAP.md](./ROADMAP.md).
