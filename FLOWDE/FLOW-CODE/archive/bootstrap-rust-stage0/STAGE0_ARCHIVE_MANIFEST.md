# FlowCode Release Binary Manifest & Historical Archive Record

Status: **Active standalone FlowCode toolchain (8 static W^X ELF64 binaries) verified in `FLOW-CODE/bin/` (total `1,560,686` B).** The frozen historical bootstrap snapshot lives outside the active root inside `FLOW-CODE/archive/bootstrap-rust-stage0/` and `FLOW-CODE/archive/bootstrap-rust-stage0.tar.gz` (`258afe7563dbca8941caa7f9851ee951875686cb90551aba781f4ba221ddc57e`).

Verified on: `2026-12-21` via `sh FLOW-CODE/scripts/verify.sh` (`12/12` PASS) and `python3 FLOW-CODE/scripts/conformance.py` (`FLOWCODE_CONFORMANCE=PASS`, `EXAMPLES_TOTAL=61 RC_STDOUT_OK=61 MSG_EXACT=61 RAW_EXACT=57`, `FLOW_PKG_FLPK_V1=OK bytes=2715`, `GC_LARGE_256K=OK maxrss_kb=12368`, `SUPPORTED_138_CONFORMANCE=OK covered=138/138`, `FEATURE_MATRIX total=221 supported=138 partial=5 deferred=78`).

## 1. Active Native Toolchain (`FLOW-CODE/bin/`, total `1,560,686` B)

| Binary | Size (bytes) | SHA-256 | Role |
|---|---:|---|---|
| `flow` | `39,859` | `09604f852fae7d295402ba119600c5ff057bc227eca22f1f52eb4f2e92f2e699` | Unified CLI driver (`build`, `run`, `check`, `emit`, `fmt`, `test`, `debug`, `pkg`, `lsp`, `freestanding`, `version`) |
| `flowc` | `1,084,772` | `e09c63e08335e447989cfd3032d1a9bd34e71d79f432649ab6ad91159250c2c4` | Self-hosted compiler + x86-64 ELF64 emitter + conservative mark-sweep GC + `sys.now` + `check --no-warnings` (`flowc_new2 == flowc_new3`) |
| `flow_fmt` | `40,962` | `59b09e6988428dbb4fead7181df8dc866b310a4f821deb0606fb1e7c119fe1e2` | Deterministic formatter (`--check`, `--write`, `--stdout`) |
| `flow_test` | `42,612` | `18e1acf3ddab226b822b9ff88217810cb01e5b7b430f71cfea62fc30d9e4094d` | Native test runner (`--flowc`, `--json`, `#[test]` discovery) |
| `flow_debug` | `159,457` | `85ade14f3739ea098a38d1f50f97dceada5fca6644447a283d89140acb3529e1` | Bytecode inspector & VM debugger (`text.*`, `math.*`, `Option`/`Result`, list/struct/enum, `collections.*`, `LoopEachInit`/`Next`, `Propagate`) |
| `flow_lsp` | `80,910` | `cfbe4fadc947fee3bcec3e407c9e04ef67ef507280d48de2a72afc58d152c9bf` | JSON-RPC 2.0 LSP server over stdio |
| `flow_pkg` | `58,907` | `9563231ae9272caea1d1d1bb906dce341c6ffec651e5c5568ebc117c1461713c` | Deterministic `FLPK` v1 package tool (`pack`, `inspect`, `verify`, `unpack`) |
| `flow_freestanding` | `53,207` | `b0dab367169fe259c053905e9806db7b30c6f6e06229fed6e57e44168206e597` | Freestanding Multiboot2 ELF64 / `--flat` kernel compiler (`port.in/out_u8`, `mmio.read/write_u8/u32`, `cpu.invlpg/nop/pause`, 0 syscall bytes) |

Integrity checksum file: `FLOW-CODE/bin/SHA256SUMS`

## 2. Verification Summary (`scripts/verify.sh`)

- `[1/12]` `sha256sum -c FLOW-CODE/bin/SHA256SUMS`: `8/8 OK`
- `[2/12]` `readelf -lW / -dW` W^X & static ELF64 check: `8/8 OK` (no `RWE`, no dynamic section)
- `[3/12]` Self-hosted fixed-point rebuild (`flowc build compiler_fc/flowc.flow --native`): byte-identical to `FLOW-CODE/bin/flowc` (`1,084,772` B)
- `[4/12]` Unified `flow` CLI (`version`, `run`, `run -- args`, `check`, `build`, `emit`): `OK`
- `[5/12]` Phase 1 compile+run sweep: `11/11 OK`
- `[6/12]` Phase 2 compile+run sweep (incl. `50-module-import-alias/main.flow`): `49/49 OK`
- `[7/12]` Phase 3 (`01-enum-match.flow`): `OK` (`out=27`)
- `[8/12]` Conservative Mark-Sweep GC (`400k` small-object churn): `rc=0`, `maxrss_kb=12780` (plus `conformance.py` `256 KiB` large churn: `maxrss_kb=12368`)
- `[9/12]` `flow fmt --check` (`11/11`) + `flow test --json` (`passed:1, failed:0`, incl. `#[test]` discovery): `OK`
- `[10/12]` `flow debug` (VM vs native parity across `text.*`, `math.*`, `Option`/`Result`, list/struct/enum, `collections.*`, `LoopEachInit`/`LoopEachNext`, `Propagate`) + `flow lsp` JSON-RPC stdio: `OK`
- `[11/12]` `flow freestanding` (`boot.flow` `kernel.elf` `4,541` B, `io_probe.flow` ELF `4,497` B / `--flat` `401` B, Multiboot2 checksum valid, `0` syscall bytes, rejects `use fs`): `OK`
- `[12/12]` `flow pkg` `FLPK` v1 deterministic pack/inspect/verify/unpack + tamper rejection (`task_counter`, `2,715` B): `OK`

## 3. Historical Archive Location

The frozen initial bootstrap snapshot and its full file-by-file SHA-256 sums are preserved strictly inside:

- `FLOW-CODE/archive/bootstrap-rust-stage0/` (includes `SHA256SUMS.txt` and `README.md`)
- `FLOW-CODE/archive/bootstrap-rust-stage0.tar.gz` (`SHA-256: 258afe7563dbca8941caa7f9851ee951875686cb90551aba781f4ba221ddc57e`)

Always perform active builds and self-hosting rebuilds with `FLOW-CODE/bin/flowc` (or `FLOW-CODE/bin/flow`).
