# FlowCode IP Shield & Anti-Clone Specification (v1.0 Execution Blueprint)

> **Status:** **COMPLETE (Core v1 + Waves 11–16 implemented & verified)** — Steps 10.1 (CLI + split-logic), 10.2 (zero-symbol stripping + full offline `symbolicate` with real `addr`+`size`), 10.3 (ARX string pool + zeroize), 10.4 (`SplitMix64` stub + user struct field permutation + `ConstInt` XOR masking with `rcx`/`r10`/`r11`/`rdx` scratch tie-breaks & load-order polymorphism + private intra-function basic-block reordering on unflattened native code), 10.5 (selective `@shield` micro-VM with shuffled opcodes + state-machine CFG flattening + seed-derived opaque predicates + ARX bytecode + batched Phase 9 fuel decrement), 10.6 (dual `LOAD R E` self-hash exit `97`), 10.7 (`.flowi` + `flow_pkg --interface-only`), and 10.8 (acceptance checks incl. `67/67` shielded example sweep) are all archived in [DONE.md](./DONE.md).  
> **Tracked in:** Completed milestones in [DONE.md](./DONE.md).  
> **Scope:** Protecting FlowCode release binaries and commercial libraries against automated AI-assisted decompilation, static renaming, string scraping, signature cloning, and unauthorized binary patching.

---

## 1. The Three Core FlowCode Pillars

| Pillar | Problem Solved | Status / Roadmap |
|---|---|---|
| **1. Personal Ergonomics & Ownership** | Reduces cognitive overhead across languages with a memorable syntax and user-controlled rules | Realized in FlowCode v1 core |
| **2. Anti-Freeze & DoS Resilience** | Prevents infinite loops, runaway allocations, and malicious inputs from freezing GUIs or exhausting host resources | Blueprint locked in **Phase 9** ([ROADMAP.md](./ROADMAP.md)) |
| **3. Selective IP Shield & Anti-Clone** | Raises the cost of reverse engineering, AI decompilation, renaming, and unauthorized cloning of shipped binaries | This blueprint (**Phase 10**) |

---

## 2. Honest Security Boundary

- **Physical limit (explicit non-claim):** any instruction executed on a CPU controlled by an end user can, in principle, be observed via debuggers, memory dumps, or syscall tracing. Client-side compilers cannot provide mathematical secrecy on hostile hardware.
- **Concrete protection target:** remove the low-effort leaks that make automated AI decompilation and cloning cheap (intact symbols, plaintext strings, predictable layouts, uniform binaries, raw `.flow` leaks) while keeping truly confidential logic behind a split-logic server boundary.
- **Explicit non-goals:** no aggressive anti-debug kernel tricks that trigger antivirus false positives or break OS compatibility. No mandatory heavy obfuscation on unannotated hot paths.

---

## 3. Locked v1 Implementation Decisions

Successor engineers and agents should **execute these defaults directly** without reopening design debate:

| Decision | Locked v1 Choice | Rationale |
|---|---|---|
| `--release` default | Lightweight zero-symbol stripping only (no VM/obfuscation overhead) | Keeps regular release builds tiny and fast (Phase 8 aligned) |
| `--shield` opt-in | Enables encrypted strings + polymorphism + `@shield` micro-VM + integrity checks + optional watermark | Full protection strictly when requested |
| Masking cipher (v1) | Keyed 32-bit ARX stream cipher (4 rounds `add / rotl / xor` per block, seeded via `FNV-1a64(build_seed \|\| entry_id)`) | Dependency-free, tiny in `native_x64.flow`, eliminates trivial plaintext/1-byte XOR recovery *(anti-clone obfuscation only — **never** substitute for 256-bit cryptographic encryption such as ChaCha20-Poly1305 / AES-256-GCM)* |
| Seed determinism | `--shield-seed <u64>` produces byte-identical output; `--shield-seed auto` generates a fresh seed per build | Preserves CI reproducibility while supporting unique per-customer builds |
| Tamper failure response | Immediate `sys_exit_group(97)` with **zero stderr text** | Fail-closed without giving patchers a string clue to locate the check |
| Offline symbol map | Deterministic JSON written **only** to `--symbol-map <path>` (never embedded in binary or `.flowpkg`) | Keeps private `flow_debug` crash symbolication working without leaking names |
| `@shield` micro-VM scope | Strictly opt-in per function (typically `< 5%` of code); unannotated code compiles to native x86-64 | Preserves Phase 8 throughput and startup speed |
| Scratch buffer cleanup | Explicit non-elidable zero-fill loop on decrypted stack/arena string slots right after consumption | Prevents dead-store elimination from leaving plaintext strings in RAM |

---

## 4. Exact Compiler & Repository Mapping

| Component | Repository File | Anchor / Entry Point | Responsibility in Phase 10 |
|---|---|---|---|
| Unified CLI driver | `compiler_fc/flow.flow` | `@run_passthrough`, `@main` | Pass `--release`, `--shield`, `--shield-seed`, `--shield-watermark`, `--symbol-map`, `--emit-interface` to `flowc` |
| Frontend & bytecode | `compiler_fc/main.flow` | `@compile_source` (L1349), `@fnv1a64` (L60), `@main` (L6523) | Parse `@shield`, `@no_shield`, `@server_only`, `@client_only`; enforce split-logic boundary errors; emit `.flowi` interface stub; flag `@shield` functions in `.flowc` metadata |
| Native x86-64 emitter | `compiler_fc/native_x64.flow` | `@compile_flowc_to_elf64_with_source` (L10263), `@main` (L17059) | Strip symbols; emit ARX encrypted string pool + scratch zeroize; polymorphic layout/reg/block permutation; `@shield` shuffled micro-VM emitter + dispatch loop; `LOAD R E` self-hash checks; watermark encoder |
| Merged compiler rebuild | `scripts/gen-flowc.py` | Regenerates `compiler_fc/flowc.flow` | Run after any edit to `main.flow` or `native_x64.flow`, then execute fixed-point double rebuild |
| Package distribution | `compiler_fc/flow_pkg.flow` | `pack` / `verify` commands | Support `--interface-only` bundle mode (`.flowi` + shielded binary, zero `.flow` sources) |
| Private symbolication | `compiler_fc/flow_debug.flow` | `info` / `disasm` / `debug` | Accept optional `--symbol-map <file.symmap>` to resolve stripped addresses privately |

---

## 5. Step-by-Step Implementation Sequence

Execute in this exact order so every step stays independently testable and keeps `verify.sh` green:

1. **Step 10.1 — CLI flags & split-logic annotations (`main.flow`, `flow.flow`):**
   - Parse `--release`, `--shield`, `--shield-seed <u64|auto>`, `--shield-watermark <str>`, `--symbol-map <path>`, `--emit-interface <out.flowi>`.
   - Parse `@shield`, `@no_shield`, `@server_only`, `@client_only`.
   - Fail compilation with a clear diagnostic if a `@server_only` module/function is reachable from a `@client_only` build.
2. **Step 10.2 — Zero-symbol stripping & offline `--symbol-map` (`native_x64.flow`, `flow_debug.flow`):**
   - Under `--release` or `--shield`, omit user function/struct/source-path names and line tables from the emitted ELF64 binary.
   - When `--symbol-map <path>` is passed, write `{"version":1,"seed":"0x...","watermark":"...","functions":[{"id":0,"addr":"0x...","name":"..."}],"structs":[...]}`.
   - Teach `flow_debug` to accept `--symbol-map <path>` to restore private names offline.
3. **Step 10.3 — ARX encrypted string pool + zeroize (`native_x64.flow`):**
   - Under `--shield`, encrypt string literals into a single blob indexed by opaque `u32` ID using the locked 4-round 32-bit ARX stream cipher keyed by `FNV-1a64(build_seed || entry_id)`.
   - Emit helper `_rt_str_dec(id)` that decrypts into a temporary stack/arena buffer, returns the slice for immediate use, and invokes `_rt_mem_zero(ptr, len)` afterward.
4. **Step 10.4 — Per-build polymorphic codegen (`native_x64.flow`):**
   - Add a deterministic PRNG (`SplitMix64`) seeded by `--shield-seed` (or OS entropy for `auto`).
   - Permute: (a) internal non-FFI struct field offsets, (b) non-public basic-block order, (c) scratch register tie-break order, (d) lightweight MBA constant splitting for integer literals inside marked blocks (`a + b` / `xor` identities).
   - Never reorder `@packed` or FFI-exported structs.
5. **Step 10.5 — Selective `@shield` micro-VM + CFG flattening (`main.flow`, `native_x64.flow`):**
   - Mark `@shield` function IDs in `.flowc` metadata.
   - Emit a tiny stack-based bytecode interpreter (`_rt_shield_vm`) **only if at least one `@shield` function exists** (zero binary bloat otherwise).
   - Base logical opcodes (`OP_CONST`, `OP_LOAD`, `OP_STORE`, `OP_ADD`, `OP_SUB`, `OP_MUL`, `OP_DIV`, `OP_MOD`, `OP_EQ`, `OP_LT`, `OP_AND`, `OP_OR`, `OP_NOT`, `OP_JMP`, `OP_JMP_IF_FALSE`, `OP_CALL_NATIVE`, `OP_RET`, `OP_TRAP`) are **Fisher-Yates shuffled** per `build_seed` into byte IDs `0x00..0xFF` and masked with the ARX keystream.
   - Optional Phase 9 hook: decrement the task fuel counter every `1024` VM dispatches; yield/abort identically to native back-edge fuel checks.
   - Optional CFG flattening: transform linear branches inside `@shield` functions into a single state-variable dispatch loop with one seed-derived opaque predicate per block.
6. **Step 10.6 — Distributed `LOAD R E` integrity checks & invisible watermark (`native_x64.flow`):**
   - Record immutable `LOAD R E` segment range `(text_start, text_len)` and insert 2–4 scattered FNV-1a64 self-hash checkpoints (outside the stored hash table slots). On mismatch, call `sys_exit_group(97)` with zero output.
   - When `--shield-watermark <id>` is provided, encode `FNV-1a64(id)` into semantically neutral instruction encodings / dead-branch ordering choices and record the mapping in `--symbol-map`.
7. **Step 10.7 — Interface-only `.flowpkg` packaging (`main.flow`, `flow_pkg.flow`):**
   - Emit `.flowi` files containing only public `@fn` signatures, public `#Struct` / enum declarations, and doc comments (no bodies, no private helpers).
   - Support `flow pkg pack --interface-only` bundling `.flowi` + shielded binary without copying raw `.flow` sources.

---

## 6. CLI Contract

```sh
# Fast development build (no shielding overhead)
flow build app.flow -o app

# Lightweight stripped release build
flow build app.flow -o app --release

# Reproducible shielded build (CI / regression testing)
flow build app.flow -o app --release --shield --shield-seed 0x9f3a7c12d84e102b

# Unique customer build with offline symbol map & clone watermark
flow build app.flow -o app --release --shield --shield-seed auto \
  --shield-watermark "dist-0042" \
  --symbol-map /secure/app.symmap

# Export typed public API stub only (no private source shipped)
flow build lib.flow --emit-interface lib.flowi

# Inspect private crash trace offline using symbol map
flow debug info /secure/app.flowc --symbol-map /secure/app.symmap
```

---

## 7. Mandatory Acceptance Verification

Before closing any Phase 10 item in [ROADMAP.md](./ROADMAP.md):

1. Rebuild compiler cleanly via `python3 scripts/gen-flowc.py` + double fixed-point rebuild (`cmp /tmp/flowc_new1 /tmp/flowc_new2`).
2. `env -i PATH=/usr/bin:/bin sh scripts/verify.sh` → `12/12` PASS (including strict W^X ELF64 checks: zero `RWE` segments, zero dynamic section).
3. `python3 scripts/conformance.py` → `FLOWCODE_CONFORMANCE=PASS`.
4. **String leak check:** `strings /tmp/app_shielded | grep -F "SECRET_FIXTURE_STRING"` returns **0 matches**.
5. **Symbol leak check:** `readelf -s /tmp/app_shielded` contains **0 user function or struct names**.
6. **Equivalence check:** unshielded, seed A, and seed B produce byte-identical stdout/stderr and exit codes.
7. **Polymorphism check:** `cmp` confirms seed A and seed B differ structurally.
8. **Reproducibility check:** two builds with identical `--shield-seed` produce identical `sha256sum`.
9. **Tamper check:** flipping 1 byte inside `LOAD R E` yields exit code **`97`** with zero stderr output.
10. **Overhead log:** record unshielded vs `--release` vs `--shield` binary size, startup, and throughput median/mean in [TEST_RESULTS.md](./TEST_RESULTS.md).

---

## Related Documents

- [ROADMAP.md](./ROADMAP.md) — Open Phase 8, Phase 9, and Phase 10 execution checklists
- [THREAT_MODEL_V1.md](./THREAT_MODEL_V1.md) — Current security scope and operational limits
- [NATIVE_ABI_V1.md](./NATIVE_ABI_V1.md) — Linux `x86_64` ELF64 W^X ABI and segment layout
- [RUNTIME_ABI_V1.md](./RUNTIME_ABI_V1.md) — Existing `.flowc` bytecode format foundations
