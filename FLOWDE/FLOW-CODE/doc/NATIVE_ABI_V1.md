# FlowCode Native x86-64 ABI v1 (`NATIVE_ABI_V1`)

This document specifies the internal Linux x86-64 ELF64 ABI emitted by FlowCode's self-hosted compiler (`compiler_fc/native_x64.flow` and `compiler_fc/flowc.flow`), without requiring an external linker or libc.

## Status

- **Target:** `x86_64-unknown-linux-gnu` (Linux ELF64, `ET_EXEC`, `EM_X86_64`, no dynamic linker).
- **W^X segment layout:**
  - `PT_LOAD #1` (`PF_R | PF_X`, `p_offset = 0`, `p_vaddr = 0x40_0000`, `p_align = 0x1000`): ELF header (64 B) + 2 program headers (112 B) + machine code + read-only string data & descriptors. Never writable.
  - `PT_LOAD #2` (`PF_R | PF_W`, `p_offset = 0`, `p_vaddr = page_align_up(0x40_0000 + rx_size)`, `p_filesz = 0`, `p_memsz = 32`, `p_align = 0x1000`): zero-initialized `.bss` holding `[cur_ptr: u64, end_ptr: u64, init_argc: u64, init_argv: u64]`. Never executable.
- **Security boundary:** Native executables run directly with the invoking OS user's permissions. They do **not** run inside the FlowCode VM and do **not** enforce `MAX_EXECUTION_STEPS`, `MAX_CALL_DEPTH`, `MAX_VALUE_MEMORY_BYTES`, or project-root path confinement. `fs.write`/`fs.write_bytes` pass Linux `O_NOFOLLOW` to refuse writing through leaf symlinks. Overflow, division-by-zero, and unwrap-on-`None`/`Err` traps write to `stderr` (`fd = 2`) and exit with status `1`. Do not run native binaries built from untrusted source without OS-level isolation.

## Calling Convention (Internal)

- All FlowCode values occupy a single **64-bit word** (8 bytes) in registers (`rax`), local stack slots (`[rbp - (slot + 1) * 8]`), and heap fields.
- Arguments are evaluated left-to-right and pushed onto the stack (8 bytes each).
- Callee reads parameter `i` (0-indexed) at `[rbp + 16 + (param_count - 1 - i) * 8]`.
- Caller removes `param_count * 8` bytes from `rsp` after `call`.
- Return value is placed in `rax` (`unit` returns `0`).
- Runtime helpers (`_rt_*`) receive arguments in System V integer registers (`rdi`, `rsi`, `rdx`, `rcx`) and return in `rax`. Helpers that call `_rt_alloc` or syscalls spill live values to their stack frame.

## Value Layout (8-byte Uniform Word)

| FlowCode Type | 64-bit Word Representation | Storage |
|---|---|---|
| `unit` | `0` | Immediate |
| `bool` | `0` (`false`) or `1` (`true`) | Immediate |
| `int` | Signed two's-complement `i64` | Immediate |
| `string` | Pointer to immutable 16-byte descriptor `{ ptr: u64, len: u64 }` | Literal descriptors & bytes in RX rodata; dynamic strings in RW arena; `sys.args` descriptors point directly into OS `argv` bytes |
| `list<T>` | Pointer to immutable 16-byte header `{ data_ptr: u64, len: u64 }` (`data_ptr` holds `len * 8` bytes; preceded by `[cap: u64, filled_len: u64]` at `[data_ptr - 16, data_ptr - 8]` when non-empty for O(1)-amortized immutable `add`) | RW arena |
| `map<string, T>` | Pointer to immutable 16-byte header `{ entries_ptr: u64, len: u64 }` (`entries_ptr` holds `len * 16` bytes of UTF-8 sorted `[key_desc: u64, val: u64]` pairs; copy-on-write on `put`) | RW arena |
| `Option<T>` | Pointer to 16-byte record `{ tag: u64 (0=None, 1=Some), payload: u64 }` | RW arena |
| `Result<T, E>` | Pointer to 16-byte record `{ tag: u64 (0=Err, 1=Ok), payload: u64 }` | RW arena |
| `#Struct` | Pointer to `field_count * 8` bytes (`field_id.0 * 8` byte offset per field; min 8 B) | RW arena |
| `#Enum` | Pointer to `(1 + payload_count) * 8` bytes (`[0] = variant_idx: u64`, `[8 + i*8] = payload[i]`) | RW arena |

## Memory Management (Batch 1–4)

- `_rt_alloc(rdi = size_bytes) -> rax = ptr`:
  - Rounds `size_bytes` up to an 8-byte multiple (minimum 8 bytes).
  - Fast path bumps `cur_ptr` inside the `.bss` arena pair `[cur_ptr, end_ptr]`.
  - Slow path calls Linux `sys_mmap(NULL, max(aligned_size, 1 MiB), PROT_READ|PROT_WRITE (3), MAP_PRIVATE|MAP_ANONYMOUS (0x22), -1, 0)` (syscall `9`). On negative return, prints `runtime error: out of memory\n` to `stderr` and exits `1`.
- Immutable `list<T>` append (`_rt_list_add`): uses a 2-word `[cap, filled_len]` prefix right before `data_ptr`. When `len == filled_len && len < cap`, writes into the unused tail slot and increments `filled_len` in O(1) without copying; otherwise allocates `max(8, len * 2)` capacity and copies, keeping branching and `remove_last` snapshots strictly immutable.
  - FlowCode's native runtime (`compiler_fc/native_x64.flow` / `compiler_fc/flowc.flow`) uses a **conservative mark-sweep GC** (`@emit_rt_gc_alloc`, `1,609` B) with a 256-byte `.bss` (`cur_ptr`, `end_ptr`, `init_argc`, `init_argv`, `stack_top`, `alloc_head`, `gc_bytes`, `gc_threshold`, `min_addr`, `max_addr`, `12` segregated `free_buckets` at `+80..+175`, stats at `+176..+199`), 16-byte block headers `[next_alloc, meta]` (`MARK=1`, `LARGE=2`, `FREE=4`, 16-byte aligned size), iterative heapsort + `O(log N)` binary-search interior-pointer lookup, non-recursive mark stack, bucket-refill `gc_bytes` accounting, and immediate `sys_munmap` for dead large blocks (`> 4096` B). Verified flat RSS across small (`400k` churn: `12,780` KiB) and large (`256 KiB` churn: `12,368` KiB) workloads.

## Supported Linux Syscalls (Batch 1–4)

| Syscall | Number (`rax`) | Used By |
|---|---:|---|
| `sys_read` | `0` | `fs.read` (starts at 64 KiB buffer, doubles automatically on larger files) |
| `sys_write` | `1` | `io.show`, `io.write`, `io.show_error`, `fs.write`, `fs.write_bytes`, `debug.fail`, runtime traps |
| `sys_close` | `3` | `fs.read`, `fs.write`, `fs.write_bytes` |
| `sys_mmap` | `9` | `_rt_alloc` arena slab allocation |
| `sys_openat` | `257` | `fs.read` (`O_RDONLY`), `fs.write`/`fs.write_bytes` (`O_WRONLY \| O_CREAT \| O_TRUNC \| O_NOFOLLOW`, mode `0644`) |
| `sys_exit` | `60` | `_start` exit `0`, `debug.fail` & runtime traps exit `1` |

`_rt_sys_args` and `_rt_fs_*` helpers are emitted only when `module.capabilities.cli_args` / `filesystem` are enabled. Optional Batch 3–4 helpers (`map_*`, `list_extend`, `list_contains_*`, `list_flatten`, `int_to_str`, `str_to_int`, `text_*`, `str_remove*`, `debug_fail`) are emitted only when `UsedHelpers::scan` finds them in the IR module, keeping pure integer binaries compact (`sum(1..=50000)` is `2,328` bytes).

## Supported Language & Stdlib Subset (Batch 1–4)

- Types: `unit`, `int`, `bool`, `string`, `list<T>`, `map<string, T>`, `Option<T>`, `Result<T, E>`, user `#Struct`, user `#Enum` (unit & positional payload variants, including recursive enums).
- Control flow: `if`/`no`, `loop while`, `loop <count>`, `loop each` (over `list<T>`), `stop`, `next`, `match` (exhaustive `#Enum`), recursive direct user calls, lazy `| fallback`.
- Expressions & operators: checked `+`, `-`, `*`, `/`, `%`, unary `-`, `!`, short-circuit `&&`/`||`, integer comparisons, `string ==` / `!=`, `FormatString` (`$id` for `string`/`int`/`bool`), list & map literals.
- Stdlib:
  - I/O & debug: `io.show` (`string`/`int`/`bool`), `io.write` (`string`), `io.show_error` (`string`), `debug.fail`.
  - Text: `text.byte_length`, `text.is_empty`, `text.append`, `text.starts_with`, `text.ends_with`, `text.contains`, `text.find`, `text.trim` (ASCII whitespace `\t\n\x0B\x0C\r` and space), `text.bytes`, `text.split` (UTF-8 scalar split on empty delimiter), `text.replace`, `text.remove` (UTF-8 scalar index, returns `Result<string, #BoundsError>`), `text.remove_last` (UTF-8 scalar truncate).
  - Collections: `collections.count` (`list`/`map`), `add` (O(1)-amortized immutable), `at`, `last`, `remove_last`, `extend`, `flatten` (two-pass exact allocation), `contains` (`int`/`bool`/`unit`/`string`), `clear` (`list`/`map`), `map_new`, `put`, `get`, `get_or`, `contains_key`.
  - Option/Result & convert: `option.unwrap`/`is_some`/`is_none`, `result.unwrap`/`is_ok`/`is_err`, `convert.to_str` (`string`/`int`/`bool`), `convert.to_int` (strict signed `i64`, matches `i64::from_str` edge cases).
  - System & math: `sys.args`, `fs.read`, `fs.read_bytes` (returns `Result<list<int>, #IoError>`), `fs.write`, `fs.write_bytes`, `math.wrapping_mul`, `math.bit_xor`, `math.bit_and`, `math.shr_u` (shift clamped `0..=63`).
- Explicit rejections: `float`, `Set`, `PriorityQueue`, `sys.run`, `stdin`, `sys.now`/`wait`, `collections.contains` on non-scalar/non-string element types, `Option`/`Result`/list callbacks, and struct/enum equality return `NativeError::unsupported`.
- Self-hosted compiler milestone: `compiler_fc/main.flow` compiles directly into a standalone W^X ELF64 binary that compiles `examples/phase1/11-task-summary.flow` deterministically, emits `FLWC v2` (`fmt_ver = 2` + `enums` table + opcodes `39`/`40`/`41`) for `#Enum`/`match` programs (`examples/phase3/01-enum-match.flow`, output `27`), and self-compiles to a byte-identical fixed point.
- Pure-FlowCode ELF64 emitter: `compiler_fc/native_x64.flow` reads `.flowc` v1/v2 artifacts via `fs.read_bytes`, validates magic/version/ABI/FNV-1a checksum, and directly emits two-segment W^X Linux x86-64 ELF64 executables without external linkers, libc, or a VM.
  - **Slice 1:** `unit`/`int`/`bool`/`string` literals & equality, checked integer arithmetic, branches, nested `loop count` (`stop`/`next`), recursive user calls, `io.show`/`write`/`show_error`, `text.byte_length`/`is_empty`, `math.wrapping_mul`/`bit_xor`/`bit_and`/`shr_u`, `debug.fail`, and runtime div-by-zero/overflow traps.
  - **Slice 2:** arena/GC allocation (`rt_alloc` + `rt_oom`/`rt_unwrap_fail`), 3-qword (`24`-byte) loop stack slots, `#Struct` constructor & `GetField`, `MakeList` + O(1)-amortized immutable `collections.add` (`[cap, filled_len]` prefix) + `count`/`at`/`last`/`remove_last`/`clear`, `loop each` (`LoopEachInit`/`LoopEachNext` with `stop`/`next`), `Option`/`Result` (`IsSuccess`/`IsOk`/`UnwrapSuccess`/`UnwrapError`/`WrapSome`/`WrapOk`/`WrapErr`/`MakeNone`/`Propagate`/`BindError`, `option`/`result` `unwrap`/`is_some`/`is_none`/`is_ok`/`is_err`, lazy `| fallback` with forward-jump type merging), `FormatString` (string-table descriptors + static `"true"`/`"false"`/`""` descriptors), `text.append`, and `convert.to_str` (`int`/`bool`/`string`).
  - **Slice 3–4:** `MakeMap` (`tag == 6`), `collections.{map_new,put,get,get_or,contains_key,extend,flatten,contains}`, `text.{starts_with,ends_with,contains,find,trim,bytes,split,replace,remove_last,remove}`, `convert.to_int`, `_start` `argc`/`argv` capture (`.bss+16`/`+24`), `sys.args`, `fs.{read,read_bytes,write,write_bytes}` (`O_NOFOLLOW`), packed `list<int>` `O(P log P + N)` patcher (bottom-up stable merge sort + dedup + linear merge), and dual-side string equality (`lbase == 3 or rbase == 3`) for untyped `.flowc` parameters.
  - **`#Enum`/`match`, struct & enum payload types:** `MakeEnum` (tag `39`), `GetEnumTag` (tag `40`), `GetEnumField` (tag `41`), and `CallTarget::EnumCtor` (tag `3`) using heap layout `[tag: i64, field0: i64, ...]` (`examples/phase3/01-enum-match.flow` = `9,145` B end-to-end from `.flow` via `flowc_native` → `.flowc v2` → `flow_emit_x64`, output `27`); `st_field_tys` propagates `(struct_id, field_id)` types from `StructCtor` into `GetField`, and `en_field_tys` + `en_slot_eid` + match `(eid, vidx)` tracking propagates enum payload types (`string`/`bool`/`int`) in single-pass order without altering `.flowc` v2 wire format.
  - **Frontend hardening & Phase 2 stdlib (verified 2026-12-20):** `compiler_fc/main.flow` enforces match exhaustiveness and rejects duplicate arms, fixes `MatchBlock` (`fk == 8`) close sites (no stray `EndLoop`), supports recursive local multi-module loading with `use ... as ...` alias rewriting (`examples/phase2/50-module-import-alias/main.flow` → `1764`), and parses standalone `stdmod.mem <arg...>` calls (e.g. `io.show s` inside `match` arms). `compiler_fc/native_x64.flow` adds `sys.target_os`, `io.flush`, `io.show` for `list<T>`, `text.clear`, `debug.{assert,todo,unimplemented,unreachable}`, `math.{wrapping_add,wrapping_sub,wrapping_div,saturating_add,saturating_sub,saturating_mul,saturating_div,checked_add,checked_sub,checked_mul,checked_div,clamp,pow}`, and `collections.{list_new,reverse,take,skip,find,index_of,sum,product,min,max,any,all,drop,keys,values}`.
  - **Two-pass type inference, callback opcodes `32..=37`, & `fs` path/stat (`sys_stat`) (verified 2026-12-20):**
    - Pre-pass runs **2 rounds** populating `en_field_tys`, `fn_ret_tys`, and `fn_param_tys` across `Call` (`oa == 0`) and callback opcodes `32..=37` (initializing both `p_lt` and `local_ty` from `fn_param_tys` so helpers defined before constructors and callback callees know exact `string`/`bool`/`int`/`list`/`Option`/`Result` types without `.flowc` changes).
    - Opcodes **`32` (`FallbackCall`), `33` (`OptionResultCall`: `Map` on list/Option/Result, `MapError`, `AndThen`), `34` (`FilterCall`), `35` (`FilterMapCall`), `36` (`ForEachCall`), and `37` (`FoldCall`)** execute using re-entrant arena state blocks pushed at `[rsp]` across every callback `call` + `add rsp, N*8` (`FallbackCall` shares the `Call` ABI since `JumpIfTrue` branches over it to `UnwrapSuccess`).
    - Added Linux **`sys_stat` (`4`)** helper `_rt_fs_stat_mode` (`st_mode` offset `24`, `-ENOENT`/`-ENOTDIR` → `Ok(false)`), `_rt_path_join`, and `_rt_path_part` (`parent`/`file_name`/`extension`), backing `fs.{exists,is_file,is_dir,join,parent,file_name,extension}`. Note: standalone binaries resolve relative paths against process `cwd`, whereas `flowcode run` sandboxes relative paths to `self.root` (the script directory).
    - Historical native conformance sweep: **11/11 Phase 1 exact** and **49/49 Phase 2** (including `50-module-import-alias/main.flow`). For the current full suite and supported-feature count, see [TEST_RESULTS.md](./TEST_RESULTS.md).
  - **Phase 2 completion — IEEE-754 SSE2 `float`, UTF-8 `char`/`text`, `fs.metadata`, `debug.format`, & struct ordering/sets/`Display`:**
    - Added freestanding SSE2 helpers (`_rt_float_to_str`, `_rt_math_pow_f64`, `_rt_math_sin` Horner Taylor), `math.{sqrt,sin,is_finite}`, float `math.{pow,clamp}` (`"minimum exceeds maximum"`), `convert.{int_to_float,float_to_int}`, `option.ok_or`, `result.to_option`, `{option,result}.unwrap_or_default_{int,bool,float,string}`, and `last_res_err_ty` tracking for `UnwrapError` (`26`).
    - Added freestanding UTF-8 helpers (`_rt_utf8_decode`, `_rt_char_class`, `_rt_char_digit_value`, `_rt_str_case` [ASCII + Latin-1 `0xC3`], `_rt_str_insert`, `_rt_str_last`, `_rt_str_join`, `_rt_str_char_len`), wiring `char.*` and `text.{upper,lower,insert,last,join}` plus `collections.count` on strings.
    - Completed `fs.metadata` (`23`), `debug.format` (`26`), list slice algorithms (`27`), value copy (`28`), struct `Display` (`29`), struct ordering (`31`), and struct sets (`32`).
  - **Native filesystem syscalls:** added Linux x86-64 `sys_lstat` (`6`), `sys_rename` (`82`), `sys_mkdir` (`83`), `sys_rmdir` (`84`), `sys_unlink` (`87`), `sys_getdents64` (`217`), and `sys_openat` (`257`, `O_RDONLY|O_DIRECTORY` / `O_NOFOLLOW`) backing `fs.read_dir`, `fs.create_dir_all`, `fs.remove`, `fs.rename`, `fs.copy`, and symlink-safe `fs.remove_dir_all`.
  - **Self-hosted fixed point:** unified `bin/flowc` (`1,084,772` B, SHA-256 `e09c63e08335e447989cfd3032d1a9bd34e71d79f432649ab6ad91159250c2c4`) rebuilds itself byte-identically under `env -i PATH=/usr/bin:/bin`, verified by `sh scripts/verify.sh` (`12/12` PASS).
  - Current remaining work is tracked in [ROADMAP.md](./ROADMAP.md): 58 deferred inventory entries, native GUI/package integration, security residuals, kernel/runtime residuals, and backend optimization. UEFI and live QEMU boot are already implemented and verified.
