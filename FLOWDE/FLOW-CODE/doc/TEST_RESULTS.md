# FlowCode Verification & Benchmark Log (`TEST_RESULTS.md`)

Canonical log for active verification runs, conformance checks, and memory measurements. Historical pre-self-hosted logs are preserved read-only in `archive/`.

> **Interop scope:** WASM results for `examples/wasm/` are from the archived Rust stage-0 prototype, while `examples/ffi-c/` tests a Rust host calling a C math library. Neither is evidence that the self-hosted compiler has a WASM backend or that the declared FlowCode C embedding API is implemented.

## Methodology

- Run verification commands from the repository root (`FLOW-CODE/`).
- Validate output correctness before recording timing or memory numbers.
- Separate VM/debugger timings from compiled native ELF64 timings.
- Never fabricate hashes, pass counts, or hardware boot results.

## Active Verification Runs

### 2026-12-22 — Wave 38 (Phase 8.3/8.4/8.6/8.8: `r13` Fuel Cache, `r14`/`r15` Loop Promotion, `flat_i64` & SSE2 `paddq`)

- **Compiler & Runtime (`compiler_fc/main.flow`, `compiler_fc/native_x64.flow` → `bin/flowc` `1,407,573` B, SHA-256 `1a4caa08f48bfc7b619b32c27563e2a8fb19f4be65b0fbf8a2c2401c9416dfb0`):**
  - **Phase 8.3/8.4:** extended clean non-nested `r12` `LoopCount` pre-scan to cache the batched `FLOW_MAX_STEPS` fuel counter in `r13` (`dec r13; jg +21` + 21 B cold flush/slow/reload stub; exit `98` preserved) and promote up to 2 hot scalar `int` locals to `r14`/`r15` (with zero-memory reg-reg/reg-imm 4-op `add`/`sub`/`inc`/`dec` + `jo` fusions and stale stack-peephole guards; restricted to allocation-free scalar loops so conservative GC roots stay exact).
  - **Phase 8.6/8.8:** registered `flat_i64` (zero extra capability bits) with `nasm 2.16.01`-verified `rt_flat_i64_blob` (`892` B, conditional `rt_live` IDs `197–207`, `3` `rt_alloc` patches `[47, 139, 353]`): contiguous `[len, cap, data...]` buffers (`new`, `zeros`, `len`, `get`, `set`, `push`, `fill`, `dot`), `sum_scalar`, **SSE2** 4× unrolled `paddq` `sum`, and **SSE2** aliasing-safe `add_into`.
  - `compiler_fc/flowc.flow` (`2,243,191` B, `231` compiler functions) passed 3-stage byte-identical fixed-point rebuild (`1,407,573` B). Total `bin/` = **`1,904,197` B** (`9/9` static W^X ELF64).
- **Measured Benchmark Comparison (`sh FLOW-CODE/scripts/bench.sh`, 5 runs median, identical stdout verified):**
  | workload | before med_ms | after med_ms | delta | size_b (before → after) | stdout |
  |---|---:|---:|---:|---:|---|
  | `int_sum` | `20.73` | **`16.03`** | **`-22.7%`** | `4501 → 4586` | `12500002500000` |
  | `mix_loop` | `23.42` | **`21.67`** | **`-7.5%`** | `4612 → 4690` | `-2960081089534895615` |
  | `str_churn` | `114.24` | **`109.95`** | **`-3.8%`** | `4778 → 4823` | `item_199999` |
  | `struct_scan` | `8.26` | `8.32` | `+0.7%` (noise) | `4707 → 4707` | `249999500000` |
  | `list_build` | `23.47` | `24.51` | `+4.4%` (noise) | `5317 → 5362` | `100000` |
- **Phase 8.6 / 8.8 Contiguous & SSE2 Benchmark (7 runs median, `ALL_PARITY_OK`):**
  | case | size_b | med_ms | mean_ms | rss_kb | stdout |
  |---|---:|---:|---:|---:|---|
  | `coll_sum_200k_x50` | `5687` | `55.01` | `54.80` | `12632` | `1000005000000` |
  | `flat_scalar_200k_x50` | `5738` | `15.40` | `15.93` | `12632` | `1000005000000` |
  | `flat_sse2_200k_x50` | `5730` | **`14.38`** | `16.39` | `12632` | `1000005000000` |
  | `flat_scalar_16k_x2000` | `5565` | `31.37` | `33.25` | `12632` | `98304000` |
  | `flat_sse2_16k_x2000` | `5565` | **`16.01`** | `16.00` | `12632` | `98304000` |
  | `flat_scalar_1m_x50` | `5562` | `52.07` | `52.35` | `12632` | `150000000` |
  | `flat_sse2_1m_x50` | `5562` | **`43.15`** | `43.31` | `12632` | `150000000` |
  | `flat_add_into_sse2_1m_x20` | `5515` | **`88.67`** | `89.65` | `26472` | `7000000` |
  - Ratios: `flat_sse2` vs `collections.sum` (`200k × 50`) = **`3.83×`**; SSE2 vs `sum_scalar` (`16k × 2000`, L2-resident) = **`1.96×`**; SSE2 vs `sum_scalar` (`1M × 50`, 8 MB DRAM-bound) = **`1.21×`**.
- **Full Regression Gates:**
  - `env -i PATH=/usr/bin:/bin sh FLOW-CODE/scripts/verify.sh` → **`12/12 PASS`** (`SHA256SUMS` `9/9`, W^X `9/9`, fixed-point `1,407,573` B, Phase 1 `11/11`, Phase 2 `71/71`, Phase 3 `out=27`, GC `400k maxrss_kb=12676`, `kernel.elf 4541 B`, FLPK OK).
  - `python3 FLOW-CODE/scripts/conformance.py` → **`FLOWCODE_CONFORMANCE=PASS`** (`EXAMPLES_TOTAL=83 RC_STDOUT_OK=83`, `WAVE38_PHASE8=OK ex72=OK flat_i64=OK sse2=OK neg=5/5 r13_fuel=98 caps_extra=0`, `SUPPORTED_190_CONFORMANCE=OK covered=190/190`, `GC_LARGE_256K=OK maxrss_kb=17288`).
  - `python3 FLOW-CODE/scripts/fuzz_smoke.py` → **`FUZZ_SMOKE total=220 crashes=0 FUZZ_SMOKE=PASS`**.
  - `flow fmt FLOW-CODE/examples/phase1/01-hello.flow --check` → `ok`; `flow test FLOW-CODE/examples/phase1/01-hello.flow --json` → `{"passed":1,"failed":0,"total":1,...}`.

### 2026-12-22 — Wave 37 (`#158` `rc.*` & `#160` `refcell.*`; `190/221 SUPPORTED`)

- **Compiler & Runtime (`compiler_fc/main.flow`, `compiler_fc/native_x64.flow` → `bin/flowc` `1,376,935` B, SHA-256 `9cfdc6c8009f38392b33a7c2efaeb808e38c4290d5cc0153e0bc107b1ff440f6`):**
  - Registered `rc` and `refcell` in `@is_std_mod` (zero extra capability bits; Safe Core GC-allocated cells).
  - Added `nasm 2.16.01`-verified `rt_rc_refcell_blob` (`912` B, conditional `rt_live` IDs `183–196`, `5` `rt_alloc` patches, `Ok=1`/`Err=0`):
    - `rc.*` (`#158`, IDs `183–189`): `new`, `clone`, `get`, `set` (rejects mutation when `count > 1`), `drop` (decrements, zeroes payload at `0`, rejects double-drop), `count`, `is_valid`.
    - `refcell.*` (`#160`, IDs `190–196`): `new`, `borrow`, `borrow_mut`, `release_read`, `release_mut`, `try_set`, `borrow_state` enforcing aliasing exclusivity (multiple readers `state > 0` OR one exclusive writer `state == -1`).
  - `compiler_fc/flowc.flow` (`2,173,681` B, `231` compiler functions) passed 3-stage self-hosting fixed-point rebuild (`stage2 == stage3` byte-identical, `1,376,935` B). Total `bin/` = **`1,873,559` B** (`9/9` static W^X ELF64).
- **Example & Full Regression Gates:**
  - `examples/phase2/71-wave37-rc-refcell.flow` → `11,692` B native ELF64 → **`WAVE37_OK`** (`rc=0`, positive + negative exclusivity/drop/double-drop/reentrancy/null-handle checks, zero extra cap bits).
  - `env -i PATH=/usr/bin:/bin sh FLOW-CODE/scripts/verify.sh` → **`12/12 PASS`** (`SHA256SUMS` `9/9`, W^X `9/9`, fixed-point `1,376,935` B, Phase 1 `11/11`, Phase 2 `70/70`, Phase 3 `out=27`, GC `400k maxrss_kb=12676`, `kernel.elf 4541 B`, FLPK OK).
  - `python3 FLOW-CODE/scripts/conformance.py` → **`FLOWCODE_CONFORMANCE=PASS`** (`EXAMPLES_TOTAL=82 RC_STDOUT_OK=82`, `WAVE37=OK ex71=OK rc_excl=OK rc_drop=OK refcell_borrow=OK caps_extra=0`, `SUPPORTED_190_CONFORMANCE=OK covered=190/190`, `GC_LARGE_256K=OK maxrss_kb=17072`, `FEATURE_MATRIX total=221 supported=190 partial=0 deferred=31`).
  - `python3 FLOW-CODE/scripts/fuzz_smoke.py` → **`FUZZ_SMOKE total=220 crashes=0 FUZZ_SMOKE=PASS`**.
  - `flow fmt FLOW-CODE/examples/phase1/01-hello.flow --check` → `ok`; `flow test FLOW-CODE/examples/phase1/01-hello.flow --json` → `{"passed":1,"failed":0,"total":1,...}`.

### 2026-12-22 — Wave 36 (`flow_wasm` Objects/Maps/Mark-Sweep GC & `flow_pkg` Audited Ed25519 Signature Verification)

- **Phase 6 Self-Hosted WASM (`compiler_fc/flow_wasm.flow` → `bin/flow_wasm` `96,440` B, SHA-256 `a35e73c961d3b706b1a8f22b78010df175020f056fb1a2d7053eadbdb41e56a9`):**
  - Expanded Section 6 to 12 mutable globals (`g0..g11`) and reserved `16384..24575` for the GC root stack (`1,024` i64 slots).
  - Added `wasm_obj.*` (`new`, `tag`, `get`, `set`, `eq`), `wasm_map.*` (`new`, `len`, `has`, `get`, `del`, `set` with 2× growth), and mark-sweep `wasm_gc.*` (`alloc`, `root_push`, `root_pop`, `collect`, `live`, `heap_used`, `free_count`, `load`, `store`) with free-list reuse and use-after-free trapping.
  - `node v22.24.0` verified: `obj_ops.flow` (`1,405` B), `map_ops.flow` (`4,000` B), `gc_ops.flow` (`3,014` B, `hu1 == hu2` confirming block reuse), plus `3/3` trap tests (`gc_uaf.flow`, `map_missing.flow`, `obj_oob.flow` → `unreachable`).
- **Phase 5.4 Signed FLPK v2 Verification (`tools/flpk_crypto/flowpkg_crypto.c`, `compiler_fc/flow_pkg.flow` → `bin/flow_pkg` `56,753` B, SHA-256 `ae9fc66ac8b73a8f834243b7f2a72a689a442326bbeb0cc7902f9872c879b17f`):**
  - Added `#ifdef FLOWPKG_NO_OQS` build path compiling `tools/flpk_crypto/flowpkg_ed25519` against audited `libsodium` (`RFC8032_ED25519_KATS=OK`, `CHACHA20_POLY1305_256=OK`, `ARGON2ID_KDF=OK`, `HYBRID_X25519_ML_KEM_768=SKIPPED_NO_OQS`).
  - Wired `--pubkey`, `--trust`, and `--verifier` (auto-discovering `tools/flpk_crypto/flowpkg_ed25519`) into `flow_pkg verify`/`inspect`/`unpack` via `sys.run_timeout 5000`: verified unsigned backward compatibility, fail-closed on missing key/trust, downgrade rejection, valid signed verify/inspect/unpack, wrong-key rejection, tampered-signature rejection (valid FNV-1a64 recalculated), untrusted-signer rejection, and revoked-key rejection (`flpk_ed25519_sig=True`).
- **Full regression gates:**
  - `env -i PATH=/usr/bin:/bin sh FLOW-CODE/scripts/verify.sh` → **`12/12 PASS`** (`SHA256SUMS` `9/9`, W^X `9/9`, fixed-point `1,356,987` B, Phase 1 `11/11`, Phase 2 `69/69`, Phase 3 `out=27`, GC `400k maxrss_kb=13424`, `kernel.elf 4541 B`, FLPK OK).
  - `python3 FLOW-CODE/scripts/conformance.py` → **`FLOWCODE_CONFORMANCE=PASS`** (`EXAMPLES_TOTAL=81 RC_STDOUT_OK=81`, `WAVE36=OK wasm_obj=OK wasm_map=OK wasm_gc=OK wasm_traps=3/3 flpk_ed25519_sig=True`, `WASM_SELFHOSTED=OK hello_bytes=362 cap_bytes=242 node_exec=True`, `SUPPORTED_188_CONFORMANCE=OK covered=188/188`, `GC_LARGE_256K=OK maxrss_kb=16464`).
  - `python3 FLOW-CODE/scripts/fuzz_smoke.py` → **`FUZZ_SMOKE total=220 crashes=0 FUZZ_SMOKE=PASS`**.
  - `flow fmt FLOW-CODE/examples/phase1/01-hello.flow --check` → `ok`; `flow test FLOW-CODE/examples/phase1/01-hello.flow --json` → `{"passed":1,"failed":0,"total":1,...}`.
- **Benchmark snapshot (`sh FLOW-CODE/scripts/bench.sh`, 5 runs each):** `int_sum` `19.84 ms` (`4,501 B`), `mix_loop` `23.39 ms` (`4,612 B`), `str_churn` `110.09 ms` (`4,778 B`), `struct_scan` `7.85 ms` (`4,707 B`), `list_build` `25.74 ms` (`5,317 B`).

### 2026-12-22 — Phase 6 Self-Hosted WebAssembly v1 Core Backend (`compiler_fc/flow_wasm.flow` → `bin/flow_wasm`)

- **Binary:** `./FLOW-CODE/bin/flowc build FLOW-CODE/compiler_fc/flow_wasm.flow -o FLOW-CODE/bin/flow_wasm --native` → **`36,488` B** static W^X ELF64 (`R E` + `RW`, zero dynamic section, zero dependency on `archive/bootstrap-rust-stage0/`), SHA-256 `0492aaa04da162d768c9aad2c98bd816e7c119a98afe6783546e95547ed1aae3`. Total `bin/` = **`1,723,842` B** (`9/9 OK`).
- **Node v22.24.0 live execution:**
  - `examples/wasm_selfhosted/hello.flow` → **`281` B** `.wasm` (`\x00asm\x01\x00\x00\x00`) → `{"rc":0,"out":["FLOW_WASM_OK","13","55","BRANCH_OK"],"capDenied":null}` (strings in linear memory, multi-arg `@fn` call, counted loop sum, `yes ->`/`no ->` branch).
  - `examples/wasm_selfhosted/cap_deny.flow` → **`161` B** `.wasm` → `{"rc":-101,"out":[],"capDenied":"fs.read"}` (`ERR_UNSUPPORTED_CAP = -101` per `doc/ffi-c/flowcode_ffi.h`).
- **Full regression gates:**
  - `env -i PATH=/usr/bin:/bin sh FLOW-CODE/scripts/verify.sh` → **`12/12 PASS`** (`SHA256SUMS` `9/9`, W^X `9/9`, byte-identical `flowc` `1,293,452` B, Phase 2 `65/65`, GC `400k` `maxrss_kb=13564`).
  - `python3 FLOW-CODE/scripts/conformance.py` → **`FLOWCODE_CONFORMANCE=PASS`** (`77/77`, `WAVE31=OK ex66=OK neg=10/10`, `WASM_SELFHOSTED=OK hello_bytes=281 cap_bytes=161 node_exec=True`, `SUPPORTED_178_CONFORMANCE=OK covered=178/178`, GC `256 KiB` `maxrss_kb=16636`).
  - `python3 FLOW-CODE/scripts/fuzz_smoke.py` → **`FUZZ_SMOKE total=220 crashes=0 FUZZ_SMOKE=PASS`**.
  - `flow fmt --check` → `hello.flow: ok`, `cap_deny.flow: ok`.

### 2026-12-22 — Wave 31 (`#156` `mem.size_of`/`align_of`, `#202` `#[repr(C)]`, `#203` `#[no_mangle]`/`#[export_name]`)

- **Compiler (`compiler_fc/main.flow`):**
  - Added `@c_abi_type_width`, `@c_abi_type_align`, `@valid_c_ident`, and `@parse_export_name_attr` helpers (zero runtime bloat).
  - `#156`: compile-time `mem.size_of <Type>` and `mem.align_of <Type>` for scalars, fixed arrays `T[N]`, `@packed`, `#[repr(C)]`, and plain `#Struct` (`fields * 8`).
  - `#202`: `#[repr(C)]` computes exact Linux x86-64 natural field alignment and trailing padding; queried via `packed.is_repr_c`, `packed.align_of`, `packed.size_of`, `packed.offset_of`, `packed.assert_size`, `packed.assert_offset`, `mem.size_of`, and `mem.align_of`. Cross-checked against `gcc 12.2.0` (`sizeof=32, _Alignof=8, offsets=0,4,8,16,24`) → **`GCC_ABI_PARITY=OK`**.
  - `#203`: `#[no_mangle]` and `#[export_name = "..."]` validate C identifier syntax, `@fn`-only placement, and uniqueness; queried via `mem.export_name`.
- **Self-hosted fixed point:** `python3 FLOW-CODE/scripts/gen-flowc.py` → `2,092,489` B (`231` compiler functions). Double fixed-point rebuild: `stage1 = stage2 = 1,293,452` B (`cmp` **byte-identical**, SHA-256 `c478dcd4c3e22132ac3ef756dc2ef52c0ca8b584737bc11c4e29bb33f389c199`). Total `bin/` = **`1,687,354` B**; `bin/SHA256SUMS` refreshed (`8/8 OK`).
- **Wave 31 fixture & negative tests:** `examples/phase2/66-wave31-abi-layout.flow` (`4,775` B native ELF64) → **`WAVE31_OK`**; `10/10` negative compile-time rejections (`repr_c_and_packed`, `repr_c_on_fn`, `repr_c_bad_field`, `export_on_struct`, `export_bad_ident`, `export_dup`, `export_empty`, `size_of_unknown`, `align_of_unknown`, `export_name_missing`); `flow fmt --check` → `ok`; `flow test --json` → `{"passed":1,"failed":0,"total":1,...}`.
- **Full regression gates:**
  - `env -i PATH=/usr/bin:/bin sh FLOW-CODE/scripts/verify.sh` → **`12/12 PASS`** (W^X `8/8`, byte-identical `1,293,452` B, Phase 1 `11/11`, Phase 2 `65/65`, GC `400k` `maxrss_kb=12948`, `boot.flow` `4,541` B).
  - `python3 FLOW-CODE/scripts/conformance.py` → **`FLOWCODE_CONFORMANCE=PASS`** (`77/77` examples, `WAVE31=OK ex66=OK neg=10/10`, `SUPPORTED_178_CONFORMANCE=OK covered=178/178`, `FEATURE_MATRIX total=221 supported=178 partial=0 deferred=43`, GC `256 KiB` `maxrss_kb=14980`).
  - `python3 FLOW-CODE/scripts/fuzz_smoke.py` → **`FUZZ_SMOKE total=220 crashes=0 FUZZ_SMOKE=PASS`**.

### 2026-12-22 — Wave 30 (Batch B5 `#106`, `#107`, `#111`, `#112`, `#164` `sys.sleep_ms`, Phase 7D.1 Packed LE Read/Write)

- **Compiler & runtime (`compiler_fc/main.flow`, `compiler_fc/native_x64.flow`):**
  - `#164` `sys.sleep_ms`: added cap bit `32` in `@cap_bit` and inline Linux `SYS_nanosleep` (`35`) emission (`<= 0` returns `0` immediately).
  - `#106` `collections.enumerate`: `rt_list_enum` (slot `151`) returning `list<list<T>>` of `[idx, elem]` pairs.
  - `#107` `collections.zip`: `rt_list_zip` (slot `152`) returning `list<list<T>>` of `[a[i], b[i]]`, truncated to `min(len_a, len_b)`.
  - `#111` `collections.peek`: non-mutating `Option<T>` lookup reusing `rt_list_at` (slot `16`).
  - `#112` `collections.collect`: materializes a fresh independent `list<T>` copy reusing `rt_list_slice` (slot `65`).
  - Phase 7D.1 complete: runtime `packed.read_u16_le`/`u32_le`/`u64_le`/`i16_le`/`i32_le` (slot `153`) and `packed.write_u16_le`/`u32_le`/`u64_le` (slot `154`) over shared `259` B `rt_packed_buf_blob` with out-of-bounds trap exit `1` (`"packed buffer out of bounds\n"`).
- **Self-hosted fixed point:** `python3 FLOW-CODE/scripts/gen-flowc.py` → `2,056,624` B (`227` compiler functions). Double fixed-point rebuild: `stage1 = stage2 = 1,280,277` B (`cmp` **byte-identical**, SHA-256 `198a639ed3bdd56d9c273a11bef5accb69f6a869c3ce25a8d7ac6b4369f06672`). Total `bin/` = **`1,674,179` B**; `bin/SHA256SUMS` refreshed (`8/8 OK`).
- **Wave 30 fixture & negative tests:** `examples/phase2/65-wave30-b5-packed-sleep.flow` (`10,524` B native ELF64) → **`WAVE30_OK`**; `2/2` runtime OOB traps (`read_u32_le_oob`, `write_u16_le_neg`, exit `1` + stderr `"packed buffer out of bounds"`); `2/2` direct-call arity rejections (`read_u16_le_arity`, `write_u32_le_arity`); `flow fmt --check` → `ok`; `flow test --json` → `{"passed":1,"failed":0,"total":1,...}`.
- **Full regression gates:**
  - `env -i PATH=/usr/bin:/bin sh FLOW-CODE/scripts/verify.sh` → **`12/12 PASS`** (W^X `8/8`, byte-identical `1,280,277` B, Phase 1 `11/11`, Phase 2 `64/64`, GC `400k` `maxrss_kb=12992`, `boot.flow` `4,541` B).
  - `python3 FLOW-CODE/scripts/conformance.py` → **`FLOWCODE_CONFORMANCE=PASS`** (`76/76` examples, `WAVE30=OK ex65=OK oob=2/2 neg=2/2`, `SUPPORTED_175_CONFORMANCE=OK covered=175/175`, `FEATURE_MATRIX total=221 supported=175 partial=0 deferred=46`, GC `256 KiB` `maxrss_kb=16276`).
  - `python3 FLOW-CODE/scripts/fuzz_smoke.py` → **`FUZZ_SMOKE total=220 crashes=0 FUZZ_SMOKE=PASS`**.

### 2026-12-22 — Wave 29 (`#019`, `#153`, `#154`, `#165`, `#197`, `#199`, Packed Runtime Ops), Phase 5.4 Trust Lifecycle & Phase 6 C Embedding Runtime

- **Wave 29 compiler changes (`compiler_fc/main.flow`, `compiler_fc/native_x64.flow`):**
  - Added `@b4b_eval_cfg` and line-preserving Pass 0 in `@b4b_preprocess` for `#[cfg(os="linux")]`, `#[cfg(arch="x86_64")]`, and `#[cfg(not(...))]` (`#197`) plus `@inline` / `#[inline]` advisory function hints (`#199`).
  - Added Pass 3 generic trait-bound parsing & validation `@fn<T: Trait>` (`#019`, supporting spaces inside bounds, `,`-separated type params, and `+` multi-bounds). Fast-path trigger checks only token 0 (`<`) so `list<T>` parameter annotations never trigger full preprocessing on `compiler_fc/flowc.flow`.
  - Added `mem.swap a b` (`#153`, mutable same-type bindings), `mem.replace a new_val` (`#154`, returns previous value), `sys.cpu_count` (`#165`, Linux `SYS_sched_getaffinity` = `204` popcount with `>= 1` fallback), and runtime `packed.mask_u8`/`mask_u16`/`mask_u32`/`sign_ext_i8`/`sign_ext_i16`/`sign_ext_i32` (Phase 7D.1) using `nasm 2.16.01` + `objdump -D`-verified zero-relocation x86-64 sequences.
- **Self-hosted fixed point:** `python3 FLOW-CODE/scripts/gen-flowc.py` → `2,030,127` B (`227` compiler functions). Double fixed-point rebuild: `stage1 = stage2 = 1,259,270` B (`cmp` **byte-identical**, SHA-256 `042b4fbd1f79df48acd10e72c1add69a6b83ea49f81f3a892f6a7d90277e36c4`). Total `bin/` = **`1,653,172` B**; `bin/SHA256SUMS` refreshed (`8/8 OK`).
- **Wave 29 fixture & negative tests:** `examples/phase2/64-wave29-features.flow` (`3,875` B native ELF64) → **`WAVE29_OK`**; `7/7` negative compile-time rejections (`unknown_trait_bound`, `swap_immutable`, `swap_type_mismatch`, `replace_immutable`, `cfg_malformed`, `inline_orphan`, `packed_rt_arity`) passed with exact source line numbers; `flow fmt --check` → `ok`; `flow test --json` → `{"passed":1,"failed":0,"total":1,...}`.
- **Phase 5.4 trust-root / key-rotation / revocation (`tools/flpk_crypto/`):** `FLOW_BIN_DIR="$PWD/FLOWDE/FLOW-CODE/bin" bash FLOWDE/FLOW-CODE/tools/flpk_crypto/build_and_test.sh` → **`KEY_ROTATION_TRUST_LIFECYCLE=OK`**, **`FLPK_CRYPTO_PQC=PASS`** (ASan/UBSan). `bin/flow_pkg` integration remains open.
- **Phase 6 C embedding runtime (`tools/ffi_runtime/`):** `bash FLOWDE/FLOW-CODE/tools/ffi_runtime/build_and_test.sh` → **`FLOWCODE_FFI_EMBED=PASS`** (`FFI_ABI_VERSION=OK`, `FFI_NULL_CHECKS=OK`, `FFI_INVALID_UTF8=OK`, `FFI_DECODE_ERROR=OK`, `FFI_CAP_DENY=OK`, `FFI_EXEC_V1=OK`, `FFI_EXEC_V2=OK`, zero warnings/leaks under `-Werror -fsanitize=address,undefined`, using active `bin/flowc emit` with zero dependency on `archive/bootstrap-rust-stage0/`). Self-hosted WASM compiler backend remains open.
- **Full regression gates:**
  - `env -i PATH=/usr/bin:/bin sh FLOW-CODE/scripts/verify.sh` → **`12/12 PASS`** (W^X `8/8`, byte-identical `1,259,270` B, Phase 1 `11/11`, Phase 2 `63/63`, GC `400k` `maxrss_kb=13504`, `boot.flow` `4,541` B).
  - `python3 FLOW-CODE/scripts/conformance.py` → **`FLOWCODE_CONFORMANCE=PASS`** (`75/75` examples, `WAVE29=OK ex64=OK neg=7/7`, `SUPPORTED_170_CONFORMANCE=OK covered=170/170`, `FEATURE_MATRIX total=221 supported=170 partial=0 deferred=51`, GC `256 KiB` `maxrss_kb=15868`).
  - `python3 FLOW-CODE/scripts/fuzz_smoke.py` → **`FUZZ_SMOKE total=220 crashes=0 FUZZ_SMOKE=PASS`**.

### 2026-12-23 — B4 `#005` Freestanding Fixed-Address Globals

- **Contract & implementation:** `compiler_fc/flow_freestanding.flow` now accepts `@global <name> <u8|u16|u32|u64> <address>` only in `@no_std`/`@kernel` sources. Bindings require nonzero naturally aligned, non-overlapping addresses; they do not allocate, reserve, or initialize memory. `global.load` reads into `RAX`, `global.store` writes an integer literal or current `RAX` (narrow writes retain low bits), and `global.assert` traps on a width-masked mismatch. Hosted Safe Core and `.flowc` v1/v2 are unchanged.
- **Fixture:** `./bin/flow freestanding examples/kernel/global_test.flow /tmp/globals_official.elf` → Multiboot2 ELF64 **`4,731` B**. It tests u8/u16/u32/u64 access, RAX copying, truncation, and assertions. Live `timeout 3 qemu-system-x86_64 -kernel /tmp/globals_official.elf -serial stdio -display none -no-reboot -m 64M` printed **`GLOBALS_OK`**; timeout exit `124` is expected because the fixture halts after the serial success marker. The emitted segment has zero Linux syscall bytes.
- **Negative checks:** `scripts/conformance.py::run_freestanding_check` rejects duplicate names, overlapping ranges, unaligned addresses, and undeclared names; all four pass. The same check confirms the emitted address and valid Multiboot2 header.
- **Release binary:** `./bin/flowc build compiler_fc/flow_freestanding.flow -o bin/flow_freestanding --native` → **`76,160` B**, SHA-256 `5a389258670293a3e8df382ea8b629badd6efd2af092062f6ebf322950c391d3`. `bin/SHA256SUMS` refreshed; all **8/8** hashes match from the workspace parent.
- **Regression:** `env -i PATH=/usr/bin:/bin sh FLOW-CODE/scripts/verify.sh` (from `/home/mrflow/Projects/FlowCode`) → **12/12 PASS**, fixed-point compiler byte-identical, W^X `8/8`, GC `400k` `maxrss_kb=10116`; `python3 scripts/conformance.py` → **74/74 examples, 164/164 Supported, 57 Deferred**, GC `maxrss_kb=11856`; `python3 scripts/fuzz_smoke.py` → **220 cases, 0 crashes**; `./bin/flow fmt examples/kernel/global_test.flow --check` → **PASS**.

### 2026-12-23 — Phase 5.3 AFL++ QEMU-Mode Fuzzing

- **Toolchain:** installed AFL++ `v4.09c` under `$HOME/.local/src/AFLplusplus`; `make source-only` and `qemu_mode/build_qemu_support.sh` built `afl-qemu-trace`. The QEMU-mode script's instrumentation checks passed. Meson `1.3.2` and the required compiler/build libraries were already present.
- **Runner:** added `scripts/fuzz_afl.py` to prepare reproducible source, FLWC, FLPK, and freestanding seed corpora and run bounded AFL++ campaigns. Campaign results are read from AFL++ 4.09c's `corpus_count`, `saved_crashes`, and `saved_hangs` statistics; nonzero crashes or hangs fail the run.
- **Local campaign:** `env -u LD_PRELOAD AFL_PATH="$HOME/.local/src/AFLplusplus" python3 scripts/fuzz_afl.py --duration 5 --out-dir /tmp/flowcode-afl-campaign-validation` → **`AFL_COVERAGE_FUZZ=PASS`**; parser `8,916` executions / `358` corpus entries, artifact `11,659` / `15`, package `10,409` / `11`, freestanding `11,580` / `13`; all four reported **0 crashes and 0 hangs**.
- **Seed preparation:** `python3 scripts/fuzz_afl.py --prepare-only --out-dir /tmp/flowcode-afl-validation` → **PASS**, with `64` parser, `11` artifact, `8` package, and `9` freestanding seeds.
- **Regression:** `env -i PATH=/usr/bin:/bin sh scripts/verify.sh` → **12/12 PASS**; `python3 scripts/conformance.py` → **74/74 examples, 163/163 supported**; `python3 scripts/fuzz_smoke.py` → **220 cases, 0 crashes**. Python compilation and local YAML parsing of `.github/workflows/fuzz.yml` also passed.
- **Status:** local build, campaigns, and workflow syntax are validated. The GitHub Actions API currently reports no workflows for the configured remote repository, and the local workflow file has not been confirmed on that remote. No hosted run has been observed; Phase 5.3 remains open until the workflow is published and succeeds on a hosted runner.
- **Follow-up verification (2026-12-23):** repeated `env -i PATH=/usr/bin:/bin sh scripts/verify.sh` → **12/12 PASS** (GC `400k` `maxrss_kb=10120`); `python3 scripts/conformance.py` → **74/74**, **163/163** (GC `maxrss_kb=11720`); `python3 scripts/fuzz_smoke.py` → **220 cases, 0 crashes**; `bash tools/flpk_crypto/build_and_test.sh` → **`FLPK_CRYPTO_PQC=PASS`** (Ed25519, Hybrid ML-DSA-65, Hybrid SLH-DSA; all tamper cases rejected). `cargo fmt --check` and `cargo check --locked` for the task-counter host passed with explicit user `RUSTUP_HOME`/`CARGO_HOME`; local Markdown links in the updated docs passed. Binary checksums remained unchanged.
- **Extended local campaign (2026-12-23):** `env -u LD_PRELOAD AFL_PATH="$HOME/.local/src/AFLplusplus" python3 scripts/fuzz_afl.py --duration 60 --out-dir /tmp/flowcode-afl-follow-up` → **`AFL_COVERAGE_FUZZ=PASS`**. Per-target results: parser `117,259` executions / `1,022` corpus entries; artifact `135,737` / `15`; package `132,000` / `12`; freestanding `133,231` / `13`; **all four had 0 crashes and 0 hangs**. This is a local campaign, not hosted CI evidence.
- **Phase 6 prototype recheck (2026-12-23):** `RUSTUP_HOME=/home/mrflow/.rustup CARGO_HOME=/home/mrflow/.cargo cargo build --locked --manifest-path examples/wasm/Cargo.toml --target wasm32-unknown-unknown --release` and `node examples/wasm/run.mjs` → archived Rust stage-0 WASM prototype **PASS** (`1,115,057` B; expected stdout and capability denial). `bash examples/ffi-c/run.sh` → **3/3** Rust-host-to-C math tests + demo **PASS**; `gcc -std=c11 -fsyntax-only -Wall -Wextra -Wpedantic -Werror` against `doc/ffi-c/flowcode_ffi.h` → **PASS**. These are example/prototype checks only; they do not close the newly documented self-hosted WASM/C embedding residual.
- **Final regression after documentation sync (2026-12-23):** `env -i PATH=/usr/bin:/bin sh scripts/verify.sh` → **12/12 PASS** (GC `400k` `maxrss_kb=10008`); `python3 scripts/conformance.py` → **74/74 examples, 163/163 supported** (GC `256 KiB` `maxrss_kb=11688`); `python3 scripts/fuzz_smoke.py` → **220/220, 0 crashes**; documentation local links/open-only roadmap check → **PASS** (`12` docs, `0` completed roadmap checkboxes); `sha256sum -c FLOW-CODE/bin/SHA256SUMS` from the parent workspace → **8/8 PASS**.

### 2026-12-23 — Phase 4 Task-Counter Package Lifecycle

- **Implementation:** added `examples/phase4/task_counter_host/appctl.sh` for per-user install, launch, and uninstall. Installation verifies and safely unpacks FLPK, validates its name/exact capability mask plus the TOML manifest's required `stdin`/`stdout` capabilities, adds a controller ownership marker, and atomically moves the package into the app directory. Uninstall requires that marker, preserving unrelated directories. Launch builds the worker and host against the installed package's worker and Slint UI. Re-launch after a graceful close covers restart. These capability checks are preflight validation, not an OS sandbox.
- **Capability boundary:** updated `flowapp.toml` to declare both pipe capabilities. A valid archive installed successfully; an archive with mask `8` was rejected with `unsupported_capability:package_caps`, and one whose manifest omitted `stdin` was rejected with `unsupported_capability:stdin`; neither installed an app directory.
- **Package:** `./bin/flow pkg pack examples/phase4/task_counter -o /tmp/flowcode-lifecycle-final/task_counter-current.flowpkg --name task_counter --version 0.1.0 --entry flowapp.toml --caps 12` → **7 files, 16,522 B**, SHA-256 `47fb5f812fccbf87c899e64e3395f54124f88d5a6ef82e66e662bd5f6fe5012f`. A second package built from the same sources compared byte-identically.
- **Native lifecycle:** `FLOWCODE_APP_HOME=/tmp/flowcode-lifecycle-final/installed examples/phase4/task_counter_host/appctl.sh install /tmp/flowcode-lifecycle-final/task_counter.flowpkg` → verified and installed. With `DISPLAY=:0` and `env -u LD_PRELOAD`, the installed app opened a visible window; Add, Complete, and Close were exercised. The app was launched a second time after closing, then closed through the window manager; both launches exited `0`. `appctl.sh uninstall` removed the installed directory.
- **Checks:** `sh -n examples/phase4/task_counter_host/appctl.sh examples/phase4/task_counter_host/run.sh`, `cargo fmt --manifest-path examples/phase4/task_counter_host/Cargo.toml --check`, package verify/unpack, both capability-denial cases, Add/Complete/Close clicks, two successful GUI launches, safe uninstall, and preservation of an unrelated directory → **PASS**. The final documented archive also passed install/uninstall.
- **Regression after the manifest and host changes:** `env -u LD_PRELOAD bash -c 'cd /home/mrflow/Projects/FlowCode/FLOW-CODE && env -i PATH=/usr/bin:/bin sh scripts/verify.sh && python3 scripts/conformance.py && python3 scripts/fuzz_smoke.py && RUSTUP_HOME="$HOME/.rustup" CARGO_HOME="$HOME/.cargo" cargo check --locked --manifest-path examples/phase4/task_counter_host/Cargo.toml'` → verification **12/12**, conformance **74/74 examples / 163/163 supported**, deterministic fuzz **220 cases / 0 crashes**, and locked native-host check **PASS**.
- **Final conformance after package-document changes:** `env -u LD_PRELOAD python3 scripts/conformance.py` → **74/74 examples**, **163/163 supported**, FLPK check **PASS**, GC `maxrss_kb=11868`; `env -u LD_PRELOAD python3 scripts/fuzz_smoke.py` → **220 cases, 0 crashes**.
- **Crypto compatibility:** `env -u LD_PRELOAD bash tools/flpk_crypto/build_and_test.sh` → **`FLPK_CRYPTO_PQC=PASS`** against the final app bundle; unsigned (`16,517` B), Ed25519 (`16,589` B), Hybrid ML-DSA-65 (`19,898` B), and Hybrid SLH-DSA (`24,445` B) packages were verified and all tampered packages were rejected. The C harness remains separate from `bin/flow_pkg`.
- No FlowCode compiler or release binary changed.

### 2026-12-23 — Phase 4 Native Slint Host

- **Implementation:** added `examples/phase4/task_counter_host/` with a Rust/Slint `1.19.1` host and locked `serde_json 1.0.157` dependencies. The host compiles the existing Slint UI, launches the FlowCode worker (`11,124` B), handles Add/Complete requests over sequential NDJSON, displays worker errors, and sends `shutdown` on close with a two-second graceful-exit deadline. `run.sh` falls back to the writable per-user Rust/Cargo homes when inherited paths are not writable.
- **Packaging boundary:** the first full regression run showed that putting the Rust host inside `task_counter/` changed the files included by `flow pkg pack`. Moved the host to the sibling `examples/phase4/task_counter_host/`; package tests then passed without changing packager behavior.
- **Native lifecycle:** `env -u LD_PRELOAD DISPLAY=:0 FLOWC_BIN=./bin/flowc sh examples/phase4/task_counter_host/run.sh` → opened the native window; keyboard activation exercised Add, Complete, and Close; host and worker exited with status `0`. A separate `wmctrl -c 'FlowCode Task Counter'` window-manager close also exited `0`; repeated start/close completed with status `0`.
- **Verification:**
  - `env -i PATH=/usr/bin:/bin sh scripts/verify.sh` (from repository root) → **`12/12 PASS`**, checksum `8/8`, W^X `8/8`, fixed-point rebuild byte-identical (`1,240,429` B), Phase 1 `11/11`, Phase 2 `62/62`, GC `400k` `maxrss_kb=10004`, deterministic FLPK v1 pack/verify/unpack.
  - `python3 scripts/conformance.py` → **`FLOWCODE_CONFORMANCE=PASS`**, `74/74` examples, `163/163` supported features, matrix `221 = 163 + 0 + 58`, GC `256 KiB` `maxrss_kb=11644`.
  - `python3 scripts/fuzz_smoke.py` → **`FUZZ_SMOKE total=220 crashes=0 FUZZ_SMOKE=PASS`**.
  - `RUSTUP_HOME=$HOME/.rustup CARGO_HOME=$HOME/.cargo cargo check --locked --manifest-path examples/phase4/task_counter_host/Cargo.toml`, `cargo fmt --manifest-path examples/phase4/task_counter_host/Cargo.toml --check`, and `cargo build --locked --manifest-path examples/phase4/task_counter_host/Cargo.toml` → **PASS**.
  - `env -u LD_PRELOAD ./bin/flow fmt examples/phase1/01-hello.flow --check` → `ok`; `env -u LD_PRELOAD ./bin/flow test examples/phase1/01-hello.flow --json` → `passed=1 failed=0`; Slint schema check → exit `0`.
  - `env -u LD_PRELOAD node examples/phase4/task_counter/bridge.mjs` → **`TASK_COUNTER_IPC_BRIDGE=OK`**, state summary `total=2 done=1 remaining=1`, runaway-worker heartbeat passed.
- No FlowCode compiler or release binary changed; checksums remain the release baseline in [RELEASE_MANIFEST.md](./RELEASE_MANIFEST.md).

### 2026-12-23 — Roadmap Documentation Sync & Full Prerequisite Check

- **Documentation:** synchronized current inventory totals (`163 SUPPORTED`, `0 PARTIAL`, `58 DEFERRED`), release binary sizes/hashes, package version claims, and open Phase 4–8 work across README, architecture, roadmap, handoff, skill, requirements, ABI, and threat-model docs. Added missing roadmap residuals for native GUI hosting, signed package integration, and continuous fuzz CI.
- **Prerequisites:** Node.js `v22.24.0` / npm `10.9.9`, CMake `3.31.6`, Rust `1.100.1` + `wasm32-unknown-unknown`, Slint viewer `1.19.1`, QEMU `8.2.2`, NASM `2.16.01`, OVMF firmware files, system `libsodium-dev` / `libssl-dev`, and static `liboqs 0.17.0` confirmed installed. The host exports `LD_PRELOAD=/usr/lib/x86_64-linux-gnu/libflowork-glass.so`; the ASan crypto suite was run with `env -u LD_PRELOAD` to avoid sanitizer runtime ordering conflicts.
- **Verification:**
  - `env -i PATH=/usr/bin:/bin sh FLOW-CODE/scripts/verify.sh` (from workspace parent) → **`12/12 PASS`**, `SHA256SUMS 8/8`, W^X `8/8`, fixed-point `flowc` **`1,240,429` B** byte-identical, Phase 1 `11/11`, Phase 2 `62/62`, GC `400k` `maxrss_kb=10056`.
  - `python3 scripts/conformance.py` → **`FLOWCODE_CONFORMANCE=PASS`**, `74/74` examples, `163/163` supported features, GC `256 KiB` `maxrss_kb=11804`.
  - `python3 scripts/fuzz_smoke.py` → **`FUZZ_SMOKE total=220 crashes=0 FUZZ_SMOKE=PASS`**.
  - `cargo build --manifest-path examples/wasm/Cargo.toml --release --target wasm32-unknown-unknown` + `node examples/wasm/run.mjs` → **PASS**, WASM `1,115,057` B, expected stdout and capability-denial behavior.
  - `bash examples/ffi-c/run.sh` → **3/3 Rust tests PASS** and demo output `9`.
  - `env -u LD_PRELOAD bash tools/flpk_crypto/build_and_test.sh` → **`FLPK_CRYPTO_PQC=PASS`**, Ed25519, ChaCha20-Poly1305, Argon2id, ML-KEM-768, and signed Ed25519 / Hybrid ML-DSA / Hybrid SLH-DSA verify + tamper rejection.
  - `slint-viewer --edition 1.19 --check examples/phase4/task_counter/ui/app.slint` → exit `0`.
- No compiler or release binary was changed; the verified binary manifest remains the release baseline in `doc/RELEASE_MANIFEST.md`.

### 2026-12-23 — Unified CLI `FLOW_BIN_DIR` Resolution

- **Fix:** `compiler_fc/flow.flow` now resolves sibling tools through `FLOW_BIN_DIR` before existing relative and applet fallbacks. `scripts/conformance.py` sets `FLOW_BIN_DIR` in its clean environment.
- **Rebuild:** `./bin/flowc build compiler_fc/flow.flow -o bin/flow --native` → **`17,819` B**, SHA-256 `2f85256b37878a56ba9115fb6cec2878a0cf25b1e7d91d09d06f1333f4733fc3`.
- **Verification:**
  - `env -i PATH=/usr/bin:/bin sh FLOW-CODE/scripts/verify.sh` → **`12/12 PASS`**.
  - `python3 FLOW-CODE/scripts/conformance.py` → **`FLOWCODE_CONFORMANCE=PASS`** (`74/74` examples).
  - `python3 FLOW-CODE/scripts/fuzz_smoke.py` → **`FUZZ_SMOKE total=220 crashes=0 FUZZ_SMOKE=PASS`**.
  - Temporary-cwd smoke: `flow run cwd.flow` from `/tmp` returned the temporary absolute cwd and exit `0` with `FLOW_BIN_DIR` set.

### 2026-12-22 — Wave 28: Batch B4b Complete (`#016`, `#017`, `#020`, `#023`, `#043` → `163/221 SUPPORTED`)

- **Compiler & Module Loader (`compiler_fc/main.flow`):**
  - Added header-gated `@b4b_preprocess` (trimmed line-start scan for `"mod "`, `"impl "`, `"trait "` avoiding unnecessary passes on comments/strings inside `flowc.flow`) and `@load_module_recursive_r(..., root_dir)`:
    - `#023`: `self::`, `super::`, `parent::`, `crate::`, `root::`, chained `super::`/`parent::`, `::` → `/`, default alias = last segment or `as <alias>`, rejecting `..`, absolute, empty, and root-escaping paths.
    - `#020`: inline `mod <name>` (nested `mod`, structs & functions inside `mod`, self-refs and dotted call/type rewrites, invalid/duplicate name rejection).
    - `#016`: `impl <Type>` with `#Struct`/`#Enum` validation, duplicate method rejection, mangled `@Type__method`, direct `Type.method` and pipeline `v -> Type.method`.
    - `#017`: `trait <Trait>` + `impl <Trait> for <Type>` validating trait & type existence, required methods, exact arity, `:#Self` → `:#<Type>` substitution, multi-type static dispatch.
    - `#043`: `<val> -> matches <pattern> [-> <dst>]` in Pass 2 pipeline lowering (`_`, `true`/`false`, `"string"`, `int`, qualified `Enum.Variant`, unqualified `Variant`, `|` or-patterns) emitting existing `GetEnumTag` + `Eq` + `Or` ops.
  - **Bugfix (from Wave 27):** changed `pk_ckind` for `packed.is_packed` / `packed.assert_*` from `2` (float) to `3` (bool). `62-wave27-escape-packed.flow` (`7,003` B) now outputs `packed=20:4:12:4:true:false`.
- **Fixed Point & Zero-Bloat:**
  - `python3 FLOW-CODE/scripts/gen-flowc.py` → `1,976,098` B (`226` compiler functions).
  - 3-stage self-hosting fixed-point rebuild: `stage1 = stage2 = stage3 = 1,240,429` B (`cmp` **byte-identical**, SHA-256 `cca83f85b50f2545180bfd3de0262d84ef0f9ce17bcc9030f25ad734ead89486`); total `bin/` = **`1,625,945` B**.
  - `FLOW-CODE/examples/phase2/63-wave28-batch4b.flow` (`7,679` B, native + `flow_debug run` VM parity): `mod=42:21:3:4`, `impl=8:32`, `trait=42:25`, `matches=true:false:true:true:true:false:true:true`, `WAVE28_OK`.
  - `FLOW-CODE/examples/phase2/w28_modpaths/main.flow` (`4,953` B): `modpaths=50`.
  - Zero-bloat `examples/phase1/01-hello.flow`: Wave 27 `1,827` B vs Wave 28 **`1,827` B**.
  - Negative compile-time rejections (`8/8`, exit `1`): `missing_trait_method`, `trait_arity_mismatch`, `unknown_impl_type`, `unknown_trait`, `dup_inline_mod`, `mod_escape`, `mod_traversal`, `unknown_match_variant`.
- **Full Regression Suite (after installing Wave 28 `flowc`):**
  - `env -i PATH=/usr/bin:/bin sh FLOW-CODE/scripts/verify.sh` → **`12/12` PASS** (Phase 1 `11/11`, Phase 2 `62/62`, Phase 3 `out=27`, `GC 400k` `rc=0 maxrss_kb=13060`, fixed-point byte-identical `1,240,429` B, W^X `8/8 OK`, SHA256SUMS `8/8 OK`).
  - `python3 FLOW-CODE/scripts/conformance.py` → **`FLOWCODE_CONFORMANCE=PASS`** (`74/74`, `GC_LARGE_256K=OK maxrss_kb=15596`, `WAVE28_BATCH4B=OK ex63=OK vm_parity=OK modpaths=OK neg=8/8`, `SUPPORTED_163_CONFORMANCE=OK covered=163/163`, `FEATURE_MATRIX total=221 supported=163 partial=0 deferred=58`).
  - `python3 FLOW-CODE/scripts/fuzz_smoke.py` → **`FUZZ_SMOKE total=220 crashes=0 FUZZ_SMOKE=PASS`**.
  - `npx --yes tsx --test src/utils/parsers.test.ts` → **`4/4` PASS**.

### 2026-12-22 — Wave 27: Phase 8 Step 8.6 Stack-Unboxed Structs & Phase 7D.1 Hosted `@packed` Layout

- **Phase 8 Step 8.6 (`compiler_fc/native_x64.flow`):**
  - Pre-scan (gated on `ph_opt_ok == 1`, unshielded & non-`@const_time`, after moving `ph_jmp_tgt` before `frame_bytes`) identifies non-escaping `StructCtor(ob) + StoreLocal(s)` locals (`1 <= fcnt <= 8`, `s >= pc`, single store, every `LoadLocal(s)` immediately followed by `GetField(ob, f)` and not a jump target, not referenced by `FormatString`).
  - Fields live directly in stack frame slots `[rbp + slot_disp(base + f)]` (automatically scanned by FlowCode's conservative mark-sweep GC), with zero `rt_alloc`, zero extra frame bytes when none qualify, and fused `LoadLocal(s) + GetField(ob, f) (+ StoreLocal(dst))`.
- **Phase 7D.1 (`compiler_fc/main.flow`):**
  - Added `@packed` attribute (Pass 1 validation + Pass 2 skip) enforcing fixed-width scalar/array types (`u8/i8/bool`, `u16/i16`, `u32/i32`, `u64/i64/usize/int`, `T[N]`), exact byte-offset/size tracking, and compile-time `packed.size_of`, `packed.offset_of`, `packed.width_of`, `packed.is_packed`, `packed.assert_size`, `packed.assert_offset` (zero runtime bloat, `.flowc` v1/v2 wire format unchanged).
- **Fixed Point & Zero-Bloat:**
  - `python3 FLOW-CODE/scripts/gen-flowc.py` → `1,931,556` B (`218` compiler functions).
  - 3-stage self-hosting fixed-point rebuild: `stage1 = stage2 = stage3 = 1,215,938` B (`cmp` **byte-identical**, SHA-256 `9ac968832e25581def433d84f734c2bc35c6924a0d9a3a0cbe3d47307c9a8b48`); total `bin/` = **`1,601,454` B**.
  - `FLOW-CODE/examples/phase2/62-wave27-escape-packed.flow` (`6,959` B): `stack_sum=501500`, `gc_tag=t_499:124750`, `esc_sum=42`, `packed=20:4:12:4:1:0`, `WAVE27_OK`.
  - Zero-bloat `examples/phase1/01-hello.flow`: Wave 26 `1,827` B vs Wave 27 **`1,827` B**.
  - Negative `@packed` compile-time rejections (`5/5`, exit `1`): `string` field rejected, `assert_size` mismatch rejected, `assert_offset` mismatch rejected, `@packed` before `@fn` rejected, `@packed` before `#Enum` rejected.
- **Benchmark Wave 27 (`sh FLOW-CODE/scripts/bench.sh`, exact outputs verified):**

| Workload | Compile (ms) | Size (B) | Med (ms) | Mean (ms) | RSS (KiB) | Stdout |
|---|---:|---:|---:|---:|---:|---|
| `int_sum` | `6.75` | `4,501` | `18.80` | `19.47` | `12,868` | `12500002500000` |
| `mix_loop` | `7.09` | `4,612` | `28.22` | `29.74` | `12,868` | `-2960081089534895615` |
| `str_churn` | `7.61` | `4,778` | `80.70` | `84.28` | `13,076` | `item_199999` |
| `struct_scan` | `21.81` | **`4,707`** (`-41` B) | **`7.01`** (**`6.85×`** vs W26 `48.01`) | **`7.18`** | `12,868` | `249999500000` |
| `list_build` | `8.15` | `5,317` | `18.77` | `18.59` | `12,868` | `100000` |

- **Full Regression Suite (after installing Wave 27 `flowc`):**
  - `env -i PATH=/usr/bin:/bin sh FLOW-CODE/scripts/verify.sh` → **`12/12` PASS** (Phase 1 `11/11`, Phase 2 `61/61`, Phase 3 `out=27`, `GC 400k` `rc=0 maxrss_kb=13644`, fixed-point byte-identical `1,215,938` B, W^X `8/8 OK`, SHA256SUMS `8/8 OK`).
  - `python3 FLOW-CODE/scripts/conformance.py` → **`FLOWCODE_CONFORMANCE=PASS`** (`73/73`, `GC_LARGE_256K=OK maxrss_kb=14324`, `SUPPORTED_158_CONFORMANCE=OK covered=158/158`, `FEATURE_MATRIX total=221 supported=158 partial=0 deferred=63`).
  - `python3 FLOW-CODE/scripts/fuzz_smoke.py` → **`FUZZ_SMOKE total=220 crashes=0 FUZZ_SMOKE=PASS`**.

### 2026-12-22 — Wave 26: Phase 7D.2 Dynamic Intrinsics, Phase 8 Step 8.5 Leaf Inlining & Step 8.7 Arena Allocator

- **Phase 7D.2 (`compiler_fc/flow_freestanding.flow`, `68,729` B, SHA-256 `51d1f0a5b62df95eab4979d09d420f537d08caae92c2c43072742afab7b55ddb`):**
  - Added 9 dynamic intrinsics: `cpu.lgdt_reg`, `cpu.lidt_reg`, `cpu.sgdt_reg`, `cpu.sidt_reg`, `cpu.invlpg_reg` (all 16 GPRs incl. `r12`/`rsp` SIB `0x24` and `r13`/`rbp` disp8 `0x00`), `cpu.rdmsr_reg`, `cpu.wrmsr_reg`, `cpu.iretq_frame`, and bounds/overflow-checked `ptr.add_checked`.
  - `examples/kernel/hw_intrinsics_test.flow`: ELF64 **`4,736` B**, flat **`640` B**, `0` syscalls, verified via `objdump -D`.
  - Live QEMU `7.2.22`: `kcap_test.flow` (`6,032` B) → `FloworkOS`, `IDT_OK`, `PMM_OK`, `PAGING_OK`, `SCHED_OK`, `KCAP_OK`, `KERNEL_L5_OK`; EDK2 OVMF `uefi_hello.flow` (`1,024` B) → `FloworkOS`.
- **Phase 8 Step 8.5 & Step 8.7 (`compiler_fc/main.flow`, `compiler_fc/native_x64.flow`):**
  - **Step 8.5 (small-function leaf inlining):** pre-scan marks pure int/bool leaf functions (`2 <= ops <= 16`, `lc <= 8`, `pc <= 6`, non-turbo/non-shield/non-ct, ops `{1, 2, 3, 8, 9}` ending in `16` with trailing `17` trimmed); caller reserves 8 scratch slots only when an inlineable call exists (zero bloat otherwise); lookahead peephole fuses `Const`/`LoadLocal` + `Add`/`Sub`/`Mul` and elides trailing `StoreLocal+LoadLocal`; preserves `jo rt_overflow`, `rt_div_zero`, and `i64::MIN / -1` traps (verified exit `1` on overflow).
  - **Step 8.7 (opt-in Arena / Region Allocator):** `mem.arena_new`, `mem.arena_alloc`, `mem.arena_used`, `mem.arena_reset`, `mem.arena_free` via `nasm 2.16.01`-verified conditional `rt_arena_blob` (`857` B, 64 slots, 8-byte alignment, lazy 4 KiB table, `0` raw syscall bytes, zero bloat when unused). Backed by `rt_quota_mmap` / `rt_munmap` (`FLOW_MAX_MEM_MB=1` quota test exited **`99`** with `runtime error: memory quota exceeded`).
  - `python3 FLOW-CODE/scripts/gen-flowc.py` → `1,890,690` B (`217` compiler functions).
  - 3-stage self-hosting fixed-point rebuild: `stage1 = 1,197,481 → 1,203,289`, `stage2 = stage3 = 1,202,371` B (`cmp` **byte-identical**, SHA-256 `8b1d16bd122d9a333ef0cee613f97437bbb8e581fff6fc6eb7978ae13a8588a6`); total `bin/` = **`1,587,887` B**.
  - `FLOW-CODE/examples/phase2/61-wave26-arena-inline.flow` (`9,103` B): `arena_new=true:1`, `alloc=16:40:16`, `reset=true:0:true`, `errs=true:true:true:true:true:true`, `sum=25150`, `pos=true:false`, `neg=-7`, `WAVE26_OK`.
  - Zero-bloat `hello`: Wave 25 `1,808` B vs Wave 26 **`1,808` B**.
- **Leaf-Call A/B Microbenchmark (`@mix` 2,000,000×, output `6000015000000`, 9 runs):**

| Build | Binary (B) | Median (ms) | Min (ms) | Speedup |
|---|---:|---:|---:|---|
| Wave 25 (non-inlined) | `2,504` | `22.48` | `21.46` | baseline |
| Wave 26 (inlined + peephole-fused) | `2,559` | **`16.09`** | **`15.30`** | **`-28.4%` (`1.40×`)** |

- **Benchmark Wave 26 (`sh FLOW-CODE/scripts/bench.sh`, exact outputs verified, zero-bloat byte parity):**

| Workload | Compile (ms) | Size (B) | Med (ms) | Mean (ms) | RSS (KiB) | Stdout |
|---|---:|---:|---:|---:|---:|---|
| `int_sum` | `6.92` | `4,501` | `20.35` | `20.40` | `11,640` | `12500002500000` |
| `mix_loop` | `7.60` | `4,612` | `26.71` | `26.70` | `11,640` | `-2960081089534895615` |
| `str_churn` | `12.28` | `4,778` | `87.90` | `89.73` | `13,172` | `item_199999` |
| `struct_scan` | `7.43` | `4,748` | `48.01` | `51.42` | `11,844` | `249999500000` |
| `list_build` | `9.69` | `5,317` | `19.84` | `19.11` | `11,640` | `100000` |

- **Full Regression Suite (after installing Wave 26 `flowc` & `flow_freestanding`):**
  - `env -i PATH=/usr/bin:/bin sh FLOW-CODE/scripts/verify.sh` → **`12/12` PASS** (Phase 1 `11/11`, Phase 2 `60/60`, Phase 3 `out=27`, `GC 400k` `rc=0 maxrss_kb=12860`, fixed-point byte-identical `1,202,371` B, W^X `8/8 OK`, SHA256SUMS `8/8 OK`).
  - `python3 FLOW-CODE/scripts/conformance.py` → **`FLOWCODE_CONFORMANCE=PASS`** (`72/72`, `GC_LARGE_256K=OK maxrss_kb=14060`, `SUPPORTED_158_CONFORMANCE=OK covered=158/158`, `FEATURE_MATRIX total=221 supported=158 partial=0 deferred=63`).
  - `python3 FLOW-CODE/scripts/fuzz_smoke.py` → **`FUZZ_SMOKE total=220 crashes=0 FUZZ_SMOKE=PASS`**.

### 2026-12-22 — Wave 24: `slint-viewer 1.19.1` Install & Phase 4.4 / Phase 5.8 Rendering Check

- **Environment (`doc/REQUIREMENT.md` updated):** installed `slint-viewer 1.19.1` (`$HOME/.local/slint/slint-viewer/`, wrapper `$HOME/.local/bin/slint-viewer`) with Debian bookworm runtime libraries (`libinput10 1.22.1-1+deb12u1`, `libevdev2 1.13.4+dfsg-1`, `libmtdev1 1.1.6-1`, `libwacom9 2.6.0-1`, `libgudev-1.0-0 237-2`) in `$HOME/.local/deps/usr/lib/x86_64-linux-gnu/`. `ldd` reports zero missing libraries; `slint-viewer --version` prints `slint-viewer 1.19.1`.
- **Schema Fix (`examples/phase4/task_counter/ui/app.slint`):** first `slint-viewer --check` caught missing `Button` import (`error: Unknown element 'Button'`). Added `import { Button } from "std-widgets.slint";`; re-check with `--edition 1.19 --check` exited `0` with zero diagnostics.
- **Phase 4.4 / 5.8 Pipeline Verification:**
  - `flow pkg pack` → `14,729` B (`7` files); `flow pkg verify` → `OK`; `flow pkg unpack` → `7` files.
  - `slint-viewer --edition 1.19 --check /tmp/p4_tc/unpacked/ui/app.slint` → `SLINT_CHECK=OK`.
  - `FLOWC_BIN="$(pwd)/FLOW-CODE/bin/flowc" node /tmp/p4_tc/unpacked/bridge.mjs` → `TASK_COUNTER_IPC_BRIDGE=OK exit=0 summary=total=2 done=1 remaining=1 runaway_exit=98 ui_ticks=11 max_hb_ms=6.3`.
  - `slint-viewer --edition 1.19 --load-data state.json --screenshot task_counter_ui.png --size 360x140` → `8,695` B `360x140` 8-bit RGBA PNG (`UNIQUE_BYTES=252`); visually confirmed rendered `total=2 done=1 remaining=1` text with `Add Task` and `Complete Task` Fluent buttons.
  - `bash FLOW-CODE/tools/flpk_crypto/build_and_test.sh` → `FLPK_CRYPTO_PQC=PASS` (`alg_id=1` `14,796` B, `alg_id=2` `18,105` B, `alg_id=3` `22,652` B, all verified and tamper-rejected).

### 2026-12-22 — Wave 23: Batch 3 Complete (`#139`, `#140`, `#141`, `#144` → `152/221 SUPPORTED`)

- **Compiler & Rebuild (`compiler_fc/native_x64.flow`):**
  - Conditional `rt_fs_handles_blob` (`2,568` B, zero `.rodata` relocations, dedicated `.bss` pointer slot `fh_tbl_bss_off = bss_memsz; bss_memsz += 8`, zero bloat when unused):
    - `#139`: `fs.open(path, mode) -> Result<int, IoError>` & `fs.close(h) -> Result<unit, IoError>`, max 64 handles (`1..64`), lazy 4 KiB handle table via `rt_quota_mmap`, auto-flush/close hooked into both `_start` exit and `sys.exit`.
    - `#140`: validated mode matrix `"r"`, `"w"`, `"a"`, `"rw"`, `"wx"` (`O_CREAT|O_EXCL`), `O_NOFOLLOW`, `rt_openat2_confined` (`RESOLVE_BENEATH` + `FLOW_CONFINE_ABS=1`), fixed Linux `openat2(2)` `mode=0` requirement when `O_CREAT` is absent.
    - `#141`: buffered 4 KiB `fs.read_chunk(h, max_bytes)`, `fs.read_line(h)` (CRLF/LF stripping, EOF `None`), `fs.write_chunk(h, data)` (dirty-bit `0x100`), `fs.flush_handle(h)`.
    - `#144`: `fs.path_of(s) -> Result<string, IoError>` (rejects empty/NUL, collapses duplicate `/`, strips trailing `/` keeping `/`) and inline `fs.path_is_abs(s) -> bool`.
  - `python3 FLOW-CODE/scripts/gen-flowc.py` → `1,763,256` B (`196` compiler functions).
  - 3-stage self-hosting fixed-point rebuild: `stage1 = stage2 = stage3 = 1,125,642` B, `cmp` **byte-identical** (SHA-256 `768aba5ba4fa15115b34b8ef5a368afc689567bfb49610be8161c22a133c3db0`); total `bin/` = **`1,505,256` B**.
- **Batch 3 Verification (`FLOW-CODE/examples/phase2/59-batch3-file-handles.flow`, `12,572` B native ELF64):**
  - Exact stdout: `144:p1=a/b/c,p2=/,p3=rel/dir/file.txt,abs1=true,abs2=false,bad=true`, `141l:nw1=17,nw2=6,l1=alpha,l2=beta,l3=gamma,l4=delta,eof=true`, `141c:n1=2048,n2=2952,n3=0`, `140:wxdup=true,inv=true,cls=true,wonr=true,ronw=true`, `139:done`.
  - Security & lifecycle probes: `../escape.txt` blocked (`RESOLVE_BENEATH`), `FLOW_CONFINE_ABS=1` blocks absolute paths, unclosed buffered writers auto-flushed cleanly on normal exit (`_start`) and `sys.exit 0`, `"rw"` mode write/close/read verified.
- **Benchmark Wave 23 (`sh FLOW-CODE/scripts/bench.sh`, exact outputs verified, zero bloat on non-B3 binaries):**

| Workload | Compile (ms) | Size (B) | Med (ms) | Mean (ms) | RSS (KiB) | Stdout |
|---|---:|---:|---:|---:|---:|---|
| `int_sum` | `5.62` | `4,501` | `15.66` | `15.71` | `15,228` | `12500002500000` |
| `mix_loop` | `6.02` | `4,612` | `24.23` | `24.45` | `15,228` | `-2960081089534895615` |
| `str_churn` | `6.48` | `4,778` | `72.89` | `71.01` | `15,228` | `item_199999` |
| `struct_scan` | `6.19` | `4,748` | `42.60` | `43.06` | `15,228` | `249999500000` |
| `list_build` | `6.99` | `5,317` | `15.65` | `15.97` | `15,228` | `100000` |

- **Full Regression Suite (after installing `FLOW-CODE/bin/flowc`):**
  - `env -i PATH=/usr/bin:/bin sh FLOW-CODE/scripts/verify.sh` → **`12/12` PASS** (Phase 1 `11/11`, Phase 2 `58/58`, Phase 3 `out=27`, `GC 400k` `rc=0 maxrss_kb=15176`, fixed-point byte-identical `1,125,642` B, W^X `8/8 OK`, SHA256SUMS `8/8 OK`).
  - `python3 FLOW-CODE/scripts/conformance.py` → **`FLOWCODE_CONFORMANCE=PASS`** (`70/70`, `GC_LARGE_256K=OK maxrss_kb=17268`, `WAVE22_BATCH1=OK ex58=OK neg=5/5`, `WAVE23_BATCH3=OK ex59=OK escape=OK confine_abs=OK auto_flush=OK`, `SUPPORTED_152_CONFORMANCE=OK covered=152/152`, `FEATURE_MATRIX total=221 supported=152 partial=0 deferred=69`).
  - `python3 FLOW-CODE/scripts/fuzz_smoke.py` → **`FUZZ_SMOKE total=220 crashes=0 FUZZ_SMOKE=PASS`**.

### 2026-12-22 — Wave 22: Batch 1 Complete (`0 PARTIAL`, `148/221 SUPPORTED`) & Phase 8.3/8.4 `r12` LoopCount Register Caching

- **Compiler & Rebuild (`compiler_fc/main.flow`, `compiler_fc/native_x64.flow`):**
  - **Batch B1 (`5/5 PARTIAL → SUPPORTED`, zero new bytecode opcodes):**
    - `#011`: `loop ... -> res`, `<col> -> loop item -> res`, and `stop <expr>` (`Option.Some(<expr>)` on `stop`, `Option.None` on normal exit), plus missing zero-operand bytecode serializer cases for opcodes `27..30` (`WrapSome`, `WrapOk`, `WrapErr`, `MakeNone`).
    - `#033`: `${ident:spec}` (`:x`, `:X`, `:b`, `:o`, `:d`, `:0W`, `:W`, `:<W>`, `:0Wx/X/b/o`) and `${obj.field}` field access in format templates via `rt_fmt_int_spec` (ID `134`, `375 B`) and `rt_fmt_str_pad` (ID `135`, `157 B`).
    - `#151`: `mem.default_int/float/bool/string/list/option`.
    - `#155`: `<var> -> mem.take -> old` and `mem.take <var> -> old` (compile-time mutability check, reset to type default).
    - `#177`: bounded `sys.run` (`10,000 ms`) and `sys.run_timeout(argv, timeout_ms)` (`1..600000 ms`) using `rt_mono_ms` (ID `137`, `56 B`), `poll(rem_ms)`, `kill(pid, 9)`, `wait4` reap, and `rt_err_proc_timeout` (ID `136`, `RangeError { message: process timed out }`).
  - **Phase 8.3/8.4 (`r12` LoopCount register caching):** `lc_r12_init`/`lc_r12_next` pre-scan tracks `lr_depth` across both `LoopCount` (`18/19`) and `LoopEach` (`20/21`), rejects `16/17/22/24` and cross-boundary jumps, saves/restores `r12` at `[rbp + lc_base_disp]`, and emits `dec r12; jg start_ip` for clean top-level non-nested `LoopCount` pairs. *(Remaining Phase 8 residuals—full SSA IR/LICM, general linear-scan regalloc, inlining, escape analysis/SoA, arena allocator, and SIMD—stay open in [ROADMAP.md](./ROADMAP.md).)*
  - `python3 FLOW-CODE/scripts/gen-flowc.py` → `1,739,037` B (`196` compiler functions).
  - 3-stage self-hosting fixed-point rebuild: `stage1 = stage2 = stage3 = 1,089,346` B, `cmp` **byte-identical** (SHA-256 `7cb262a4833b9b459459ecf13b606871af0a9df6d70197ea72c229aae65708e1`).
- **Batch 1 Verification (`FLOW-CODE/examples/phase2/58-batch1-complete.flow`, `16,646` B native ELF64):**
  - Exact stdout verified across `#011`, `#033`, `#151`, `#155`, and `#177`; two sequential `150 ms` `sys.run_timeout ["/bin/sleep", "2"] 150` calls finished in `elapsed_ms=304`.
  - Negative tests (`5/5` verified): `bad_fmt_spec` (`invalid format specifier z`), `fmt_str_hex` (`numeric format specifier on string var s`), `take_immut` (`mem.take requires a mutable binding: x`), `stop_val_no_res` (`'stop <value>' requires a loop result binding '-> name'`), and runtime `timeout_zero` (`result.is_err == true`).
  - `examples/phase2/56-fmt-escape-braced.flow`: unchanged & passing.
- **Benchmark Pre-W22 vs Wave 22 (`sh FLOW-CODE/scripts/bench.sh`, exact outputs verified):**

| Workload | Pre-W22 (B) | W22 (B) | Pre-W22 Med (ms) | W22 Med (ms) | W22 Mean (ms) | W22 Compile (ms) | W22 RSS (KiB) |
|---|---:|---:|---:|---:|---:|---:|---:|
| `int_sum` | `4,547` | `4,496` (`-51`) | `30.23` | `17.98` | `18.78` | `5.85` | `15,612` |
| `mix_loop` | `4,658` | `4,607` (`-51`) | `25.68` | `26.24` | `27.52` | `11.43` | `15,612` |
| `str_churn` | `4,824` | `4,773` (`-51`) | `75.37` | `76.70` | `76.68` | `7.03` | `15,612` |
| `struct_scan` | `4,794` | `4,743` (`-51`) | `45.13` | `52.46` | `50.08` | `6.25` | `15,612` |
| `list_build` | `5,363` | `5,312` (`-51`) | `16.86` | `16.82` | `19.36` | `12.17` | `15,612` |

- **Full Regression Suite (after installing `FLOW-CODE/bin/flowc`, total `bin/` `1,468,960` B):**
  - `env -i PATH=/usr/bin:/bin sh FLOW-CODE/scripts/verify.sh` → **`12/12` PASS** (Phase 1 `11/11`, Phase 2 `57/57`, Phase 3 `out=27`, `GC 400k` `rc=0 maxrss_kb=14704`, fixed-point byte-identical `1,089,346` B, W^X `8/8 OK`, SHA256SUMS `8/8 OK`).
  - `python3 FLOW-CODE/scripts/conformance.py` → **`FLOWCODE_CONFORMANCE=PASS`** (`69/69`, `GC_LARGE_256K=OK maxrss_kb=15944`, `SUPPORTED_148_CONFORMANCE=OK covered=148/148`, `FEATURE_MATRIX total=221 supported=148 partial=0 deferred=73`).
  - `python3 FLOW-CODE/scripts/fuzz_smoke.py` → **`FUZZ_SMOKE total=220 crashes=0 FUZZ_SMOKE=PASS`**.

### 2026-12-21 — Wave 16: Phase 10.4 Intra-Function Basic-Block Reordering (Phase 10 Complete)

- **Compiler & Rebuild (`compiler_fc/native_x64.flow`):**
  - **Phase 10 Step 10.4 (complete — closes Phase 10):** added `@nb_find_delta`, `@nb_shift_fix_list`, and `@nb_shift_patches_list` plus unflattened native intra-function basic-block reordering under `shield_mode == 1` (`nb_cnt >= 3`). Entry block `0` stays anchored at index `0` (preserving `fn_offsets[fi]` and offline `symmap` accuracy); non-terminated blocks receive explicit 5-byte `jmp rel32` fallthrough trampolines; blocks `1..nb_cnt-1` are permuted via `SplitMix64` linear-probe shuffling; `ip_offsets`, `jmp_fix_pos`, all 10 external/pool/call/fuel fixup lists, and intra-instruction `patches` entries are relocated cleanly before jump patching.
  - `python3 FLOW-CODE/scripts/gen-flowc.py` → `1,595,463` B (`195` compiler functions); `flowc check` → `ok (2329866 bytes bytecode)`.
  - 3-stage self-hosting fixed-point rebuild: stage 1 (`1,039,514` B, `build1=43.85 s`) → stage 2 (`1,039,514` B, `build2=41.76 s`) → stage 3 (`1,039,514` B, `build3=40.93 s`), `cmp` **byte-identical** (SHA-256 `dca9fd43ef1caa362ec85cd1cf2bada371fc67fa04c1af4c7e3e27abe15307f3`).
- **Wave 16 Acceptance Suite (`WAVE16_ACCEPTANCE=ALL_PASS`):**
  - `REPRO=78d1f7ed568c UNIQUE_SEEDS=10/10 EQUIV=OK` (exact stdout `1175 / 595 / 378 / 20` matching `plain` and `--release`).
  - `SYMBOLICATE_OK= 0x00000000004001ee -> classify+0x0000000000000000`.
  - Direct physical block-order proof inside `@classify` (`sz=594` B, `7` `ret` epilogues): **5/5 distinct seeds produced 5 distinct block layouts** (`diffs` `(8,50,110,110,111,8)`, `(50,110,8,50,51,68)`, `(110,50,87,8,111,8)`, `(8,110,110,87,111,8)`, `(8,50,51,110,50,8)`).
  - Full shield sweep across **all 67 existing examples** (`phase1`, `phase2`, `phase3`): `SHIELD_SWEEP tested=67 skipped_neg=0 failed=0 SHIELD_SWEEP_ALL_EXAMPLES=PASS`.
  - `TAMPER=97 FUEL=98 ZERO_LEAK=OK WX=OK EXAMPLES=OK` (zero plaintext secret / user symbol leaks, W^X static clean).
- **Benchmark Wave 15 vs Wave 16 (`sh FLOW-CODE/scripts/bench.sh`, exact outputs identical):**

| Workload | W15 (B) | W16 (B) | W15 Med (ms) | W16 Med (ms) | W16 Mean (ms) | W16 Compile (ms) | W16 RSS (KiB) |
|---|---:|---:|---:|---:|---:|---:|---:|
| `int_sum` | `4,349` | `4,349` | `19.39` | `20.18` | `20.19` | `7.61` | `12,764` |
| `mix_loop` | `4,453` | `4,453` | `22.64` | `22.04` | `22.34` | `9.54` | `12,764` |
| `str_churn` | `4,619` | `4,619` | `102.67` | `98.29` | `99.09` | `8.77` | `13,344` |
| `struct_scan` | `4,589` | `4,589` | `60.61` | `56.77` | `56.87` | `8.63` | `12,764` |
| `list_build` | `5,158` | `5,158` | `25.47` | `24.23` | `24.55` | `10.03` | `12,764` |

- **Full Regression Suite (after installing `FLOW-CODE/bin/flowc`, total `bin/` `1,431,078` B):**
  - `env -i PATH=/usr/bin:/bin sh FLOW-CODE/scripts/verify.sh` → **`12/12` PASS** (`GC 400k`: `maxrss_kb=13928`, fixed-point byte-identical `1,039,514` B).
  - `python3 FLOW-CODE/scripts/conformance.py` → **`FLOWCODE_CONFORMANCE=PASS`** (`68/68`, `GC_LARGE_256K=OK maxrss_kb=14564`, `ANTI_FREEZE_BUDGET=OK`, `WAVE10_HARDENING=OK`, `SUPPORTED_143_CONFORMANCE=OK covered=143/143`, `FEATURE_MATRIX total=221 supported=143 partial=5 deferred=73`).
  - `python3 FLOW-CODE/scripts/fuzz_smoke.py` → **`FUZZ_SMOKE total=220 counts={'parser': 60, 'flowc_bin': 60, 'flpk_bin': 60, 'freestanding': 40} crashes=0 FUZZ_SMOKE=PASS`**.
  - `node FLOW-CODE/examples/phase4/task_counter/bridge.mjs` → **`TASK_COUNTER_IPC_BRIDGE=OK exit=0 summary=total=2 done=1 remaining=1 runaway_exit=98 ui_ticks=11 max_hb_ms=6.3`** (`task_counter_worker` `10,924` B).

### 2026-12-21 — Wave 15: Phase 10.4 Scratch-Register Tie-Breaks / Load-Order Polymorphism & Phase 8.3 Safe DCE / Intra-Block Constant Propagation

- **Compiler & Rebuild (`compiler_fc/native_x64.flow`):**
  - **Phase 10 Step 10.4 (upgrade):** `km_sr = km_val & 3` selects scratch register among `rcx` (`48 31 c8`), `r10` (`4c 31 d0`), `r11` (`4c 31 d8`), and `rdx` (`48 31 d0`), and `km_ord = (km_val >> 2) & 1` alternates load order during `ConstInt` XOR masking under `shield_mode == 1`.
  - **Phase 8 Step 8.3 (upgrade, unshielded builds):** `ph_prev_term` skips dead trailing `ReturnUnit (17)` / `Jump (11)` after unconditional `11` (when `oa != ip + 1`), `16`, and `17`; fallthrough `Jump(ip+1)` emits `0` bytes; `ph_c_known`/`ph_c_val` propagates integer constants into plain `LoadLocal` (`push imm8/imm32`), invalidated at jump targets, branches, and loops while updated across `4-op`, `ConstInt+StoreLocal`, `LoadLocal+StoreLocal`, `StoreLocal+LoadLocal`, and `ok == 3/38`.
  - `python3 FLOW-CODE/scripts/gen-flowc.py` → `1,579,675` B (`192` compiler functions); `flowc check` → `ok (2309235 bytes bytecode)`.
  - 3-stage self-hosting fixed-point rebuild: stage 1 (`1,030,906` B, `build1=42.05 s`) → stage 2 (`1,029,339` B, `build2=43.39 s`) → stage 3 (`1,029,339` B, `build3=42.25 s`), `cmp` **byte-identical** (SHA-256 `405dbd2a4ada092b0d5b38e00d45bee110ec7375cbff9d5ca62b7b5fb84e4fe4`).
- **Wave 15 Acceptance Suite (`WAVE15_ACCEPTANCE=ALL_PASS`):**
  - `SCRATCH_TIEBREAK_REGS={'rcx': True, 'r10': True, 'r11': True, 'rdx': True}` (`objdump`-verified).
  - `POLY15_REPRO=f2cad0c01584 POLY=18221dd4d0a9 TAMPER=97 ZERO_LEAK=OK` (W^X clean, magic constant `777777777777777` absent).
  - `CPROP_DCE_INVAL=OK (10/10 exact, matches --shield)` (copy-then-mutate, loop invalidation, branch invalidation, dead trailing return / `early_ret`).
- **Benchmark Wave 14 vs Wave 15 (`sh FLOW-CODE/scripts/bench.sh`, exact outputs identical):**

| Workload | W14 (B) | W15 (B) | W14 Med (ms) | W15 Med (ms) | W15 Mean (ms) | W15 Compile (ms) | W15 RSS (KiB) |
|---|---:|---:|---:|---:|---:|---:|---:|
| `int_sum` | `4,349` | `4,349` | `19.07` | `19.39` | `19.56` | `8.49` | `11,684` |
| `mix_loop` | `4,453` | `4,453` | `21.35` | `22.64` | `22.79` | `9.60` | `11,684` |
| `str_churn` | `4,619` | `4,619` | `97.38` | `102.67` | `105.88` | `10.85` | `13,508` |
| `struct_scan` | `4,589` | `4,589` | `55.78` | `60.61` | `59.69` | `9.96` | `12,212` |
| `list_build` | `5,158` | `5,158` | `23.11` | `25.47` | `26.45` | `10.69` | `11,684` |

- **Full Regression Suite (after installing `FLOW-CODE/bin/flowc`, total `bin/` `1,420,903` B):**
  - `env -i PATH=/usr/bin:/bin sh FLOW-CODE/scripts/verify.sh` → **`12/12` PASS** (`GC 400k`: `maxrss_kb=14228`, fixed-point byte-identical `1,029,339` B).
  - `python3 FLOW-CODE/scripts/conformance.py` → **`FLOWCODE_CONFORMANCE=PASS`** (`68/68`, `GC_LARGE_256K=OK maxrss_kb=13880`, `ANTI_FREEZE_BUDGET=OK`, `WAVE10_HARDENING=OK`, `SUPPORTED_143_CONFORMANCE=OK covered=143/143`, `FEATURE_MATRIX total=221 supported=143 partial=5 deferred=73`).
  - `python3 FLOW-CODE/scripts/fuzz_smoke.py` → **`FUZZ_SMOKE total=220 counts={'parser': 60, 'flowc_bin': 60, 'flpk_bin': 60, 'freestanding': 40} crashes=0 FUZZ_SMOKE=PASS`**.
  - `node FLOW-CODE/examples/phase4/task_counter/bridge.mjs` → **`TASK_COUNTER_IPC_BRIDGE=OK exit=0 summary=total=2 done=1 remaining=1 runaway_exit=98 ui_ticks=12 max_hb_ms=6.2`** (`task_counter_worker` `10,924` B).

### 2026-12-21 — Wave 14: Phase 10.5 Seed-Derived Opaque Predicates & Phase 8.3 Constant Folding / Compact `push`

- **Compiler & Rebuild (`compiler_fc/native_x64.flow`):**
  - **Phase 10 Step 10.5 (complete):** prepended a 66-byte seed-derived zero-overflow opaque predicate over the live `state_slot` (`((s % m) * ((s % m) ± 1)) % 2 == 0 / != 0`, `m ∈ {3,5,7,9,11,13,15,17}`, polarity & sign chosen per block via `SplitMix64`) to every flattened `@shield` micro-VM basic block, branching on the mathematically unreachable edge to a single unused opcode byte `ve_trap` (`255 → sys_exit_group(97)`) at `vm_trap_off = vm_disp_off + vb_cnt * 20 + 1`.
  - **Phase 8 Step 8.3 (expanded, unshielded builds):** added jump-target-guarded `3-op` constant folding (`ConstInt + ConstInt + Add/Sub` on `i32` bounds, `Mul` on `±1073741823`, full `i64` comparisons `Eq..Ge`), `2-op` `ConstInt + Neg` folding (excl. `i64_min`), `LoadLocal(x); StoreLocal(x)` self-assignment elimination (0 B), `StoreLocal(x); LoadLocal(x)` fusion (`mov rax, [rsp]; mov [rbp+disp], rax`, 11 B vs 21 B), and compact `push imm8`/`imm32` (`6a`/`68`) for unshielded `ConstInt`.
  - `python3 FLOW-CODE/scripts/gen-flowc.py` → `1,570,928` B (`192` compiler functions).
  - Self-hosting fixed-point rebuild: stage 1 (`1,274,027` B, `build1=46.96 s`) → stage 2 (`1,027,677` B, **`-246,350` B / `-19.3%`**, `build2=39.78 s`) → stage 3 (`1,027,677` B, `build3=44.07 s`), `cmp` **byte-identical** (SHA-256 `d4bc861fdd0fd98fee2dd56314d9ceafa476051f7de9a494c963e497995467b9`).
- **Wave 14 Acceptance Suite (ALL PASS):**
  - Opaque-predicate equivalence across `plain`, Wave 13 flattened VM, and **10 distinct seeds** (`10/10` unique SHA-256 hashes, exact stdout `1,282,330`); repro fixed seed byte-identical (`b9504c19197e`).
  - Size confirming opaque predicate + trap emission: `plain=3,455 B`, `w13_flat=6,830 B`, `w14_opq=8,285 B` (**`+1,455 B`** vs Wave 13 flattened VM).
  - Tamper flip (`data[-10]`): exit **`97`** zero stderr; `FLOW_MAX_STEPS=5000`: exit **`98`**; `@turbo` + `@shield`: exit **`0`**; W^X clean.
  - Constant folding / self-assign / `StoreLocal+LoadLocal` / enum / `push imm8/imm32`: **`23/23`** exact values matching `--shield`, plus `3/3` overflow traps preserved (`9223372036854775807+1`, `3037000500*3037000500`, `0-i64_min` all exit `1` with `runtime error: integer overflow`).
- **Benchmark Wave 13 vs Wave 14 (`sh FLOW-CODE/scripts/bench.sh`, outputs identical):**

| Workload | W13 (B) | W14 (B) | Size Δ | W13 Med (ms) | W14 Med (ms) | Med Δ vs W13 | Med Δ vs Pre-W13 | W14 Compile (ms) | W14 RSS (KiB) |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `int_sum` | `4,355` | `4,349` | `-6` | `22.38` | **`19.07`** | `-14.8%` | **`-50.2%` (`2.01×`)** | `7.73` | `12,664` |
| `mix_loop` | `4,464` | `4,453` | `-11` | `30.21` | **`21.35`** | `-29.3%` | **`-27.1%`** | `8.70` | `12,664` |
| `str_churn` | `4,628` | `4,619` | `-9` | `104.63` | **`97.38`** | `-6.9%` | **`-12.9%`** | `8.72` | `13,280` |
| `struct_scan` | `4,600` | `4,589` | `-11` | `58.87` | **`55.78`** | `-5.2%` | **`-6.8%`** | `8.52` | `12,664` |
| `list_build` | `5,164` | `5,158` | `-6` | `24.67` | **`23.11`** | `-6.3%` | `-0.6%` | `9.81` | `12,664` |

- **Full Regression Suite (after installing `FLOW-CODE/bin/flowc`, total `bin/` `1,419,241` B):**
  - `env -i PATH=/usr/bin:/bin sh FLOW-CODE/scripts/verify.sh` → **`12/12` PASS** (`GC 400k`: `maxrss_kb=13484`, fixed-point byte-identical `1,027,677` B).
  - `python3 FLOW-CODE/scripts/conformance.py` → **`FLOWCODE_CONFORMANCE=PASS`** (`68/68`, `GC_LARGE_256K=OK maxrss_kb=12860`, `ANTI_FREEZE_BUDGET=OK`, `WAVE10_HARDENING=OK`, `143/143` Supported).
  - `python3 FLOW-CODE/scripts/fuzz_smoke.py` → **`FUZZ_SMOKE total=220 crashes=0 FUZZ_SMOKE=PASS`**.
  - `node FLOW-CODE/examples/phase4/task_counter/bridge.mjs` → **`TASK_COUNTER_IPC_BRIDGE=OK exit=0 summary=total=2 done=1 remaining=1 runaway_exit=98 ui_ticks=12 max_hb_ms=5.5`** (`task_counter_worker` `10,945` B).

### 2026-12-21 — Wave 13: Phase 10.5 State-Machine CFG Flattening & Phase 8.3 Safe Peephole Optimizer

- **Compiler & Rebuild (`compiler_fc/native_x64.flow`):**
  - **Phase 10 Step 10.5 (CFG flattening):** inside pure-compute `@shield` micro-VM functions with `>= 2` basic blocks and `lc <= 63`, emits basic blocks in per-seed shuffled order (`vb_order`), assigns unique per-seed 64-bit state tokens (`SplitMix64`), rewrites block terminators to transition via `state_slot` to a single linear-probe dispatcher table (`20 B/block + VM_RET_UNIT` fallback). Single-block functions continue using the unflattened ARX micro-VM path. *(Seed-derived opaque predicates were not added.)*
  - **Phase 8 Step 8.3 (safe pre-emission peephole, unshielded builds):** jump-target-guarded `4-op` (`LoadLocal + ConstInt/LoadLocal + Add/Sub/Mul + StoreLocal`) and `2-op` (`ConstInt + StoreLocal`, `LoadLocal + StoreLocal`, algebraic identities `x+0`/`x-0`/`x*1`, `*2` → `add rax, rax; jo rt_overflow`, `imm8`/`imm32` `add`/`sub`, mem-ALU `add`/`sub`/`imul [rbp+disp]`) preserving all signed overflow traps (`jo rt_overflow`).
  - `python3 FLOW-CODE/scripts/gen-flowc.py` → `1,545,938` B (`192` compiler functions).
  - Self-hosting fixed-point rebuild: unoptimized stage 1 (`1,288,979` B) → self-optimized stage 2 (`1,265,938` B, **`-23,041` B**) → stage 3 (`1,265,938` B, `build3=44.08 s`), `cmp` **byte-identical** (SHA-256 `d07fd100c96b3da0530bad4259bc32e3f30058850aa18329a8b4d7c209027b7d`).
- **Wave 13 Acceptance Suite (ALL PASS):**
  - CFG flattening equivalence (`plain == w12_vm == w13_flat_a1 == w13_flat_a2 == w13_flat_b`): `1,45,45,-401,330` (incl. `loop n`, `stop`, `loop cond`, `and`/`or`, negative div/rem, single-block fallback).
  - Nested `loop` + `stop` + `next` inside `@shield` CFG flattening: exact match (`282`).
  - Reproducibility & polymorphism: fixed seed byte-identical (`4414a9fdf722`), distinct seed diverges (`ea55477876b6`).
  - Size delta confirming dispatcher emission: `plain=3,881 B`, `w12_vm=6,225 B`, `w13_flat_vm=7,203 B` (**`+978 B`** vs non-flattened Wave 12 VM).
  - Tamper flip (`data[-10]`): exit **`97`**, zero stderr; `FLOW_MAX_STEPS=5000`: exit **`98`**; `@turbo` + `@shield`: exit **`0`** (`50000`); `div 0` inside `@shield`: exit `1`; W^X clean (no `RWE`).
  - Peephole correctness: `18/18` exact values matching `--shield`, plus `12/12` signed `imm8`/`imm32` boundary values (`-128`, `127`, `-129`, `128`, `-2147483648`, `2147483647`).
  - Overflow safety: `6/6` traps preserved (`i64_max+1`, `i64_max*2`, `i64_min-1`, `i64_min+(-1)`, `i64_max+b`, `i64_max*b` all exit `1` with `runtime error: integer overflow`).
- **Benchmark Pre-Wave-13 vs Post-Wave-13 (`sh FLOW-CODE/scripts/bench.sh`, outputs identical):**

| Workload | Pre-W13 (B) | W13 (B) | Size Δ | Pre-W13 Med (ms) | W13 Med (ms) | Med Δ | W13 Mean (ms) | W13 RSS (KiB) |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `int_sum` | `4,395` | `4,355` | `-40` | `38.32` | **`22.38`** | **`-41.6%` (`1.71×`)** | `22.23` | `11,740` |
| `mix_loop` | `4,495` | `4,464` | `-31` | `29.29` | `30.21` | `+3.1%` | `30.99` | `11,740` |
| `str_churn` | `4,653` | `4,628` | `-25` | `111.75` | `104.63` | `-6.4%` | `103.73` | `13,824` |
| `struct_scan` | `4,649` | `4,600` | `-49` | `59.84` | `58.87` | `-1.6%` | `59.62` | `12,140` |
| `list_build` | `5,187` | `5,164` | `-23` | `23.25` | `24.67` | `+6.1%` | `24.72` | `11,740` |

- **Full Regression Suite (after installing `FLOW-CODE/bin/flowc`, total `bin/` `1,657,502` B):**
  - `env -i PATH=/usr/bin:/bin sh FLOW-CODE/scripts/verify.sh` → **`12/12` PASS** (`GC 400k`: `maxrss_kb=12292`, fixed-point byte-identical `1,265,938` B).
  - `python3 FLOW-CODE/scripts/conformance.py` → **`FLOWCODE_CONFORMANCE=PASS`** (`68/68`, `GC_LARGE_256K=OK maxrss_kb=13708`, `ANTI_FREEZE_BUDGET=OK`, `WAVE10_HARDENING=OK`, `143/143` Supported).
  - `python3 FLOW-CODE/scripts/fuzz_smoke.py` → **`FUZZ_SMOKE total=220 crashes=0 FUZZ_SMOKE=PASS`**.
  - `node FLOW-CODE/examples/phase4/task_counter/bridge.mjs` → **`TASK_COUNTER_IPC_BRIDGE=OK exit=0 summary=total=2 done=1 remaining=1 runaway_exit=98 ui_ticks=12 max_hb_ms=6.7`**.

### 2026-12-21 — Wave 12: Phase 10 Step 10.5 Selective `@shield` Micro-VM

- **Compiler & Rebuild:** `compiler_fc/main.flow` (`@shield` standalone attribute + backward-compatible `"__flow_shield__"` local-name metadata) + `compiler_fc/native_x64.flow` (`@emit_rt_shield_vm` `1,623` B, 29 logical opcodes `0..28` mapped per seed into `0..255` via `SplitMix64`, per-function 4-round ARX bytecode encryption, selective pure-compute eligibility check with native fallback for I/O/strings/structs/calls, batched Phase 9 fuel decrement with `@turbo` bypass, zero-bloat conditional emission).
  - `python3 FLOW-CODE/scripts/gen-flowc.py` → `1,488,750` B (`192` compiler functions).
  - Double fixed-point rebuild: `build1=38.83 s`, `build2=33.19 s`, `cmp` **byte-identical** (`1,262,542` B, SHA-256 `ae0f86d420df139e7ba8e10f0a23ddef2e7d62f42c010a1509037c8f3d7f0af7`).
- **Dedicated `@shield` Micro-VM Acceptance Suite:**
  - Selective emission: `_rt_shield_vm` signature present in `@shield` builds (`b_a1`, `b_fuel`) and **absent** in non-`@shield` builds (`b_plain`, `b_no_vm`).
  - Equivalence across `plain`, `--release`, `shield_no_vm`, `seed A1`, `seed A2`, and `seed B` (incl. `loop n`, `loop n` + `stop`, `loop cond`, `if/else`, signed `+ - * / %`, unary `-`, comparisons, `and`/`or`, negative div/rem, and native fallback `@fallback_io`).
  - Reproducibility & polymorphism: fixed seed byte-identical (`077dd6f13185`), distinct seeds diverge (`69f2d1a17554`).
  - Phase 9 fuel & `@turbo` inside micro-VM: `FLOW_MAX_STEPS=5000` exited **`98`** (`cpu fuel budget exceeded`); `@turbo` + `@shield` completed cleanly (`50000`, exit `0`).
  - Error & tamper handling: `div 0` inside micro-VM exited `1`; 1-byte flip inside encrypted VM bytecode at end of `LOAD R E` exited **`97`** with zero stderr; W^X static check passed (0 `RWE`, no dynamic section); 0 plaintext secret string / user symbol leaks; `flow_debug symbolicate` resolved `0x00000000004001ee -> early_stop+0x0000000000000000`.
  - **Size & cold-start/compute median (`5` runs):** `plain=5,836 B (0.89 ms)`, `--release=5,836 B (0.87 ms)`, `--shield` (no VM)=`7,360 B (0.92 ms)`, `--shield` (with micro-VM)=`8,357 B (1.36 ms)`, net VM delta **`+997 B`**.
- **Full Regression Suite (after installing `FLOW-CODE/bin/flowc`, total `bin/` `1,654,106` B):**
  - `env -i PATH=/usr/bin:/bin sh FLOW-CODE/scripts/verify.sh` → **`12/12` PASS** (`GC 400k`: `maxrss_kb=13752`, fixed-point byte-identical `1,262,542` B).
  - `python3 FLOW-CODE/scripts/conformance.py` → **`FLOWCODE_CONFORMANCE=PASS`** (`68/68`, `GC_LARGE_256K=OK maxrss_kb=14172`, `ANTI_FREEZE_BUDGET=OK`, `WAVE10_HARDENING=OK`, `143/143` Supported).
  - `python3 FLOW-CODE/scripts/fuzz_smoke.py` → **`FUZZ_SMOKE total=220 crashes=0 FUZZ_SMOKE=PASS`**.
  - `node FLOW-CODE/examples/phase4/task_counter/bridge.mjs` → **`TASK_COUNTER_IPC_BRIDGE=OK exit=0 summary=total=2 done=1 remaining=1 runaway_exit=98 ui_ticks=12 max_hb_ms=6.8`**.

### 2026-12-21 — Post-Cleanup 8-Binary Standalone Toolchain Verification

- **Toolchain (`bin/`, total `1,560,686` B):** `flow`, `flowc`, `flow_fmt`, `flow_test`, `flow_debug`, `flow_lsp`, `flow_pkg`, `flow_freestanding` (checksums in [RELEASE_MANIFEST.md](./RELEASE_MANIFEST.md)).
- **Command:** `sh FLOW-CODE/scripts/verify.sh`
  - **Result:** **`12/12` PASS**
  - `[1/12]` `SHA256SUMS`: `8/8 OK`
  - `[2/12]` Static W^X ELF64 headers (no `RWE`, no dynamic section): `8/8 OK`
  - `[3/12]` Fixed-point `flowc` self-rebuild: byte-identical (`1,084,772` B)
  - `[4/12]` Unified `flow` CLI subcommands: `OK`
  - `[5/12]` Phase 1 compile+run sweep: `11/11 OK`
  - `[6/12]` Phase 2 compile+run sweep (incl. `50-module-import-alias`): `49/49 OK`
  - `[7/12]` Phase 3 enum/match (`01-enum-match.flow`): `OK` (`out=27`)
  - `[8/12]` Conservative Mark-Sweep GC (`400k` small churn): `rc=0`, `maxrss_kb=12692`
  - `[9/12]` `flow fmt --check` (`11/11`) + `flow test --json`: `OK`
  - `[10/12]` `flow debug` VM parity + `flow lsp` JSON-RPC stdio: `OK`
  - `[11/12]` `flow freestanding` Multiboot2 ELF64 (`4,541` B, `0` syscall bytes, rejects `use fs`): `OK`
  - `[12/12]` `flow pkg` `FLPK` v1 deterministic pack/inspect/verify/unpack + tamper rejection: `OK`
- **Command:** `python3 FLOW-CODE/scripts/conformance.py`
  - **Result:** **`FLOWCODE_CONFORMANCE=PASS`**
  - `EXAMPLES_TOTAL=61 RC_STDOUT_OK=61 MSG_EXACT=61 RAW_EXACT=57`
  - `DEBUG_VM_PARITY=OK lines=15 extra_suites=6 interactive_bt_locals=OK`
  - `LSP_STDIO=OK BOOT_KERNEL_BYTES=4541 IO_PROBE_ELF_BYTES=4497 IO_PROBE_FLAT_BYTES=401`
  - `FLOW_PKG_FLPK_V1=OK bytes=2715`
  - `GC_LARGE_256K=OK maxrss_kb=12304`
  - `SUPPORTED_138_CONFORMANCE=OK covered=138/138`
  - `FEATURE_MATRIX total=221 supported=138 partial=5 deferred=78`

### 2026-12-21 — Data-Processing Research: Monolithic vs Parallel (4 Workers)

- **Environment:** `Linux 4.19.0-gvisor x86_64`, `4` vCPU (`1` thread/core), median of `3` runs, outputs verified identical (`match=1` / `True`) before timing.
- **S1–S5 micro-benchmarks (`gcc -O2 -pthread`):**

| Scenario | Monolithic | Parallel (4 workers) | Speedup | Winner |
|---|---:|---:|---:|---|
| S1 — Tiny CPU (`1,000` light iterations) | `0.0021 ms` | `0.5749 ms` | `0.00×` (~274× slower) | Monolithic |
| S2 — Heavy CPU independent (`4M × 10` hashes) | `89.03 ms` | `36.01 ms` | `2.47×` | Parallel |
| S3 — Memory streaming (`40M` uint32 / ~160 MB) | `10.57 ms` | `8.89 ms` | `1.19×` | Near tie (RAM-bound) |
| S4 — Shared mutex contention (`1M` locked updates) | `0.93 ms` | `22.88 ms` | `0.04×` (~24.6× slower) | Monolithic |
| S5 — Simulated I/O wait (`8 × 40 ms` latency) | `323.52 ms` | `81.22 ms` | `3.98×` | Parallel |

- **S6 native FlowCode binary (`./bin/flowc --native`, `32,588` B static W^X ELF64, `4 × 2M`-step mixing loops, output `2517996858117556887`, `match=True`):**
  - `FC_4X_SEQ_MONO`: `311.56 ms`
  - `FC_4X_PAR_WORKERS` (4 independent FlowCode processes, zero shared locks): `89.57 ms` (**`3.48×` faster**)

### 2026-12-21 — Data-Layout Research: Contiguous Array vs Pointer/List & SoA vs AoS

- **Environment:** `Linux 4.19.0-gvisor x86_64`, `gcc -O2`, `N = 2,000,000` elements, `REPS = 5` passes, median of `3` runs, identical sums verified (`match=1`, `STRUCT_MATCH=1`).

| Layout | Memory Footprint | Median Time | Relative Cost |
|---|---:|---:|---:|
| Contiguous packed array (`u64[]`) | `15 MB` | `6.82 ms` | `1.00×` (baseline) |
| Sequential linked list (`{u64, *next}`) | `30 MB` | `13.96 ms` | `2.05×` slower |
| Shuffled pointer-chasing list (fragmented heap) | `30 MB` | `1,528.11 ms` | `223.98×` slower |
| SoA hot-field scan (`score[]`) | `15 MB` | `3.69 ms` | `1.00×` (baseline) |
| AoS hot-field scan (`64 B` struct array) | `122 MB` | `23.93 ms` | `6.49×` slower |

### 2026-12-21 — Roadmap Batch: `#178` (`sys.exit`), `#179` (`sys.monotonic_ms`), Phase 6.1, Phase 8.1

- **Toolchain (`bin/`, total `1,563,047` B):**
  - `flowc` rebuilt via double fixed-point self-hosting (`cmp` byte-identical): `1,087,211` B, SHA-256 `aa1190e5e85d4e3a8ba526646b03fe67d72242a7d1f52e35fed832f937b4b48e`.
  - `flow` rebuilt with `bin/flowc` to propagate exact child exit codes via `sys.exit`: `39,781` B, SHA-256 `f99951fa8bf03bc406ffa094be74742b89dafd234b15e23ebd2316de4d273343`.
- **Phase 6 Step 6.1 — Header Check:**
  - `gcc -std=c11 -fsyntax-only -Wall -Wextra -Wpedantic FLOW-CODE/doc/ffi-c/flowcode_ffi.h` → exit `0` (`FLOW_STATUS_UNSUPPORTED_CAP = -101` added).
- **Phase 6 Step 6.3 (partial C-side check):**
  - `gcc -std=c11 -Wall -Wextra -Wpedantic -Werror -fsanitize=address,undefined` against `FLOW-CODE/examples/ffi-c/flow_math.c` (`OK`, `NULL_OUTPUT`, `DOMAIN_ERROR`) → `FFI_C_ASAN_UBSAN_OK` (Rust `host.rs` and Valgrind not installed in this container).
- **Command:** `env -i PATH=/usr/bin:/bin sh FLOW-CODE/scripts/verify.sh`
  - **Result:** **`12/12` PASS** (Phase 2 `50/50` including `51-sys-monotonic.flow`, `GC small churn 400k`: `maxrss_kb=12736`, fixed-point rebuild byte-identical).
- **Command:** `python3 FLOW-CODE/scripts/conformance.py`
  - **Result:** **`FLOWCODE_CONFORMANCE=PASS`**
  - `EXAMPLES_TOTAL=62 RC_STDOUT_OK=62 MSG_EXACT=0 RAW_EXACT=0 ARCHIVE_DIFF=False`
  - `DEBUG_VM_PARITY=OK lines=15 extra_suites=6 interactive_bt_locals=OK`
  - `LSP_STDIO=OK BOOT_KERNEL_BYTES=4541 IO_PROBE_ELF_BYTES=4497 IO_PROBE_FLAT_BYTES=401`
  - `FLOW_PKG_FLPK_V1=OK bytes=2715`
  - `GC_LARGE_256K=OK maxrss_kb=14072`
  - `SUPPORTED_140_CONFORMANCE=OK covered=140/140` (includes live `mono179` and `exit178` assertions)
  - `FEATURE_MATRIX total=221 supported=140 partial=5 deferred=76`
- **Phase 8 Step 8.1 — Native Benchmark Baseline (`sh FLOW-CODE/scripts/bench.sh`, 5 runs):**

| Workload | Compile (ms) | Binary (B) | Median (ms) | Mean (ms) | Peak RSS (KiB) | Verified stdout |
|---|---:|---:|---:|---:|---:|---|
| `int_sum` | `47.66` | `32,347` | `37.37` | `37.88` | `11,140` | `12500002500000` |
| `mix_loop` | `60.77` | `32,447` | `28.68` | `28.71` | `11,140` | `-2960081089534895615` |
| `str_churn` | `69.91` | `32,458` | `104.40` | `105.74` | `13,548` | `item_199999` |
| `struct_scan` | `62.25` | `32,601` | `61.13` | `60.51` | `11,596` | `249999500000` |
| `list_build` | `64.49` | `32,577` | `24.50` | `24.11` | `11,140` | `100000` |

- **Environment blockers (honest note):** `qemu-system-x86_64`, `nasm`, and `rustc`/`cargo` are not installed in this container, so Phase 7D.4 live QEMU boot, Phase 6.2 `wasm32` build, and Phase 6.3 `host.rs` harness cannot execute here.

### 2026-12-21 — Multi-Phase Execution Wave (Phase 7D.4 QEMU Boot, Phase 6.2 WASM, Phase 6.3 FFI, Phase 4.2–4.3 IPC Bridge)

- **User-space host tools installed (`/home/appuser/.local/bin/`):** `qemu-system-x86_64 7.2.22`, `nasm 2.16.01`, `rustc 1.100.1`, `cargo 1.100.1` (`wasm32-unknown-unknown`).
- **Phase 7D Step 7D.4 — Live QEMU Bare-Metal Boot:**
  - Added PVH `PT_NOTE` (`XEN_ELFNOTE_PHYS32_ENTRY = 18`, `"Xen\0"`, entry `0x100018`) to `compiler_fc/flow_freestanding.flow`; rebuilt `bin/flow_freestanding` (`53,785` B, SHA-256 `d6b180ad032887aa1f0ade34bdbcb1a42628e3914809aed1a1500f209bf16fea`; total `bin/` = `1,563,625` B).
  - Command: `./FLOW-CODE/bin/flow freestanding FLOW-CODE/examples/kernel/boot.flow /tmp/kernel.elf && timeout 3 qemu-system-x86_64 -kernel /tmp/kernel.elf -serial stdio -display none -no-reboot -m 64M`
  - **Result:** Multiboot2 ELF64 `4,541` B (`0` syscall bytes, magic `0xE85250D6` intact at segment offset `0`), booted cleanly under QEMU `7.2.22` and printed exact **`FloworkOS`** on `COM1 (0x3F8)` before remaining halted (`cli; hlt`).
- **Phase 6 Step 6.2 — WebAssembly Sandbox (`examples/wasm/`):**
  - Updated `examples/wasm/Cargo.toml` path to `../../archive/bootstrap-rust-stage0`.
  - `cargo build --manifest-path FLOW-CODE/examples/wasm/Cargo.toml --target wasm32-unknown-unknown --release` → succeeded in `13.57s`.
  - `node FLOW-CODE/examples/wasm/run.mjs` → **`WASM bridge OK`** (`ABI v1`, `stdout="Hello from WASM: 42\n"`, `sandbox_denied="CapabilityDenied: OS/host capabilities are disabled in WebAssembly sandbox"`, status `5`).
  - Metrics: raw **`1,114,055` B**, gzip (`level 9`) **`322,863` B**, cold `WebAssembly.Module` + `Instance` latency **`4.91 ms`**.
  - Added browser demo page: `FLOW-CODE/examples/wasm/index.html`.
- **Phase 6 Step 6.3 — C FFI Host Harness & ASan/UBSan (`examples/ffi-c/`):**
  - `bash FLOW-CODE/examples/ffi-c/run.sh` → **`3 passed; 0 failed`**, demo output `9`.
  - Standalone C11 `-Wall -Wextra -Wpedantic -Werror -fsanitize=address,undefined` on `flow_math.c` (`0`, `81`, `NULL`, `-0.001`, `NAN`, `-INFINITY`, `+INFINITY`) → **`FFI_C_ASAN_UBSAN_ALL_CASES_OK`**.
- **Phase 4 Steps 4.2–4.3 — `task_counter` Bidirectional NDJSON IPC Bridge (`examples/phase4/task_counter/`):**
  - Compiled `worker.flow` (`36,024` B static native ELF64) and ran `node FLOW-CODE/examples/phase4/task_counter/bridge.mjs`.
  - **Result:** **`TASK_COUNTER_IPC_BRIDGE=OK exit=0 summary=total=2 done=1 remaining=1`** (verified `init`, `add_task`, `complete_task`, `invalid_json`, `unknown_event`, `cancel`, and clean `shutdown` with zero orphan processes).

### 2026-12-21 — Wave 3 (`#176` `sys.cwd`, Phase 5.1 Default-Deny `.flowc` Caps, Phase 5.3 Fuzz Smoke)

- **Toolchain (`bin/`, total `1,568,496` B, `SHA256SUMS` `8/8 OK`):**
  - `flowc` rebuilt via double fixed-point self-hosting (`cmp` byte-identical): `1,090,462` B, SHA-256 `ad50fcb6d79714cdda77b41f9ae9bc6f37fb59384318915df870031a3bf64921`.
  - `flow_pkg` rebuilt with default-deny `.flowc` header capability check in `@cmd_pack`: `60,527` B, SHA-256 `8ad2cc3ec5001f8cfa5ceb3ecc35b2de39f2c484108d3135fab5f18dcc2e3afd`.
- **Phase 5 Step 5.1 — Default-Deny `.flowc` Capability Gate:**
  - Verified `main.flowc` (`sys.now` + `io.show`, `caps=40`) is rejected under `--caps 0` and `--caps 32`, and accepted under `--caps 40` (`DEFAULT_DENY_CAP_GATE=OK`).
- **Command:** `env -i PATH=/usr/bin:/bin sh FLOW-CODE/scripts/verify.sh`
  - **Result:** **`12/12` PASS** (Phase 2 `51/51` including `52-sys-cwd.flow`, `GC small churn 400k`: `maxrss_kb=13928`, fixed-point rebuild byte-identical `1,090,462` B).
- **Command:** `python3 FLOW-CODE/scripts/conformance.py`
  - **Result:** **`FLOWCODE_CONFORMANCE=PASS`**
  - `EXAMPLES_TOTAL=63 RC_STDOUT_OK=63 MSG_EXACT=0 RAW_EXACT=0 ARCHIVE_DIFF=False`
  - `DEBUG_VM_PARITY=OK lines=15 extra_suites=6 interactive_bt_locals=OK`
  - `LSP_STDIO=OK BOOT_KERNEL_BYTES=4541 IO_PROBE_ELF_BYTES=4497 IO_PROBE_FLAT_BYTES=401`
  - `FLOW_PKG_FLPK_V1=OK bytes=13141`
  - `GC_LARGE_256K=OK maxrss_kb=12872`
  - `SUPPORTED_141_CONFORMANCE=OK covered=141/141`
  - `FEATURE_MATRIX total=221 supported=141 partial=5 deferred=75`
- **Command:** `python3 FLOW-CODE/scripts/fuzz_smoke.py`
  - **Result:** **`FUZZ_SMOKE total=220 counts={'parser': 60, 'flowc_bin': 60, 'flpk_bin': 60, 'freestanding': 40} crashes=0 FUZZ_SMOKE=PASS`**

### 2026-12-21 — Wave 4 (`flow_pkg` SHA-256 + Verify/Unpack Cap Gate, Phase 7D.5 Layer 1 64-bit IDT QEMU, `#175` Read-Only `sys.env`)

- **Toolchain (`bin/`, total `1,588,954` B, `SHA256SUMS` `8/8 OK`):**
  - `flowc`: `1,096,435` B, SHA-256 `b2c762db74696a1a654500d9eb664ab47ae0508742b421e7356b86a372b80a4d` (double fixed-point rebuild `cmp` byte-identical; `compiler_fc/flowc.flow` `1,322,656` B).
  - `flow_pkg`: `70,232` B, SHA-256 `af1ad3a40eaa60b214b01d5d67ffd67aa6cdbff97e36d5aeb2585cb0903854a6`.
  - `flow_freestanding`: `58,565` B, SHA-256 `38e387d03036141026e8e0c2bd14305aae43d2db43808258f1b226ff7f5a531e`.
- **Phase 5 Step 5.1 & 5.5 CLI (`flow_pkg`):**
  - Pure-FlowCode FIPS 180-4 `SHA-256` matched `hashlib.sha256` across `""`, `"abc"`, 56-byte NIST vector, and `bin/flow_pkg` (`60 KB` baseline); `flow_pkg inspect` prints exact `sha256:` while preserving `FLPK v1` (`13,141` B).
  - Forged valid-checksum `FLPK` (`caps=0` containing `caps=40` `.flowc`) rejected by `verify`, `inspect`, AND `unpack` (`LOAD_AND_VERIFY_CAP_GATE=OK`).
- **Phase 7D.5 Layer 1 — Live QEMU 64-bit IDT & ISR (`examples/kernel/idt_test.flow`):**
  - Built `4,764` B Multiboot2 + PVH ELF64 (`boot.flow` unchanged at `4,541` B, `0` syscall bytes).
  - Booted live under `qemu-system-x86_64 7.2.22 -kernel` → printed exact **`FloworkOS`**, **`IDT_OK`** (from vector 3 `#BP` ISR before `iretq`), and **`AFTER_IRETQ`** on `COM1 (0x3F8)` (`QEMU_RC=124`).
- **`#175` Read-Only `sys.env(name:string) -> option<string>`:**
  - Gated behind `BIT_ENV = 128` (`53-sys-env.flow` header `caps=136`). Verified direct native execution reads `FLOW_CONF_KEY=val_ok` and returns `None` for missing keys; `flow run` confirms `sys.run` environment isolation (`MISS`).
- **Command:** `env -i PATH=/usr/bin:/bin sh FLOW-CODE/scripts/verify.sh`
  - **Result:** **`12/12` PASS** (Phase 2 `52/52` including `53-sys-env.flow`, `GC small churn 400k`: `maxrss_kb=13420`, fixed-point byte-identical `1,096,435` B).
- **Command:** `python3 FLOW-CODE/scripts/conformance.py`
  - **Result:** **`FLOWCODE_CONFORMANCE=PASS`**
  - `EXAMPLES_TOTAL=64 RC_STDOUT_OK=64 MSG_EXACT=0 RAW_EXACT=0 ARCHIVE_DIFF=False`
  - `DEBUG_VM_PARITY=OK lines=15 extra_suites=6 interactive_bt_locals=OK`
  - `LSP_STDIO=OK BOOT_KERNEL_BYTES=4541 IO_PROBE_ELF_BYTES=4497 IO_PROBE_FLAT_BYTES=401`
  - `FLOW_PKG_FLPK_V1=OK bytes=13141`
  - `GC_LARGE_256K=OK maxrss_kb=13856`
  - `SUPPORTED_141_CONFORMANCE=OK covered=141/141`
  - `FEATURE_MATRIX total=221 supported=141 partial=6 deferred=74`
- **Command:** `python3 FLOW-CODE/scripts/fuzz_smoke.py`
  - **Result:** **`FUZZ_SMOKE total=220 counts={'parser': 60, 'flowc_bin': 60, 'flpk_bin': 60, 'freestanding': 40} crashes=0 FUZZ_SMOKE=PASS`**

### 2026-12-21 — Wave 5 with Full Adversarial QC (`FLPK` v2 SHA-256 Trailer, Phase 7D.5 Layer 2 Bitmap PMM QEMU)

- **Toolchain (`bin/`, total `1,598,284` B, `SHA256SUMS` `8/8 OK`):**
  - `flow_pkg`: `72,761` B, SHA-256 `c0868580368d4b57dce050c60bef99411bdccd88ca1609b8929efd116242cb60`.
  - `flow_freestanding`: `65,366` B, SHA-256 `2de8abcbbfdc3220d60770d3903484006ef9fd77a0cf0ff3cf68ae64fd14bd64`.
- **Phase 5 Step 5.5 (Complete) — `FLPK` v2 Embedded SHA-256 + Crypto-Agile Signature Slot:**
  - `task_counter` packed deterministically as `FLPK` v2: **`13,185` B** (`+44` B vs v1 `13,141` B: `hash_alg_id=1`, `digest_len=32`, 32-byte FIPS 180-4 `SHA-256`, `sig_alg_id=0`, `key_id_len=0`, `sig_len=0`).
  - Adversarial QC (**8/8 PASS**): `V2_DETERMINISTIC=OK`, `V2_INSPECT_VERIFY_UNPACK=OK`, `QC_FLIP_PAYLOAD=REJECTED_OK`, `QC_FORGED_FNV_BAD_SHA256=REJECTED_OK` (recomputed valid FNV-1a64 still rejected by SHA-256), `QC_BAD_HASH_ALG=REJECTED_OK`, `QC_UNSUPPORTED_SIG_ALG=REJECTED_OK`, `QC_NONZERO_UNSIGNED_SIGLEN=REJECTED_OK`, `QC_LEGACY_V1_COMPAT=OK`, `QC_V2_CAP_FORGERY=REJECTED_OK`, `QC_TRUNCATED_V2=REJECTED_OK`.
- **Phase 7D.5 Layer 2 (Complete) — Live QEMU Bitmap Physical Page Allocator (`examples/kernel/pmm_test.flow`):**
  - Built `5,100` B Multiboot2 + PVH ELF64 (`boot.flow` unchanged `4,541` B, `0` syscall bytes in both).
  - Booted live under `qemu-system-x86_64 7.2.22 -kernel` → printed exact **`FloworkOS`**, **`IDT_OK`**, **`PMM_OK`** (alloc, free, reuse, double-free reject, unaligned & OOB reject), and **`KERNEL_L2_OK`** on `COM1 (0x3F8)` (`QEMU_RC=124`).
- **Command:** `env -i PATH=/usr/bin:/bin sh FLOW-CODE/scripts/verify.sh`
  - **Result:** **`12/12` PASS** (W^X static 8/8, fixed-point `1,096,435` B byte-identical, Phase 1 `11/11`, Phase 2 `52/52`, GC `400k` `maxrss_kb=13412`).
- **Command:** `python3 FLOW-CODE/scripts/conformance.py`
  - **Result:** **`FLOWCODE_CONFORMANCE=PASS`** (`64/64`, `FLOW_PKG_FLPK_V1=OK bytes=13185`, `GC_LARGE_256K=OK maxrss_kb=12312`, `141/141` Supported, `FEATURE_MATRIX total=221 supported=141 partial=6 deferred=74`).
- **Command:** `python3 FLOW-CODE/scripts/fuzz_smoke.py`
  - **Result:** **`FUZZ_SMOKE total=220 counts={'parser': 60, 'flowc_bin': 60, 'flpk_bin': 60, 'freestanding': 40} crashes=0 FUZZ_SMOKE=PASS`**

### 2026-12-21 — Wave 6 (Phase 7D.5 Layers 3–5 Live QEMU: Paging, Scheduler, Capability Syscalls + Self-Hosting RSS Finding)

- **Toolchain (`bin/`, total `1,616,923` B, `SHA256SUMS` `8/8 OK`):**
  - `flow_freestanding`: `84,005` B, SHA-256 `23fd2bb3aad868785e97065e2d96dcce2ca953610d76c660e949be3eba0996fe`.
- **Phase 7D.5 Layers 3–5 (Complete Selftest Stack) — Live QEMU (`examples/kernel/kcap_test.flow`):**
  - Built `boot.flow` (`4,541` B, `0` syscall bytes), `sched_test.flow` (`5,757` B, `0` syscall bytes), and `kcap_test.flow` (`6,032` B, `0` syscall bytes).
  - Live `qemu-system-x86_64 7.2.22 -kernel` boot (`boot.flow`): exact **`FloworkOS`**.
  - Live `qemu-system-x86_64 7.2.22 -kernel` boot (`sched_test.flow`): exact **`FloworkOS`**, **`IDT_OK`**, **`PMM_OK`**, **`PAGING_OK`**, **`SCHED_OK`**, **`KERNEL_L4_OK`**.
  - Live `qemu-system-x86_64 7.2.22 -kernel` boot (`kcap_test.flow`): exact **`FloworkOS`**, **`IDT_OK`**, **`PMM_OK`**, **`PAGING_OK`**, **`SCHED_OK`**, **`KCAP_OK`** (default-deny syscall dispatcher returns `-101` on denied/unknown caps), **`KERNEL_L5_OK`** (`QEMU_RC=124`).
- **Self-Hosting Peak RSS Finding (for Phase 5.2 / Phase 9.2):**
  - `bin/flowc` self-compiling `compiler_fc/flowc.flow`: `rc=0`, `time_ms=25347.5`, `maxrss_kb=494420` (**`482.8 MiB`**). Any `64 MiB` task heap cap must be opt-in / per-task configurable so self-hosting is never broken.
- **Command:** `env -i PATH=/usr/bin:/bin sh FLOW-CODE/scripts/verify.sh`
  - **Result:** **`12/12` PASS** (W^X static 8/8, fixed-point `1,096,435` B byte-identical, Phase 1 `11/11`, Phase 2 `52/52`, GC `400k` `maxrss_kb=13556`).
- **Command:** `python3 FLOW-CODE/scripts/conformance.py`
  - **Result:** **`FLOWCODE_CONFORMANCE=PASS`** (`64/64`, `FLOW_PKG_FLPK_V1=OK bytes=13185`, `GC_LARGE_256K=OK maxrss_kb=12556`, `141/141` Supported, `FEATURE_MATRIX total=221 supported=141 partial=6 deferred=74`).
- **Command:** `python3 FLOW-CODE/scripts/fuzz_smoke.py`
  - **Result:** **`FUZZ_SMOKE total=220 counts={'parser': 60, 'flowc_bin': 60, 'flpk_bin': 60, 'freestanding': 40} crashes=0 FUZZ_SMOKE=PASS`**

### 2026-12-21 — Wave 7 (Phase 7D.3 `--uefi` PE32+, Phase 7D.2 Extra CPU Intrinsics, `#181` `sys.duration_*`)

- **Toolchain (`bin/`, total `1,623,893` B, `SHA256SUMS` `8/8 OK`):**
  - `flowc`: `1,100,094` B, SHA-256 `a3cc8276d845bd75dc14897b49b191b53d44876186d6d2c8b0b797337e76cc2d` (fixed-point rebuild `cmp` byte-identical; `compiler_fc/flowc.flow` `1,327,742` B).
  - `flow_freestanding`: `87,316` B, SHA-256 `77d16db851ad9dd871314f17807f3e8ec85f525c1a16e2329699a21d61c2fe15`.
- **Phase 7D Step 7D.3 (`--uefi` PE32+) + Step 7D.2 Extra Intrinsics (`examples/kernel/uefi_hello.flow`):**
  - Emitted deterministic `1,024` B PE32+ `EFI_APPLICATION` (`MZ`, `e_lfanew=0x80`, `PE\0\0`, `Machine=0x8664`, `Magic=0x020B`, `Subsystem=10`, `SizeOfHeaders=0x200`, `SizeOfImage=0x2000`, `.text` RVA `0x1000`, raw `0x200`, `Characteristics=0x60000020`, `79` B code ending `31 c0 c3`, `0` syscall bytes, contains `mov rax, cr3`, `rdtsc`, `ret`).
  - Verified by GNU `objdump -h -f` (`pei-x86-64`, `start address 0x0000000000101000`, `READONLY, CODE`). Invalid flag `--bogus` rejected cleanly; `boot.flow` unchanged (`4,541` B, `0` syscall bytes).
  - *(QC caught & fixed a 4-byte PE32+ Optional Header version-pad error: `20` B → `16` B.)*
  - **Live QEMU `7.2.22` + EDK2 OVMF `2022.11-6+deb12u2` boot** (installed at `/home/appuser/.local/share/OVMF/`, loaded as `EFI/BOOT/BOOTX64.EFI` via `fat:rw:`): `BdsDxe: starting Boot0002 "UEFI QEMU HARDDISK QM00001 "` → printed exact **`FloworkOS`** on `COM1 (0x3F8)`, executed `cpu.cr3_read`, `cpu.rdtsc`, and `cpu.ret`, and returned **`EFI_SUCCESS (0)`** cleanly back to EDK2 BDS (advancing cleanly to `iPXE`, zero faults).
- **Batch B2 `#181` — `sys.duration_ms/s/min/hr(n:int) -> result<int, error>` (`examples/phase2/54-sys-duration.flow`):**
  - `DURATION_181_QC=OK` (`12/12` exact assertions: `0`, `250`, `5000`, `120000`, `3600000`, negative reject, exact signed `i64` max valid & `+1` overflow rejection for `s`, `min`, and `hr`).
- **Command:** `env -i PATH=/usr/bin:/bin sh FLOW-CODE/scripts/verify.sh`
  - **Result:** **`12/12` PASS** (W^X static 8/8, fixed-point `1,100,094` B byte-identical, Phase 1 `11/11`, Phase 2 `53/53`, GC `400k` `maxrss_kb=14032`).
- **Command:** `python3 FLOW-CODE/scripts/conformance.py`
  - **Result:** **`FLOWCODE_CONFORMANCE=PASS`** (`65/65`, `FLOW_PKG_FLPK_V1=OK bytes=13185`, `GC_LARGE_256K=OK maxrss_kb=14524`, `142/142` Supported, `FEATURE_MATRIX total=221 supported=142 partial=6 deferred=73`).
- **Command:** `python3 FLOW-CODE/scripts/fuzz_smoke.py`
  - **Result:** **`FUZZ_SMOKE total=220 counts={'parser': 60, 'flowc_bin': 60, 'flpk_bin': 60, 'freestanding': 40} crashes=0 FUZZ_SMOKE=PASS`**





### 2026-12-21 — Wave 8: Phase 8 Step 8.2 (Dead-Helper Stripping) & Step 8.9 (Rebuild Profile)

- **Change:** Deferred emission of all `133` `_rt_*` runtime helpers in `compiler_fc/native_x64.flow` until after user codegen, added exact reverse-topological reachability (`@list_has_int`, `@add_int_unique`, `@compute_live_rt_ids`), deferred all `202` user-codegen `rt_*` call sites into `rt_call_pos`/`rt_call_id` with runtime safety assertion (`debug.fail` if target `<= 0`), and guarded all `8` absolute `.bss`/`.rodata` helper fixups (`gc_bss_fix1..4`, `argc_load_fix`, `argv_load_fix`, `envp_load_fix`, `st_tbl_fix_pos`).
  - *(QC caught & fixed one frame-offset placement bug: `s4_m8..s4_m40` belonged to `rt_sys_args` rather than `rt_list_flatten`, caught immediately by `verify.sh [4/12]`.)*
- **Self-hosting fixed-point rebuild (`python3 FLOW-CODE/scripts/gen-flowc.py` → `flowc build compiler_fc/flowc.flow --native`):**
  - `compiler_fc/flowc.flow`: `1,383,834` B (`173` compiler functions).
  - Pass `w8_a`: `rc=0`, `time_ms=30126.3`, `size_b=1116819`, `maxrss_kb=464792`.
  - Pass `w8_b` (fixed point): `rc=0`, `time_ms=31175.5`, `size_b=1116819`, `maxrss_kb=459444` (**`448.7 MiB`**, down from prior `494,420 KiB` / `482.8 MiB`).
  - `cmp /tmp/flowc_w8_a /tmp/flowc_w8_b` → **`FIXED_POINT=BYTE_IDENTICAL`** (`18ea457278523c21006a181f16e9df0249339d00bbc6aa3e416bcaed3265039f`).
- **Toolchain size reduction (`bin/`, 8 static W^X ELF64 binaries: `1,623,893` B → `1,482,256` B, `-141,637` B / `-8.7%`):**
  - `flow`: `39,781` → `15,760` B (`-60.4%`)
  - `flow_fmt`: `40,962` → `15,955` B (`-61.0%`)
  - `flow_test`: `42,612` → `24,022` B (`-43.6%`)
  - `flow_debug`: `159,457` → `136,005` B (`-14.7%`)
  - `flow_lsp`: `80,910` → `59,061` B (`-27.0%`)
  - `flow_pkg`: `72,761` → `51,492` B (`-29.2%`)
  - `flow_freestanding`: `87,316` → `63,142` B (`-27.7%`)
  - `flowc`: `1,100,094` → `1,116,819` B (`-19,836` B vs unstripped `1,136,655` B)
- **Benchmark before vs after (`sh FLOW-CODE/scripts/bench.sh`, 5 runs, outputs identical):**

| Workload | Before (B) | After (B) | Size Δ | Before Compile (ms) | After Compile (ms) | Med (ms) | Peak RSS (KiB) |
|---|---:|---:|---:|---:|---:|---:|---:|
| `int_sum` | `32,726` | `3,361` | **`-89.7%`** | `47.60` | **`6.41`** | `36.65` | `11,136` |
| `mix_loop` | `32,826` | `3,461` | **`-89.5%`** | `61.43` | **`8.68`** | `29.30` | `11,136` |
| `str_churn` | `32,837` | `3,619` | **`-89.0%`** | `63.11` | **`8.39`** | `111.60` | `13,624` |
| `struct_scan` | `32,980` | `3,615` | **`-89.0%`** | `61.47` | **`8.10`** | `61.66` | `12,132` |
| `list_build` | `32,956` | `4,153` | **`-87.4%`** | `60.66` | **`9.38`** | `23.66` | `11,136` |

- **All QC Gates PASSED:**
  - `env -i PATH=/usr/bin:/bin sh FLOW-CODE/scripts/verify.sh` → **`12/12` PASS** (GC `400k` `maxrss_kb=12368`, fixed-point byte-identical `1,116,819` B).
  - `python3 FLOW-CODE/scripts/conformance.py` → **`FLOWCODE_CONFORMANCE=PASS`** (`65/65`, `GC_LARGE_256K=OK maxrss_kb=12720`, `142/142` Supported).
  - `python3 FLOW-CODE/scripts/fuzz_smoke.py` → **`FUZZ_SMOKE total=220 crashes=0 FUZZ_SMOKE=PASS`**.
  - Live QEMU `7.2.22` Multiboot2 kernel (`kcap_test.flow`, `6,032` B): `FloworkOS`, `IDT_OK`, `PMM_OK`, `PAGING_OK`, `SCHED_OK`, `KCAP_OK`, `KERNEL_L5_OK`.
  - Live QEMU `7.2.22` + EDK2 OVMF `2022.11` UEFI PE32+ (`uefi_hello.flow`, `1,024` B): `FloworkOS` printed on `COM1`, clean `EFI_SUCCESS` return to BDS.
- **No new external dependencies introduced** (`doc/REQUIREMENT.md` unchanged).


### 2026-12-21 — Wave 9: Phase 9 Steps 9.1, 9.2, 9.3, 9.4 & 9.7 (Anti-Freeze Budgets, Watchdog, Memory Quota & `@turbo`)

- **Change:** Expanded `.bss` `264 → 320` B (still 1 page) with `fuel_remaining` (`+264`), `mem_budget_bytes` (`+272`), `mem_used_bytes` (`+280`), `deadline_ns` (`+288`), and `fuel_batch_ctr` (`+296`). Added 4 `nasm`-verified x86-64 stubs (`rt_budget_init` `521` B, `rt_fuel_slow` `296` B, `rt_quota_mmap` `148` B, `rt_quota_munmap` `43` B), replaced all 7 `sys_mmap`/`sys_munmap` sequences inside `emit_rt_gc_alloc` with exact 7-byte `call rel32; nop; nop` hooks, routed `emit_rt_mmap_or_oom` and `emit_rt_munmap` through quota accounting, parsed standalone `@turbo` in `compiler_fc/main.flow` (emitting backward-compatible `"__flow_turbo__"` local metadata), and emitted 21-byte batched loop back-edge checks (`1024` steps/check) across conditional (`ok==11`), counted (`ok==19`), and each (`ok==21`) loops outside `@turbo` functions.
  - Default policy: unlimited (`0`) when `FLOW_MAX_STEPS`, `FLOW_MAX_MEM_BYTES`/`FLOW_MAX_MEM_MB`, and `FLOW_DEADLINE_MS` are unset or invalid, protecting trusted CLI builds (`flowc` self-hosting).
- **Self-hosting fixed-point rebuild (`python3 FLOW-CODE/scripts/gen-flowc.py` → triple rebuild):**
  - `compiler_fc/flowc.flow`: `1,396,668` B (`173` compiler functions).
  - Pass `w9_1` (built by Wave 8 `bin/flowc`): `rc=0`, `time_ms=30638.7`, `size_b=1142156`, `maxrss_kb=485852`.
  - Pass `w9_2` (Phase 9 active): `rc=0`, `time_ms=28752.4`, `size_b=1148531`, `maxrss_kb=485476`.
  - Pass `w9_3` (fixed point): `rc=0`, `time_ms=28460.9`, `size_b=1148531`, `maxrss_kb=483704` (`472.4 MiB`).
  - `cmp /tmp/flowc_w9_2 /tmp/flowc_w9_3` → **`FIXED_POINT=BYTE_IDENTICAL`** (`0a8a50866eea626b407cec454dd1dce91b96ac80011b4f43ffa15e75a7ed8820`).
- **Toolchain sizes (`bin/`, 8 static W^X ELF64 binaries: `1,482,256` B → `1,524,069` B, `+41,813` B / `+2.8%`):**
  - `flow`: `15,760` → `16,864` B (`+1,104` B)
  - `flowc`: `1,116,819` → `1,148,531` B (`+31,712` B)
  - `flow_fmt`: `15,955` → `17,227` B (`+1,272` B)
  - `flow_test`: `24,022` → `25,147` B (`+1,125` B)
  - `flow_debug`: `136,005` → `138,159` B (`+2,154` B)
  - `flow_lsp`: `59,061` → `60,837` B (`+1,776` B)
  - `flow_pkg`: `51,492` → `53,016` B (`+1,524` B)
  - `flow_freestanding`: `63,142` → `64,288` B (`+1,146` B)
- **Phase 9 Step 9.7 acceptance tests (`ALL_PHASE9_ACCEPTANCE_TESTS=PASS` + `ALL_EDGE_TESTS=PASS`):**
  - Infinite loop + `FLOW_MAX_STEPS=50000` → **`rc=98`**, `dt=1.2 ms`, stderr `runtime error: cpu fuel budget exceeded`.
  - Infinite loop + `FLOW_DEADLINE_MS=60` → **`rc=98`**, `dt=60.9 ms`, stderr `runtime error: watchdog deadline exceeded`.
  - Counted loop + `FLOW_DEADLINE_MS=50` → **`rc=98`**, `dt=51.1 ms`, stderr `runtime error: watchdog deadline exceeded`.
  - Isolated `LoopEachNext` (`xs -> loop x`, setup inside `@turbo`) + `FLOW_MAX_STEPS=2000` → **`rc=98`**, `dt=1.6 ms`; with `10000` → **`rc=0`**, stdout `12497500`.
  - Allocation churn + `FLOW_MAX_MEM_BYTES=65536` → **`rc=99`**, `dt=0.9 ms`, stderr `runtime error: memory quota exceeded`.
  - Allocation churn + `FLOW_MAX_MEM_MB=1` → **`rc=99`**, `dt=0.8 ms`, stderr `runtime error: memory quota exceeded`.
  - `@turbo` bypass equivalence (`sum_turbo 10000` vs `sum_normal 10000`, `FLOW_MAX_STEPS=2000`): `@turbo` **`rc=0`**, stdout `49995000`; non-`@turbo` **`rc=98`**; unlimited `normal == turbo == 49995000`.
  - `@turbo` + `FLOW_MAX_MEM_BYTES=65536` → **`rc=99`**, `dt=0.9 ms` (memory safety preserved inside `@turbo`).
  - Generous budgets & malformed env vars (`abc`, `-5`, `""`) → **`rc=0`**, stdout `49995000`.
- **Overhead benchmark vs Wave 8 (`sh FLOW-CODE/scripts/bench.sh`, 5 runs, outputs identical):**

| Workload | Wave 8 (B) | Wave 9 (B) | Size Δ | Compile (ms) | Wave 8 Med (ms) | Wave 9 Med (ms) | Med Δ | Peak RSS (KiB) |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `int_sum` | `3,361` | `4,395` | `+1,034` | `7.37` | `36.65` | `37.37` | `+2.0%` | `11,548` |
| `mix_loop` | `3,461` | `4,495` | `+1,034` | `9.21` | `29.30` | `29.33` | `+0.1%` | `11,548` |
| `str_churn` | `3,619` | `4,653` | `+1,034` | `9.07` | `111.60` | `104.74` | `-6.1%` | `13,108` |
| `struct_scan` | `3,615` | `4,649` | `+1,034` | `8.52` | `61.66` | `58.99` | `-4.3%` | `12,140` |
| `list_build` | `4,153` | `5,187` | `+1,034` | `9.34` | `23.66` | `23.10` | `-2.4%` | `11,548` |

- **All QC Gates PASSED:**
  - `env -i PATH=/usr/bin:/bin sh FLOW-CODE/scripts/verify.sh` → **`12/12` PASS** (SHA256SUMS 8/8, W^X 8/8, fixed-point byte-identical `1,148,531` B, Phase 1 `11/11`, Phase 2 `54/54` incl. `55-anti-freeze-budget.flow`, GC `400k` `maxrss_kb=13292`).
  - `python3 FLOW-CODE/scripts/conformance.py` → **`FLOWCODE_CONFORMANCE=PASS`** (`66/66`, `GC_LARGE_256K=OK maxrss_kb=13760`, **`ANTI_FREEZE_BUDGET=OK fuel=98 watchdog=98 quota=99 turbo=0`**, `142/142` Supported).
  - `python3 FLOW-CODE/scripts/fuzz_smoke.py` → **`FUZZ_SMOKE total=220 crashes=0 FUZZ_SMOKE=PASS`**.
  - Live QEMU `7.2.22` Multiboot2 kernel (`examples/kernel/kcap_test.flow`, `6,032` B): `FloworkOS`, `IDT_OK`, `PMM_OK`, `PAGING_OK`, `SCHED_OK`, `KCAP_OK`, `KERNEL_L5_OK`.
  - Live QEMU `7.2.22` + EDK2 OVMF `2022.11` UEFI PE32+ (`examples/kernel/uefi_hello.flow`, `1,024` B): `FloworkOS` on `COM1`, clean `EFI_SUCCESS` return (`cpu.ret`).
- **No new external dependencies introduced** (`doc/REQUIREMENT.md` unchanged).


### 2026-12-21 — Wave 10 Hardening, Phase 9.5/9.6, Phase 8.1/8.9 Baseline & Phase 10 IP Shield Core

- **Repo & Toolchain Rename:** renamed `FLOWDE` → `FLOW-CODE` and verified all 8 static W^X ELF64 binaries (`bin/`, total **`1,586,895` B**, `+62,826` B / `+4.1%` vs Wave 9 `1,524,069` B; `SHA256SUMS` `8/8 OK`):
  - `flowc`: `1,148,531` → **`1,209,621` B** (`e6abc3d7aa2e911f79ae2e639d971903bbed3ba4424b29ae20c280ec0279a5b1`), `compiler_fc/flowc.flow` `1,447,553` B (`198` compiler functions), double fixed-point rebuild `cmp` **byte-identical** (`time_s=31.99`, `maxrss_kb=481184`).
  - `flow_debug`: `138,159` → **`139,086` B** (`b15d1d5e7692a25dea03495a178df6f5fbaf367739548d8991dd8115d041e3c9`), adds `--symbol-map <path>` offline map validation/load.
  - `flow_pkg`: `53,016` → **`53,825` B** (`fe3aa75b2050b6f076b933af35df6b28529f66ba19d6e5aa974a8e8d2bd88ead`), adds `--interface-only` pack mode.
- **Wave 10 Hardening (`#033` `$$`/`${id}`, `#175` `sys.set_env`/`sys.unset_env`, relative `openat2(RESOLVE_BENEATH)`, Phase 9.6 `sandbox-run.sh`):**
  - `examples/phase2/56-fmt-escape-braced.flow`: restored and passing (`$$` escape, `${ident}` interpolation, compile-time rejection of unclosed `${`/empty `${}`/invalid chars).
  - `examples/phase2/57-sys-set-env.flow`: restored and passing (`rt_sys_env` overlay-aware 365 B + `rt_env_ovl_put` 366 B lazily allocating 16 KiB via `rt_quota_mmap`, gated behind cap bit `128`).
  - `@emit_sys_openat2` (55 B) wired at all 4 `fs.*` open sites: relative paths pass `RESOLVE_BENEATH (0x08)` to `openat2(437)`; absolute paths pass `resolve=0` (preserving `flowc` & `s138` `/tmp/...` paths); fallback to `openat(257)` only on `-ENOSYS (-38)`.
  - `conformance.py`: **`WAVE10_HARDENING=OK fmt033=OK env175=OK openat2=RESOLVE_BENEATH sandbox=OK`**.
- **Phase 9 Step 9.5 — `task_counter` IPC Bridge Heartbeat:**
  - `node FLOW-CODE/examples/phase4/task_counter/bridge.mjs` → **`TASK_COUNTER_IPC_BRIDGE=OK exit=0 summary=total=2 done=1 remaining=1 runaway_exit=98 ui_ticks=11 max_hb_ms=6.4`** (second run after Phase 10; pre-Phase 10 run `max_hb_ms=6.5`, well under `< 16 ms` frame budget).
- **Phase 8 Step 8.1 — Native Benchmark Baseline (after Wave 10, `sh FLOW-CODE/scripts/bench.sh`):**

| Workload | Compile (ms) | Binary (B) | Median (ms) | Mean (ms) | Peak RSS (KiB) | Verified stdout |
|---|---:|---:|---:|---:|---:|---|
| `int_sum` | `15.49` | `4,395` | `74.62` | `69.38` | `12,960` | `12500002500000` |
| `mix_loop` | `20.71` | `4,495` | `58.57` | `57.86` | `12,960` | `-2960081089534895615` |
| `str_churn` | `15.11` | `4,653` | `150.12` | `145.35` | `13,080` | `item_199999` |
| `struct_scan` | `10.36` | `4,649` | `85.16` | `86.64` | `12,960` | `249999500000` |
| `list_build` | `11.03` | `5,187` | `36.88` | `40.05` | `12,960` | `100000` |

*(Step 8.3 note: `imul rax, rcx` is immediately followed by `jo rt_overflow`, so naive `shl` strength reduction without overflow guards would break signed overflow semantics; intentionally deferred.)*

- **Phase 10 IP Shield Core (`Steps 10.1, 10.2, 10.3, 10.4-neutral, 10.6, 10.7, 10.8`; Step 10.5 `@shield` micro-VM + CFG flattening remains open):**
  - Acceptance suite (**10/10 PASS**):
    - `1_EQUIV=OK` (plain, `--release`, seed A1, seed A2, seed B, `auto` all print `"SECRET_FIXTURE_STRING\n42\n"`)
    - `2_ZERO_STRING_LEAK=OK` (`0` raw binary matches for `SECRET_FIXTURE_STRING`, `TOKEN_ALPHA`, `SecretCfg`, `secret_app`)
    - `3_ZERO_SYMBOL_LEAK=OK` (`readelf -s` has `0` user symbols)
    - `4_REPRO_POLY=OK h_a=120856eb6e42 h_b=3051c1536589` (fixed seed reproducible, distinct seeds polymorphic)
    - `5_TAMPER_EXIT_97=OK flip_off=2916 stderr_len=0` (1-byte flip in `LOAD R E` aborts silently with exit `97`)
    - `6_SYMMAP_DEBUG=OK` (`flow_debug --symbol-map` validates & reports external JSON symbol map)
    - `7_EMIT_INTERFACE=OK` (`--emit-interface` writes typed `.flowi` stub without bodies/private helpers)
    - `8_SPLIT_LOGIC_BOUNDARY=OK` (`@server_only` rejected under `--client-only`)
    - `9_PKG_INTERFACE_ONLY=OK` (`flow_pkg pack --interface-only` omits `.flow` sources)
    - `10_WX_OK=OK plain=4372B rel=4372B shield=5833B`
  - Throughput overhead (`int_sum`, 5 runs):

| Mode | Binary (B) | Median (ms) | Mean (ms) |
|---|---:|---:|---:|
| `unshielded` | `4,395` | `41.92` | `41.37` |
| `--release` | `4,395` | `49.21` | `46.81` |
| `--shield` | `5,656` | `40.24` | `42.33` |

- **Final Verification Gates (post-Phase 10 `bin/` install — ALL PASS):**
  - `env -i PATH=/usr/bin:/bin sh FLOW-CODE/scripts/verify.sh` → **`12/12` PASS** (SHA256SUMS `8/8`, W^X `8/8`, fixed-point `1,209,621` B byte-identical, Phase 1 `11/11`, Phase 2 `56/56`, Phase 3 `out=27`, GC `400k` `maxrss_kb=12812`, `kernel.elf` `4,541` B).
  - `python3 FLOW-CODE/scripts/conformance.py` → **`FLOWCODE_CONFORMANCE=PASS`** (`EXAMPLES_TOTAL=68 RC_STDOUT_OK=68`, `GC_LARGE_256K=OK maxrss_kb=14008`, `ANTI_FREEZE_BUDGET=OK fuel=98 watchdog=98 quota=99 turbo=0`, `WAVE10_HARDENING=OK fmt033=OK env175=OK openat2=RESOLVE_BENEATH sandbox=OK`, `SUPPORTED_143_CONFORMANCE=OK covered=143/143`, `FEATURE_MATRIX total=221 supported=143 partial=5 deferred=73`).
  - `python3 FLOW-CODE/scripts/fuzz_smoke.py` → **`FUZZ_SMOKE total=220 crashes=0 FUZZ_SMOKE=PASS`**.
- **No new external dependencies introduced** (`doc/REQUIREMENT.md` unchanged).


### 2026-12-21 — Wave 11: Phase 10.2 Offline Symbolication, Phase 10.4 Struct Permutation & Const Masking, Phase 7D.1 `@packed` & 7D.2 Extra CPU Intrinsics

- **Toolchain (`bin/`, 8 static W^X ELF64 binaries, total `1,605,598` B, `+18,703` B / `+1.2%` vs Wave 10/Phase 10 Core; `SHA256SUMS` `8/8 OK`):**
  - `flowc`: `1,209,621` → **`1,214,034` B** (`356357d90dff14b1134b3713934f58196628132c5013a8d74ab5bba5f29b61d8`), `compiler_fc/flowc.flow` `1,454,432` B (`190` compiler functions emitted by `gen-flowc.py`); double fixed-point rebuild `dt=35.33s` / `37.30s`, `cmp` **byte-identical**.
  - `flow_debug`: `139,086` → **`146,241` B** (`651fd35c5d4455e439b63ab67f81179a046b517407b3b293010bab81f41e872a`), adds `symbolicate <map.symmap> <0xaddr> [--json]` and parses `seed`, `watermark`, and `functions` count on `--symbol-map`.
  - `flow_freestanding`: `64,288` → **`71,423` B** (`1452142045b421e69668285466601445ebf47944b236947fa4be3cccd55dc67d`), adds `@packed struct` zero-padding layout validator (`u8`, `u16`, `u32`, `u64`, `usize`, `T[N]`), `assert_size`, `assert_offset`, and `cpu.cr3_write`, `cpu.swapgs`, `cpu.sysretq`, `cpu.rdmsr <msr>`, `cpu.wrmsr <msr>`.
- **Phase 10.2 & 10.4 Verification (`poly_app.flow`, 7 checks — ALL PASS):**
  - Live `debug.print` (stderr) proved physical field reordering across seeds while keeping every logical field name/value intact:
    - `plain`: `SecretCfg { alpha: 1, beta: 2, gamma: 3, delta: SECRET_FIXTURE_STRING }`
    - `seedA (0x9f3a7c12d84e102b)`: `SecretCfg { gamma: 3, delta: SECRET_FIXTURE_STRING, beta: 2, alpha: 1 }`
    - `seedB (0x1234567890abcdef)`: `SecretCfg { beta: 2, delta: SECRET_FIXTURE_STRING, alpha: 1, gamma: 3 }`
  - `2_ZERO_STRING_AND_CONST_LEAK=OK`: `777777777777777` (LE64) present in plain ELF64, **absent** in `--shield` ELF64; zero raw matches for `SECRET_FIXTURE_STRING`, `SecretCfg`, `helper_calc`, `poly_app`.
  - `3_REPRO_POLY=OK h_a=1d685649adda h_b=988a27cbe43c` (fixed seed byte-identical, distinct seeds polymorphic).
  - `4_SYMBOLICATE_OK`: `helper_calc` emitted at `addr=0x00000000004001ed`, `size=289`; `flow_debug symbolicate` resolved `0x4001f4` → `helper_calc+0x0000000000000007` (text & JSON), and out-of-range `0x1000` → `matched=false`.
  - `5_FLOW_DEBUG_INFO_SYMMAP=OK`: `symbol_map: ... (seed=0x9f3a7c12d84e102b, watermark=cust-42, functions=2)`.
  - `6_TAMPER_EXIT_97=OK`: 1-byte flip in `LOAD R E` aborts silently with exit `97`.
- **Phase 7D.1 & 7D.2 Verification (`examples/kernel/layout_test.flow`):**
  - Compiled Multiboot2 ELF64 **`4,403` B** and flat binary **`307` B** (`0` `0x0F 0x05` syscall bytes); `objdump -D -b binary -m i386:x86-64 -M intel` verified exact encodings `0f 20 d8`, `0f 22 d8`, `b9 80 00 00 c0`, `0f 32`, `0f 30`, `0f 01 f8`, `48 0f 07`, `c3`.
  - Negative suite **5/5 rejected cleanly**: `size_mismatch`, `offset_mismatch`, `bad_type`, `zero_arr`, `unclosed`.
  - `boot.flow` unchanged at exact **`4,541` B**.
- **Final Verification Gates (post-Wave 11 `bin/` install — ALL PASS):**
  - `env -i PATH=/usr/bin:/bin sh FLOW-CODE/scripts/verify.sh` → **`12/12` PASS** (SHA256SUMS `8/8`, W^X `8/8`, fixed-point `1,214,034` B byte-identical, Phase 1 `11/11`, Phase 2 `56/56`, Phase 3 `out=27`, GC `400k` `maxrss_kb=13224`, `kernel.elf` `4,541` B).
  - `python3 FLOW-CODE/scripts/conformance.py` → **`FLOWCODE_CONFORMANCE=PASS`** (`EXAMPLES_TOTAL=68 RC_STDOUT_OK=68`, `GC_LARGE_256K=OK maxrss_kb=12936`, `ANTI_FREEZE_BUDGET=OK fuel=98 watchdog=98 quota=99 turbo=0`, `WAVE10_HARDENING=OK fmt033=OK env175=OK openat2=RESOLVE_BENEATH sandbox=OK`, `SUPPORTED_143_CONFORMANCE=OK covered=143/143`, `FEATURE_MATRIX total=221 supported=143 partial=5 deferred=73`).
  - `python3 FLOW-CODE/scripts/fuzz_smoke.py` → **`FUZZ_SMOKE total=220 crashes=0 FUZZ_SMOKE=PASS`**.
  - `node FLOW-CODE/examples/phase4/task_counter/bridge.mjs` → **`TASK_COUNTER_IPC_BRIDGE=OK exit=0 summary=total=2 done=1 remaining=1 runaway_exit=98 ui_ticks=12 max_hb_ms=6.4`**.
- **No new external dependencies introduced** (`doc/REQUIREMENT.md` unchanged).

### 2026-12-21 — Wave 17: Environment Setup, Live QEMU/OVMF Verification, `bench.sh` Wave 16 Check, `flow_pkg` Crypto-Agile Diagnostics & Headless Bundle Lifecycle

- **Developer Prerequisites Installed (`doc/REQUIREMENT.md` user-space Debian 12 bookworm):**
  - EDK2 `OVMF` `2022.11-6+deb12u2` (`$HOME/.local/share/OVMF/`)
  - `nasm` `2.16.01` (`$HOME/.local/bin/nasm`)
  - `rustc` / `cargo` `1.100.1` + `wasm32-unknown-unknown` target
  - `qemu-system-x86_64` `7.2.22` (`Debian 1:7.2+dfsg-7+deb12u18+b3`, `$HOME/.local/bin/qemu-system-x86_64` wrapper setting `QEMU_MODULE_DIR`)
- **Live Bare-Metal & UEFI Boots (PASS):**
  - Multiboot2 + PVH `examples/kernel/kcap_test.flow` (`6,032` B) under `qemu-system-x86_64`: printed `FloworkOS`, `IDT_OK`, `PMM_OK`, `PAGING_OK`, `SCHED_OK`, `KCAP_OK`, `KERNEL_L5_OK`.
  - UEFI PE32+ `examples/kernel/uefi_hello.flow` (`1,024` B) under `qemu-system-x86_64` + EDK2 `OVMF`: printed `FloworkOS` on `COM1` and returned `EFI_SUCCESS` cleanly to BDS.
- **Interop & Benchmarks (`scripts/bench.sh`, Wave 16 `bin/flowc` `1,039,514` B):**
  - `node FLOW-CODE/examples/wasm/run.mjs`: `WASM bridge OK (1114055 bytes, ABI v1)`.
  - `bash FLOW-CODE/examples/ffi-c/run.sh`: `3 passed; 0 failed` + `9`.
  - `int_sum`: `compile_ms=6.55`, `size_b=4349`, `med_ms=21.87`, `mean_ms=21.67`, `rss_kb=11132`
  - `mix_loop`: `compile_ms=7.68`, `size_b=4453`, `med_ms=13.76`, `mean_ms=14.29`, `rss_kb=11132`
  - `str_churn`: `compile_ms=12.51`, `size_b=4619`, `med_ms=81.92`, `mean_ms=83.12`, `rss_kb=13440`
  - `struct_scan`: `compile_ms=6.95`, `size_b=4589`, `med_ms=49.66`, `mean_ms=49.41`, `rss_kb=12064`
  - `list_build`: `compile_ms=8.19`, `size_b=5158`, `med_ms=17.41`, `mean_ms=20.20`, `rss_kb=11132`
- **`flow_pkg` Crypto-Agile Registry Hardening & Headless Bundle Lifecycle (Phase 5.4 / 5.8 partial):**
  - Rebuilt `FLOW-CODE/bin/flow_pkg` (`53,825` → **`50,471` B**, SHA-256 `7125dd709db455a67ac623582ccaa88d88470f567d031647b1d6d5ba9b0cc163`); total `bin/` **`1,427,724` B**.
  - `flow pkg inspect` prints `signature: unsigned (sig_alg_id=0; reserved 1=Ed25519, 2=Hybrid ML-DSA, 3=Hybrid SLH-DSA)`.
  - Negative checks **4/4 PASS**: `id=1` (`Ed25519`), `id=2` (`Hybrid Ed25519+ML-DSA`), `id=3` (`Hybrid Ed25519+SLH-DSA`), `id=99` (`unknown signature algorithm id=99`).
  - Added `FLOWC_BIN` override to `examples/phase4/task_counter/bridge.mjs`; clean `pack` (`14,775` B) → `verify` → `unpack` → `FLOWC_BIN=... node bridge.mjs` (`TASK_COUNTER_IPC_BRIDGE=OK exit=0 runaway_exit=98 ui_ticks=12 max_hb_ms=6.2`) → uninstall (`UNINSTALL_OK`). *(Native Slint GUI render & cryptographic signature remain open in `ROADMAP.md`.)*
- **Final Verification Gates (ALL PASS):**
  - `env -i PATH=/usr/bin:/bin sh FLOW-CODE/scripts/verify.sh` → **`12/12` PASS** (SHA256SUMS `8/8`, W^X `8/8`, fixed-point `1,039,514` B byte-identical, Phase 1 `11/11`, Phase 2 `56/56`, Phase 3 `out=27`, GC `400k` `maxrss_kb=13380`).
  - `python3 FLOW-CODE/scripts/conformance.py` → **`FLOWCODE_CONFORMANCE=PASS`** (`68/68` examples, `GC_LARGE_256K` `maxrss_kb=14176`, `143/143` Supported, `221` total).
  - `python3 FLOW-CODE/scripts/fuzz_smoke.py` → **`FUZZ_SMOKE total=220 crashes=0 FUZZ_SMOKE=PASS`**.

### 2026-12-22 — Wave 18: Audited `libsodium` + `liboqs` Crypto/PQC Integration (`tools/flpk_crypto/`)

- **Additional Requirements Installed & Logged in `doc/REQUIREMENT.md`:**
  - `libsodium23` / `libsodium-dev` `1.0.18-1+deb12u1` (`$HOME/.local/deps/usr/`)
  - `liboqs` `0.17.0` minimal static build (`$HOME/.local/oqs/lib/liboqs.a`, `1.2M`, `ML-KEM-768`, `ML-DSA-65`, `SLH-DSA-pure-SHA2-128s`, `OQS_USE_OPENSSL=OFF`)
  - `libssl-dev` `3.0.20-1~deb12u2` (`$HOME/.local/deps/usr/include/openssl/`)
  - `cmake` `3.31.6` (`$HOME/.local/bin/cmake`)
  - `valgrind` `3.19.0-1` + `libc6-dbg` `2.36-9+deb12u15` *(installed; non-root `ld-linux` redirect requires system `/usr/lib/debug`, so GCC ASan/UBSan is used as primary sanitizer)*
- **Command:** `bash FLOW-CODE/tools/flpk_crypto/build_and_test.sh` (compiled with `gcc -std=c11 -O2 -Wall -Wextra -Wpedantic -fsanitize=address,undefined`)
- **Output (`FLPK_CRYPTO_PQC=PASS`, exit `0`, zero warnings, zero ASan/UBSan findings):**
  - `RFC8032_ED25519_KATS=OK`
  - `CHACHA20_POLY1305_256=OK`
  - `ARGON2ID_KDF=OK`
  - `HYBRID_X25519_ML_KEM_768=OK`
  - `task_counter.flowpkg` unsigned input: `14,775` B
  - `alg_id=1` (Ed25519): `14,847` B (`sig_len=64`) → `VERIFY_OK`, `TAMPER_REJECTED`
  - `alg_id=2` (Hybrid Ed25519 + ML-DSA-65): `18,156` B (`sig_len=3,373`) → `VERIFY_OK`, `TAMPER_REJECTED`
  - `alg_id=3` (Hybrid Ed25519 + SLH-DSA-pure-SHA2-128s): `22,703` B (`sig_len=7,920`) → `VERIFY_OK`, `TAMPER_REJECTED`

### 2026-12-22 — Wave 19: Phase 5.7 `@const_time` Native Codegen, Phase 7D.2 Hardware Intrinsics & Spec Sync

- **Phase 5 Step 5.7 (`compiler_fc/main.flow` + `compiler_fc/native_x64.flow`):**
  - Added `@const_time` annotation emitting backward-compatible `"__flow_const_time__"` (19 B) metadata token.
  - Native backend excludes `@const_time` functions from randomized `@shield` micro-VM (`vm_elig_ok`), `SplitMix64` basic-block permutation (`nb_elig_ok`), and peephole/constant-propagation/DCE shortcuts (`ph_opt_ok`), and emits non-elidable local/parameter stack-slot zeroization (`cld; xor eax, eax; mov ecx, lc; lea rdi, [rbp - lc*8]; rep stosq; mfence`) on `Return`, `ReturnUnit`, and fallback epilogue.
  - Double fixed-point rebuild (`compiler_fc/flowc.flow` `1,599,923` B, `195` functions): **`1,042,199` B byte-identical** (`cmp` OK, SHA-256 `45bffd0557e536a70e97e7d3112f72ad953a0548cbb6e0cb8c7c3de7f5719e76`).
  - `examples/security/const_time_test.flow`: `plain` (`5,185` B), `--shield --shield-seed 11111` (`6,965` B), `--shield --shield-seed 99999` (`6,967` B) → identical stdout, **`7`** `rep stosq; mfence` sequences in each (`CONST_TIME_ZEROIZE_AND_PARITY=OK`).
- **Phase 7D.2 Hardware Intrinsics (`compiler_fc/flow_freestanding.flow`):**
  - Added `nasm 2.16.01`-verified `cpu.mfence`, `cpu.lfence`, `cpu.sfence`, `cpu.wbinvd`, `cpu.cr2_read`, `cpu.cr4_read`, `port.in_u16`, `port.in_u32`, `port.out_u16`, and `port.out_u32`.
  - Rebuilt `FLOW-CODE/bin/flow_freestanding` (**`58,287` B**, SHA-256 `a53fd85fd4024d5906844da1305d7c4bd209d3857fbeb44884d3013871588572`); total `bin/` **`1,417,273` B** (`-10,451` B vs Wave 17).
  - `examples/kernel/hw_intrinsics_test.flow`: `4,470` B ELF64, `374` B flat, `0` syscall bytes (`HW_SYSCALL_ZERO=OK`), exact `objdump -D -b binary -m i386:x86-64 -M intel` disassembly.
- **Docs Synced:** `doc/THREAT_MODEL_V1.md`, `doc/FREESTANDING_SPEC.md`, `doc/RELEASE_MANIFEST.md`, `doc/DONE.md`, `doc/ROADMAP.md` (`Step 5.7` moved to `DONE.md`).
- **Benchmark (`sh FLOW-CODE/scripts/bench.sh`, solo run, Wave 19 `flowc` `1,042,199` B):**
  - `int_sum`: `compile_ms=6.79`, `size_b=4349`, `med_ms=30.34`, `mean_ms=30.25`, `rss_kb=11968`
  - `mix_loop`: `compile_ms=19.88`, `size_b=4453`, `med_ms=19.55`, `mean_ms=21.45`, `rss_kb=11968`
  - `str_churn`: `compile_ms=16.02`, `size_b=4619`, `med_ms=121.38`, `mean_ms=118.94`, `rss_kb=13388`
  - `struct_scan`: `compile_ms=13.96`, `size_b=4589`, `med_ms=83.51`, `mean_ms=80.71`, `rss_kb=11968`
  - `list_build`: `compile_ms=9.38`, `size_b=5158`, `med_ms=27.44`, `mean_ms=30.19`, `rss_kb=11968`
- **Final Verification Gates (ALL PASS):**
  - `env -i PATH=/usr/bin:/bin sh FLOW-CODE/scripts/verify.sh` → **`12/12` PASS** (SHA256SUMS `8/8`, W^X `8/8`, fixed-point `1,042,199` B byte-identical, Phase 1 `11/11`, Phase 2 `56/56`, Phase 3 `out=27`, GC `400k` `maxrss_kb=12904`, `kernel.elf` `4,541` B).
  - `python3 FLOW-CODE/scripts/conformance.py` → **`FLOWCODE_CONFORMANCE=PASS`** (`68/68` examples, `GC_LARGE_256K` `maxrss_kb=13660`, `143/143` Supported, `221` total).
  - `python3 FLOW-CODE/scripts/fuzz_smoke.py` → **`FUZZ_SMOKE total=220 crashes=0 FUZZ_SMOKE=PASS`**.
  - Live QEMU Multiboot2+PVH `kcap_test.flow` (`6,032` B): `FloworkOS`, `IDT_OK`, `PMM_OK`, `PAGING_OK`, `SCHED_OK`, `KCAP_OK`, `KERNEL_L5_OK`.
  - Live QEMU+OVMF UEFI `uefi_hello.flow` (`1,024` B): **`UEFI_OVMF_W19=OK`**.

### 2026-12-22 — Wave 20: Opt-In `FLOW_CONFINE_ABS=1`, In-Place RMW `add/sub` Peephole & 7 Bare-Metal Intrinsics

- **Phase 5 Step 5.2 (`native_x64.flow`):** added `rt_confine_init` (90 B, exact NUL-terminated match on `FLOW_CONFINE_ABS=1`, `.bss+304`) and `rt_openat2_confined` (84 B, returning `-EACCES` on leading `'/'` when set; keeping `RESOLVE_BENEATH` on relative paths and `-ENOSYS` fallback) across `fs_read`, `fs_write_raw`, `fs_read_dir`, and `fs_rmdir_rec`. `examples/security/confine_abs_test.flow` → **`FLOW_CONFINE_ABS=OK`** (unset allows `/etc/hostname`, `=1` denies `/etc/hostname` and allows relative `ok.txt`, `=10` allows `/etc/hostname`).
- **Phase 8 Step 8.3 (`native_x64.flow`):** added in-place RMW `add/sub qword [rbp+disp32], imm8/imm32` and `add/sub qword [rbp+disp32], rax` + `jo rt_overflow` when `ph_a_3 == oa`. 3-stage fixed-point rebuild (`compiler_fc/flowc.flow` `1,609,423` B, `195` functions): stage 1 (`1,046,860` B) → stage 2 (`1,042,576` B, **`-4,284` B**) → stage 3 (`1,042,576` B, byte-identical, SHA-256 `84a4901acef81f85c2415dec446ef94feaa58539c3f2a29dfae37f5798128cb3`). Overflow traps preserved (`RMW_OVERFLOW_TRAPS=OK`).
- **Phase 7D.2 (`flow_freestanding.flow`):** added `nasm`-verified `mmio.read_u16`, `mmio.write_u16`, `mmio.read_u64`, `mmio.write_u64`, `cpu.lgdt`, `cpu.lidt`, and `cpu.iretq`. Rebuilt `FLOW-CODE/bin/flow_freestanding` (**`61,478` B**, SHA-256 `0ac1ca13b2d17f1c17011934d4ebceb1eb855cae2d5a8672a2e7de272a4d26bf`); `examples/kernel/hw_intrinsics_test.flow`: `4,562` B ELF64, `466` B flat, `0` syscall bytes (`HW20_SYSCALL_ZERO=OK`), exact `objdump` output. Total `bin/` = **`1,420,841` B**.
- **Solo Benchmark (`sh FLOW-CODE/scripts/bench.sh`, Wave 20 `flowc` `1,042,576` B — all-time fastest medians):**
  - `int_sum`: `compile_ms=6.01`, `size_b=4511`, `med_ms=21.42`, `mean_ms=21.95`, `rss_kb=12156`
  - `mix_loop`: `compile_ms=6.17`, `size_b=4622`, `med_ms=10.71`, `mean_ms=10.72`, `rss_kb=12156`
  - `str_churn`: `compile_ms=8.09`, `size_b=4788`, `med_ms=73.50`, `mean_ms=74.01`, `rss_kb=13280`
  - `struct_scan`: `compile_ms=6.01`, `size_b=4758`, `med_ms=45.03`, `mean_ms=46.03`, `rss_kb=12156`
  - `list_build`: `compile_ms=7.94`, `size_b=5327`, `med_ms=16.63`, `mean_ms=17.00`, `rss_kb=12156`
- **Final Verification Gates (ALL PASS):**
  - `env -i PATH=/usr/bin:/bin sh FLOW-CODE/scripts/verify.sh` → **`12/12` PASS** (SHA256SUMS `8/8`, W^X `8/8`, fixed-point `1,042,576` B byte-identical, Phase 1 `11/11`, Phase 2 `56/56`, Phase 3 `out=27`, GC `400k` `maxrss_kb=12300`, `kernel.elf` `4,541` B).
  - `python3 FLOW-CODE/scripts/conformance.py` → **`FLOWCODE_CONFORMANCE=PASS`** (`68/68` examples, `GC_LARGE_256K` `maxrss_kb=13288`, `143/143` Supported, `221` total).
  - `python3 FLOW-CODE/scripts/fuzz_smoke.py` → **`FUZZ_SMOKE total=220 crashes=0 FUZZ_SMOKE=PASS`**.
  - Live QEMU Multiboot2+PVH (`MB2_PVH_W20=OK`) & QEMU+OVMF UEFI (`UEFI_OVMF_W20=OK`).

### 2026-12-22 — Wave 21: Full `FLOW_CONFINE_ABS=1` Filesystem Confinement & 6 Bare-Metal Intrinsics

- **Phase 5 Step 5.2 (`native_x64.flow`):** added shared `nasm`-verified `rt_path_confined(rdi=cstr)` (36 B, returns `-EACCES` on leading `'/'` when `.bss+304 != 0`) and wired it before syscalls across all 6 remaining `fs.*` helpers (`emit_rt_fs_stat_mode`, `emit_rt_fs_metadata`, `emit_rt_fs_remove`, `emit_rt_fs_rename` for both `dst` and `src`, `emit_rt_fs_create_dir_all`, and `emit_rt_fs_rmdir_rec` before `sys_lstat`). 3-stage fixed-point rebuild (`compiler_fc/flowc.flow` `1,613,437` B, `195` functions): **`1,045,989` B** byte-identical, SHA-256 `b1b6f34783041cfc7428928c6982782ef9017eec0fd4edb9c0c080e7100fc882`.
- **Security Test (`examples/security/confine_abs_all_test.flow`):** **`ALL_CONFINE_ABS_FS_CHECKS=PASS` (`27/27`)** — denied all absolute `exists`, `is_file`, `is_dir`, `metadata`, `read`, `write`, `read_dir`, `remove`, `rename` (src & dst), `mkdir`, and `rmdir` under `FLOW_CONFINE_ABS=1` with zero side effects; allowed absolute paths when unset or `=10`; allowed relative paths under `=1`.
- **Phase 7D.2 (`flow_freestanding.flow`):** added 6 `nasm`-verified bare-metal intrinsics (`cpu.cr0_read`, `cpu.cr0_write`, `cpu.cr4_write`, `cpu.sgdt`, `cpu.sidt`, `cpu.int3`). Rebuilt `FLOW-CODE/bin/flow_freestanding` (**`62,827` B**, SHA-256 `cdd016dab4b186bb97afaaabee8dbf44fb5f03445f8650a88d3115bf3654a1e0`); `examples/kernel/hw_intrinsics_test.flow`: `4,598` B ELF64, `502` B flat, `0` syscall bytes (`HW_INTRINSICS_W21=OK`), `objdump` verified. Total `bin/` = **`1,425,603` B**.
- **Final Verification Gates (ALL PASS):**
  - `env -i PATH=/usr/bin:/bin sh FLOW-CODE/scripts/verify.sh` → **`12/12` PASS** (SHA256SUMS `8/8`, W^X `8/8`, fixed-point `1,045,989` B byte-identical, Phase 1 `11/11`, Phase 2 `56/56`, Phase 3 `out=27`, GC `400k` `maxrss_kb=13852`, `kernel.elf` `4,541` B).
  - `python3 FLOW-CODE/scripts/conformance.py` → **`FLOWCODE_CONFORMANCE=PASS`** (`68/68` examples, `GC_LARGE_256K` `maxrss_kb=16280`, `143/143` Supported, `221` total).
  - `python3 FLOW-CODE/scripts/fuzz_smoke.py` → **`FUZZ_SMOKE total=220 crashes=0 FUZZ_SMOKE=PASS`**.
  - Live QEMU `7.2.22` Multiboot2+PVH `kcap_test.flow` (`6,032` B): `FloworkOS`, `IDT_OK`, `PMM_OK`, `PAGING_OK`, `SCHED_OK`, `KCAP_OK`, `KERNEL_L5_OK`.
  - Live QEMU+OVMF `2022.11` UEFI `uefi_hello.flow` (`1,024` B): printed `FloworkOS` on `COM1` and returned cleanly to BDS.

### 2026-12-22 — Wave 25: Batch B4a (`#004`, `#018`, `#034`, `#045`, `#046`, `#047` → `158/221 SUPPORTED`)
- **Compiler (`compiler_fc/main.flow` + `scripts/gen-flowc.py`):** added quote-safe preprocessor passes (`B4.1`–`B4.3`) and `dir_of_path` propagation with zero new `.flowc` opcodes and zero `native_x64.flow` edits. Replaced `option.some`/`option.none` constructors inside `b4_try_eval_int`/`b4_try_eval_str` with `list<string>` (0/1 elements) for Slice 4 self-hosting compatibility. Guarded piped `<buf> -> fmt.format "<tmpl>"` so LHS must be a valid identifier and RHS must start with a quote; ensured `fmt.format` updates target buffer in place when no trailing pipe is given.
- **Self-Hosting Fixed Point:** `gen-flowc.py` emitted `1,828,297` B (`217` compiler functions). 3-stage native rebuild (`stage1 = stage2 = stage3`): **`1,168,631` B** byte-identical, SHA-256 `07c23eea0a3c96c966253c1da8f433809f946a0ac288b48fd327de76bea13ee8`. Total `bin/` = **`1,548,245` B**.
- **Feature Tests (`examples/phase2/60-batch4a-comptime-fmt.flow` + `b4a_banner.txt`):**
  - Positive runs (default `env=dev` and `FLOW_BUILD_TAG=w25`) printed exact output including `total=20`, `ratio=1.5`, `enabled=true`, `full=FC-B4A`, `joined=[FC-B4A]`, `banner=FlowCode B4a price=$100`, `sum_ids=23`, `desc=FC-B4A#10:FC`, `rid=10`, `fmt_buf=A=000a;B=FC-B4A`, `fmt_buf2=A=000a;B=FC-B4A;C=0014`, `wrote=14`, `read=[FC-B4A]:0014`, `BATCH4A_OK`.
  - Bytecode folding check confirmed `FC-B4A`, `[FC-B4A]`, and `price=$100` present with zero `comptime.concat` / `comptime.include_str` markers.
  - Negative tests: **`12/12` rejected** (`cyclic_alias`, `cyclic_const`, `div_zero`, `overflow`, `mutate_set`, `mutate_arrow`, `mutate_take`, `include_traversal`, `include_abs`, `env_forbidden`, `env_missing`, `fmt_bad_spec`).
- **Benchmarks (`sh FLOW-CODE/scripts/bench.sh`):** `int_sum` `5.95 ms` / `4,501` B / `19.06 ms`, `mix_loop` `6.48 ms` / `4,612` B / `26.93 ms`, `str_churn` `8.12 ms` / `4,778` B / `78.27 ms`, `struct_scan` `7.99 ms` / `4,748` B / `51.20 ms`, `list_build` `9.02 ms` / `5,317` B / `17.93 ms`.
- **Verification Gates:**
  - `env -i PATH=/usr/bin:/bin sh FLOW-CODE/scripts/verify.sh` → **`12/12` PASS** (Phase 1 `11/11`, Phase 2 `59/59`, Phase 3 `out=27`, GC `400k` `maxrss_kb=14248`, `kernel.elf` `4,541` B).
  - `python3 FLOW-CODE/scripts/fuzz_smoke.py` → **`FUZZ_SMOKE total=220 crashes=0 FUZZ_SMOKE=PASS`**.

### 2026-12-22 — Wave 32: `#213` C ABI Primitive Scalar Types & Self-Hosted WASM Bitwise / Linear-Memory Heap (`179/221 SUPPORTED`)

- **Compiler (`compiler_fc/main.flow`):** extended `@c_abi_type_width` and `@c_abi_type_align` with 17 Linux `x86_64` LP64 C ABI scalar types (`c_char`, `c_schar`, `c_uchar`, `c_bool`, `c_short`, `c_ushort`, `c_int`, `c_uint`, `c_float`, `c_long`, `c_ulong`, `c_longlong`, `c_ulonglong`, `c_size_t`, `c_ssize_t`, `c_double`, `c_void_ptr`) for `mem.size_of`, `mem.align_of`, fixed arrays, and `#[repr(C)]` structs.
- **Self-Hosting Fixed Point:** `gen-flowc.py` emitted `2,094,467` B (`231` compiler functions). 3-stage native rebuild (`stage1 = stage2 = stage3`): **`1,295,586` B** byte-identical, SHA-256 `d0e3c1964b0bafe5ef5059bb746b788be916e8605ec5aad8f2c76c70134e67e6`.
- **Self-Hosted WASM (`compiler_fc/flow_wasm.flow` → `bin/flow_wasm`):** rebuilt `40,973` B (SHA-256 `31a01cf994599a6daccf4a1d99055a893cee34b262e7e9e77d743b40225e4480`) adding bitwise `i64` ops (`&`/`band`, `bor`, `^`/`bxor`, `<<`/`shl`, `>>`/`shr`), mutable WASM global Section 6 heap pointer (`32768`), and bounds-checked `wasm_mem.alloc`/`store_i64`/`load_i64` trapping via `unreachable` when exceeding 64 KiB page 0. Total `bin/` = **`1,730,461` B**.
- **Wave 32 Checks:**
  - `examples/phase2/67-wave32-c-abi-scalars.flow` (`4,078` B) → **`WAVE32_OK`**, GCC `-std=c11 -Wall -Werror` LP64 parity `56,8,0,2,4,8,16,24,32,40,48,20`, negative tests **`4/4`** rejected.
  - `examples/wasm_selfhosted/mem_bitwise.flow` (`321` B) via `node v22.24.0` → `rc=0`, `["8","14","6","48","16","1110","WASM_W32_OK"]`; `mem_oob.flow` → WebAssembly `unreachable` trap.
  - `slint-viewer 1.19.1 --edition 1.19 --check examples/phase4/task_counter/ui/app.slint` → **`SLINT_CHECK=OK`**.
- **Mandatory Gates (ALL PASS):**
  - `env -i PATH=/usr/bin:/bin sh FLOW-CODE/scripts/verify.sh` → **`12/12` PASS** (Phase 1 `11/11`, Phase 2 `66/66`, Phase 3 `out=27`, GC `400k` `maxrss_kb=12664`, W^X `9/9`, SHA256SUMS `9/9`).
  - `python3 FLOW-CODE/scripts/conformance.py` → **`FLOWCODE_CONFORMANCE=PASS`** (`78/78` examples, `GC_LARGE_256K` `maxrss_kb=16116`, `WAVE32=OK ex67=OK neg=4/4`, `WASM_SELFHOSTED=OK hello_bytes=291 cap_bytes=171 node_exec=True`, `SUPPORTED_179_CONFORMANCE=OK covered=179/179`, `total=221 supported=179 partial=0 deferred=42`).
  - `python3 FLOW-CODE/scripts/fuzz_smoke.py` → **`FUZZ_SMOKE total=220 crashes=0 FUZZ_SMOKE=PASS`**.
  - `./FLOW-CODE/bin/flow fmt FLOW-CODE/examples/phase1/01-hello.flow --check` → `ok`; `./FLOW-CODE/bin/flow test FLOW-CODE/examples/phase1/01-hello.flow --json` → `passed=1 failed=0`.
- **Untested / Host Limits:** `qemu-system-x86_64`, `rustc`/`cargo` (`task_counter_host`), `cmake`/`liboqs`, `valgrind`, and `AFL++` QEMU mode are not installed in this non-root container (no `sudo`). Live QEMU Multiboot2/OVMF boot, `flpk_crypto` PQC tests, and AFL++ CI remain pending/untested here.

### 2026-12-22 — Wave 33: `#211` Safe C Strings, `#220` Custom Fatal Prefix, & Self-Hosted WASM IEEE-754 `f64` (`181/221 SUPPORTED`)
- **Compiler (`compiler_fc/main.flow`, `compiler_fc/native_x64.flow`):**
  - Registered `cstr` stdlib module (`cstr.from_string`, `cstr.validate`, `cstr.len`) backed by `nasm 2.16.01`-verified conditional `rt_cstr_blob` (`424` B, `rt_live` IDs `156–158`, `Ok=1`/`Err=0` ABI tags).
  - Updated `emit_rt_debug_fail` (`161` B) to read optional `str_desc` pointer from free `.bss+312` slot (defaulting to `"runtime error: "`) and added `debug.set_fatal_prefix` (`rt_set_fatal_prefix`, `16` B, ID `155`).
- **Self-Hosting Fixed Point:** `gen-flowc.py` emitted `2,102,096` B (`231` compiler functions). 3-stage native rebuild (`stage2 = stage3`): **`1,304,839` B** byte-identical, SHA-256 `3f8238db8cada7042b16a6b4069865593ec90cee1f72135b2bd241609be04287`.
- **Self-Hosted WASM (`compiler_fc/flow_wasm.flow` → `bin/flow_wasm`):** rebuilt `43,862` B (SHA-256 `f7b4e5b23b825e98103d6672578f55dd883ea2edb78330bc4cc2ec359f6babcf`) adding bit-boxed IEEE-754 `f64` intrinsics (`wasm_f64.from_int`/`to_int`/`add`/`sub`/`mul`/`div`/`eq`/`lt`/`gt`/`print`) and `env.print_f64` import (index `3`, reusing type `0`) with `DataView` decoding in `examples/wasm_selfhosted/run.mjs`. Total `bin/` = **`1,742,603` B**.
- **Wave 33 Checks:**
  - `examples/phase2/68-wave33-cstr-fatal.flow` → **`WAVE33_OK`** (`rc=0`), `--fatal` → `CUSTOM_FATAL: boom\n` (`rc=1`), default fail → `runtime error: oops\n` (`rc=1`), binary `fs.read` interior NUL rejection → `INTERIOR_NUL_OK`.
  - `examples/wasm_selfhosted/f64_ops.flow` (`302` B) in `node v22.24.0` → `["3.5","10.5","8.5","7","8","1","1","1","WASM_W33_F64_OK"]`.
- **Mandatory Gates (ALL PASS):**
  - `env -i PATH=/usr/bin:/bin sh FLOW-CODE/scripts/verify.sh` → **`12/12` PASS** (Phase 1 `11/11`, Phase 2 `67/67`, Phase 3 `out=27`, GC `400k` `maxrss_kb=12848`, fixed-point `1,304,839` B, W^X `9/9`, SHA256SUMS `9/9`).
  - `python3 FLOW-CODE/scripts/conformance.py` → **`FLOWCODE_CONFORMANCE=PASS`** (`79/79` examples, `GC_LARGE_256K` `maxrss_kb=15136`, `WAVE33=OK ex68=OK custom_fatal=OK default_fatal=OK interior_nul=OK wasm_f64=OK`, `WASM_SELFHOSTED=OK hello_bytes=307 cap_bytes=187 node_exec=True`, `SUPPORTED_181_CONFORMANCE=OK covered=181/181`, `total=221 supported=181 partial=0 deferred=40`).
  - `python3 FLOW-CODE/scripts/fuzz_smoke.py` → **`FUZZ_SMOKE total=220 crashes=0 FUZZ_SMOKE=PASS`**.
  - `./FLOW-CODE/bin/flow fmt FLOW-CODE/examples/phase1/01-hello.flow --check` → `ok`; `./FLOW-CODE/bin/flow test FLOW-CODE/examples/phase1/01-hello.flow --json` → `passed=1 failed=0`.
- **Untested / Host Limits:** `qemu-system-x86_64`, `rustc`/`cargo` (`task_counter_host`), `cmake`/`liboqs`, `valgrind`, and `AFL++` QEMU mode are not installed in this non-root container (no `sudo`). Live QEMU Multiboot2/OVMF boot, `flpk_crypto` PQC tests, and AFL++ CI remain pending/untested here.

### 2026-12-22 — Wave 34 & Wave 35: `os_str` (`#212`), `atomic` (`#169`), `box` (`#157`), `mem.clone_*` (`#148`), `wasm_list.*`, & Capability-Gated `net.*` TCP/UDP Sockets (`#182–#184`) (`188/221 SUPPORTED`)
- **Compiler (`compiler_fc/main.flow`, `compiler_fc/native_x64.flow`):**
  - Wave 34: registered `os_str` (`os_str.exists` → `BIT_FS=1`), `atomic`, and `box` stdlib modules; emitted `nasm 2.16.01`-verified `rt_os_str_blob` (`1,019` B, IDs `159–164`: strict RFC 3629 UTF-8 validation + `SYS_lstat` confined by `FLOW_CONFINE_ABS=1`) and `rt_atomic_box_clone_blob` (`307` B, IDs `165–173`: `mfence`/`lfence`/`lock xadd`/`lock cmpxchg`, GC-managed `box` cells, deep-copy `mem.clone_str`/`mem.clone_list`; fixed `box.set` inline `push rsi` opcode `86`).
  - Wave 35: registered `net` stdlib module with `BIT_NET = 256` in `@cap_bit`; emitted `nasm 2.16.01`-verified `rt_net_blob` (`1,399` B, IDs `174–182`, `5` `rt_alloc` patches, `Ok=1`/`Err=0` ABI tags) issuing real Linux x86-64 syscalls (`socket`/`connect`/`sendto`/`recvfrom`/`bind`/`listen`/`getsockname`/`setsockopt`/`accept4`/`close`) on `127.0.0.1` with mandatory 2s `SO_RCVTIMEO`/`SO_SNDTIMEO` and `SOCK_CLOEXEC`.
- **Self-Hosting Fixed Point:** `gen-flowc.py` emitted `2,151,415` B (`241` compiler functions). 3-stage native rebuild (`stage1 = stage2 = stage3`): **`1,356,987` B** byte-identical, SHA-256 `39c29e3420ebf1de498a8a36cb365ee012dc6787aba3ec40e0922373d5b16ca0`.
- **Self-Hosted WASM (`compiler_fc/flow_wasm.flow` → `bin/flow_wasm`):** rebuilt `54,881` B (SHA-256 `3d32868b08a67229aed809c8fded7a3c06c5904c85bb65427ff99fd9aaf26c05`) adding bounds-checked dynamic linear-memory lists (`wasm_list.new`/`len`/`get`/`set`/`push` with 2× growth, 6 mutable globals in Section 6; fixed `i64.ge_s` opcode `87 → 89`). Total `bin/` = **`1,805,770` B**.
- **Wave 34 & 35 Checks:**
  - `examples/phase2/69-wave34-osstr-atomic-box-clone.flow` → **`WAVE34_OK`** (`rc=0`); real non-UTF-8 `0xFF 0xFE` filename `os_str.exists` unconfined `true` vs `FLOW_CONFINE_ABS=1` `false` (`cap_fs` bit `1`).
  - `examples/phase2/70-wave35-net-sockets.flow` → **`WAVE35_NET_OK`** (`rc=0`), `.flowc` header cap mask `264 = 256 | 8` (`BIT_NET | BIT_IO_SHOW`).
  - `examples/wasm_selfhosted/list_ops.flow` → `["1","2","3","4","10","30","99","WASM_W34_LIST_OK"]`; `list_oob.flow` → WebAssembly `unreachable` trap; `net.tcp_listen` in WASM → `rc=-101`, `capDenied="net.tcp_listen"`.
- **Mandatory Gates (ALL PASS):**
  - `env -i PATH=/usr/bin:/bin sh FLOW-CODE/scripts/verify.sh` → **`12/12` PASS** (Phase 1 `11/11`, Phase 2 `69/69`, Phase 3 `out=27`, GC `400k` `maxrss_kb=14236`, fixed-point `1,356,987` B, W^X `9/9`, SHA256SUMS `9/9`).
  - `python3 FLOW-CODE/scripts/conformance.py` → **`FLOWCODE_CONFORMANCE=PASS`** (`81/81` examples, `GC_LARGE_256K` `maxrss_kb=15668`, `WAVE34=OK`, `WAVE35=OK`, `WASM_SELFHOSTED=OK hello_bytes=332 cap_bytes=212 node_exec=True`, `SUPPORTED_188_CONFORMANCE=OK covered=188/188`, `total=221 supported=188 partial=0 deferred=33`).
  - `python3 FLOW-CODE/scripts/fuzz_smoke.py` → **`FUZZ_SMOKE total=220 crashes=0 FUZZ_SMOKE=PASS`**.
  - `./FLOW-CODE/bin/flow fmt FLOW-CODE/examples/phase1/01-hello.flow --check` → `ok`; `./FLOW-CODE/bin/flow test FLOW-CODE/examples/phase1/01-hello.flow --json` → `passed=1 failed=0`.
- **Untested / Host Limits:** `qemu-system-x86_64`, `rustc`/`cargo` (`task_counter_host`), `cmake`/`liboqs`, `valgrind`, and `AFL++` QEMU mode are not installed in this non-root container (no `sudo`). OS threads requiring thread-safe GC, borrow checker/lifetimes, raw unsafe memory, `async`/`await`, FFI call syntax, and `catch_fatal` remain honestly deferred.

