# FlowCode Release Binary Manifest

Active self-hosted Linux `x86_64` toolchain persisted in `FLOW-CODE/bin/` (**9 static W^X ELF64 binaries**, total **`1,904,197` B** — includes Wave 34 `#148`/`#157`/`#169`/`#212` + `wasm_list.*`, Wave 35 `#182–#184` loopback TCP/UDP sockets, Wave 36 `flow_wasm` objects/maps/mark-sweep GC + `flow_pkg` audited Ed25519/trust-root signature verification, Wave 37 `#158` `rc.*` + `#160` `refcell.*`, and **Wave 38 Phase 8 `r13` fuel cache, `r14`/`r15` loop promotion, `flat_i64` contiguous buffers & SSE2 `paddq`**; `190/221 SUPPORTED`, `0 PARTIAL`, `31 DEFERRED`).

Verified on **`2026-12-22`** via:
- `env -i PATH=/usr/bin:/bin sh FLOW-CODE/scripts/verify.sh` → **`12/12` PASS** (W^X `9/9`)
- `python3 FLOW-CODE/scripts/conformance.py` → **`FLOWCODE_CONFORMANCE=PASS`** (`83/83` examples, `ANTI_FREEZE_BUDGET=OK`, `WAVE10_HARDENING=OK`, `WAVE22_BATCH1=OK`, `WAVE23_BATCH3=OK`, `WAVE25_BATCH4A=OK`, `WAVE28_BATCH4B=OK`, `WAVE29=OK`, `WAVE30=OK`, `WAVE31=OK`, `WAVE32=OK`, `WAVE33=OK`, `WAVE34=OK`, `WAVE35=OK`, `WAVE36=OK`, `WAVE37=OK`, `WAVE38_PHASE8=OK`, `WASM_SELFHOSTED=OK`, `190/190` Supported features)
- `python3 FLOW-CODE/scripts/fuzz_smoke.py` → **`FUZZ_SMOKE total=220 crashes=0 FUZZ_SMOKE=PASS`**
- Wave 38 `FLOW-CODE/examples/phase2/72-phase8-flat-simd.flow` → **`PHASE8_FLAT_SIMD_OK`** (`8,861` B ELF64, `flat_i64=OK`, `sse2=OK`, `neg=5/5`, `r13_fuel=98`, `caps_extra=0`)
- Wave 37 `FLOW-CODE/examples/phase2/71-wave37-rc-refcell.flow` → **`WAVE37_OK`** (`11,692` B ELF64, `rc_excl=OK`, `rc_drop=OK`, `refcell_borrow=OK`, `caps_extra=0`)
- Wave 36 `bin/flow_pkg` + `tools/flpk_crypto/flowpkg_ed25519`: `FLPK` v2 Ed25519 sign/verify/inspect/unpack, fail-closed missing key, downgrade rejection, tamper rejection, untrusted/revoked key rejection (`flpk_ed25519_sig=True`)
- Wave 36 `bin/flow_wasm` + `node v22.24.0`: `obj_ops.flow`, `map_ops.flow`, `gc_ops.flow`, and `3/3` trap tests (`gc_uaf.flow`, `map_missing.flow`, `obj_oob.flow`)
- `FLOW-CODE/examples/phase2/70-wave35-net-sockets.flow` → **`WAVE35_NET_OK`** (TCP/UDP loopback echo, cap bit `256`, invalid-port/fd errors) + `wasm_net_deny` (`rc=-101`, `capDenied="net.tcp_listen"`)
- `FLOW-CODE/examples/phase2/69-wave34-osstr-atomic-box-clone.flow` → **`WAVE34_OK`** + non-UTF-8 `0xFF 0xFE` filename `os_str.exists` unconfined (`true`) vs `FLOW_CONFINE_ABS=1` (`false`) + cap bit `1`
- `FLOW-CODE/examples/wasm_selfhosted/list_ops.flow` (`["1","2","3","4","10","30","99","WASM_W34_LIST_OK"]`) & `list_oob.flow` (`unreachable` trap), `f64_ops.flow` (`["3.5","10.5","8.5","7","8","1","1","1","WASM_W33_F64_OK"]`), `hello.flow` (`362` B), `cap_deny.flow` (`242` B), `mem_bitwise.flow`, & `mem_oob.flow` via `bin/flow_wasm` & `node v22.24.0`
- `FLOW-CODE/examples/phase2/68-wave33-cstr-fatal.flow` → **`WAVE33_OK`** + `--fatal` (`CUSTOM_FATAL: boom\n`, rc `1`) + default prefix (`runtime error: oops\n`, rc `1`) + binary `fs.read` interior-NUL rejection (`INTERIOR_NUL_OK`)
- `slint-viewer 1.19.1 --edition 1.19 --check FLOW-CODE/examples/phase4/task_counter/ui/app.slint` → **`SLINT_CHECK=OK`**

## Active Binaries (`bin/SHA256SUMS`)

| Binary | Size (B) | SHA-256 | Role |
|---|---:|---|---|
| `flow` | 17,819 | `2f85256b37878a56ba9115fb6cec2878a0cf25b1e7d91d09d06f1333f4733fc3` | Unified CLI (`build`, `run`, `check`, `emit`, `fmt`, `test`, `debug`, `pkg`, `lsp`, `freestanding`, `version`) with `FLOW_BIN_DIR` sibling resolution |
| `flowc` | 1,407,573 | `1a4caa08f48bfc7b619b32c27563e2a8fb19f4be65b0fbf8a2c2401c9416dfb0` | Self-hosted compiler, `.flowc` v1/v2 emitter, x86-64 ELF64 codegen, Phase 8.3–8.8 opts (`r12`–`r15` loops, `flat_i64` + SSE2 `paddq`), Waves 28–33 features, Wave 34 (`#148`, `#157`, `#169`, `#212`), Wave 35 (`#182–#184` `net.*` TCP/UDP loopback + `BIT_NET=256`), Wave 37 (`#158` `rc.*`, `#160` `refcell.*`), security confinement, Phase 9 budgets, Phase 10 IP Shield, conservative mark-sweep GC |
| `flow_fmt` | 17,227 | `9c1a91ff8c708f0356b98e3d61413076552335c79a328933744d8eaae268c405` | Deterministic 4-space formatter (`--check`, `--write`, `--stdout`) |
| `flow_test` | 25,147 | `e6e3926febaacf114d0e71bb4faf0d83918cf5e8ad0e9fe7054acec016568a9e` | Native test runner (`--flowc`, `--json`, `#[test]` / `@test_*` discovery) |
| `flow_debug` | 146,241 | `651fd35c5d4455e439b63ab67f81179a046b517407b3b293010bab81f41e872a` | Bytecode inspector, disassembler, VM runner, interactive debugger, `--symbol-map`, and `symbolicate` |
| `flow_lsp` | 60,837 | `0e10ca801f13148055fe570514756a39d65b2b917205b5d0d1465d86190329b0` | Zero-dependency JSON-RPC 2.0 Language Server over stdio |
| `flow_pkg` | 56,753 | `ae9fc66ac8b73a8f834243b7f2a72a689a442326bbeb0cc7902f9872c879b17f` | Deterministic `FLPK` v2 packager (SHA-256 + audited `--pubkey`/`--trust`/`--verifier` Ed25519 signature verification helper protocol, downgrade/tamper/revocation rejection, legacy v1 compat, default-deny caps, `--interface-only`) |
| `flow_freestanding` | 76,160 | `5a389258670293a3e8df382ea8b629badd6efd2af092062f6ebf322950c391d3` | `@no_std` / `@kernel` Multiboot2 + PVH ELF64, UEFI PE32+ (`--uefi`), & `--flat` compiler (`@global` fixed-address bindings, `@packed struct`, 32 Waves 19–21 & 26 intrinsics, 0 OS syscalls) |
| `flow_wasm` | 96,440 | `a35e73c961d3b706b1a8f22b78010df175020f056fb1a2d7053eadbdb41e56a9` | Self-hosted WebAssembly v1 compiler (`compiler_fc/flow_wasm.flow`, zero Rust/stage-0 dependency; functions, `i64` ops, `wasm_f64.*`, `wasm_mem.*`, `wasm_list.*`, **Wave 36 `wasm_obj.*`, `wasm_map.*`, & mark-sweep `wasm_gc.*` with free-list reuse & UAF trapping**, `env.print_i64`/`print_str`/`print_f64`, `env.unsupported_cap` `-101`) |

## Verification Gate Summary (`scripts/verify.sh`)

- `[1/12]` `sha256sum -c bin/SHA256SUMS`: `9/9 OK`
- `[2/12]` Static W^X ELF64 header check (`readelf -lW -dW`): `9/9 OK` (no `RWE`, no dynamic section)
- `[3/12]` Fixed-point self-hosting rebuild (`flowc build compiler_fc/flowc.flow --native`): byte-identical (`1,407,573` B)
- `[4/12]` Unified `flow` CLI subcommands: `OK`
- `[5/12]` Phase 1 compile+run sweep: `11/11 OK`
- `[6/12]` Phase 2 compile+run sweep: `71/71 OK`
- `[7/12]` Phase 3 enum/match (`01-enum-match.flow`): `OK` (`out=27`)
- `[8/12]` Conservative Mark-Sweep GC (`400k` small churn): `rc=0`, `maxrss_kb=12676`
- `[9/12]` `flow fmt --check` (`11/11`) + `flow test --json`: `OK`
- `[10/12]` `flow debug` VM parity + `flow lsp` JSON-RPC stdio: `OK`
- `[11/12]` `flow freestanding` Multiboot2 + PVH ELF64 + negative `@no_std` check: `OK`
- `[12/12]` `flow pkg` `FLPK` v2 deterministic pack/inspect/verify/unpack: `OK`

Note: `compiler_fc/flowc.flow` is `2,243,191` B (`231` compiler functions emitted by `gen-flowc.py`). Always rebuild it using `bin/flowc` (or `bin/flow`). Historical bootstrap records live separately in `archive/`.
