# FlowCode Target Portability & Syscall Matrix (Phase 6 Step 6.4)

Audit of OS- and architecture-specific assumptions in the active self-hosted toolchain (`compiler_fc/native_x64.flow`, `compiler_fc/flow_pkg.flow`, `compiler_fc/flow_freestanding.flow`).

## Target Support Status

| Target | Status | Notes |
|---|---|---|
| Linux `x86_64` (hosted ELF64) | **Active** | Static W^X two-segment `ET_EXEC` (`EM_X86_64`), zero libc/dynamic linker |
| Linux `x86_64` (freestanding) | **Emitter Ready** | Multiboot2 ELF64 (`0x100000`) & `--flat`, zero Linux syscalls (`0x0F 0x05` forbidden); live QEMU boot pending host QEMU |
| Browser WebAssembly | **Contract Draft** | `ERR_UNSUPPORTED_CAP` (`-101`) locked; `examples/wasm/` requires `rustc` `wasm32-unknown-unknown` |
| Linux `arm64` / macOS / Windows | **Not Started** | Requires abstracting the syscall table and ELF64/Mach-O/PE32+ emitters below |

## Linux `x86_64` Syscall Inventory (`compiler_fc/native_x64.flow`)

| Syscall # | Linux Name | Call Site / Purpose | Portability Impact |
|---:|---|---|---|
| `0` | `read` | `_rt_sys_run` pipe reads, `io.ask`, `fs.read` | POSIX `read(2)` / Win32 `ReadFile` |
| `1` | `write` | `io.show`, `io.write`, `io.show_error` (`fd 1`/`2`) | POSIX `write(2)` / Win32 `WriteFile` |
| `3` | `close` | File descriptors & pipes in `fs.*` / `_rt_sys_run` | POSIX `close(2)` / Win32 `CloseHandle` |
| `4` | `stat` | `fs.exists`, `fs.is_file`, `fs.is_dir` (`struct stat` offsets) | Struct layout differs on ARM64/macOS/BSD |
| `6` | `lstat` | `fs.remove_dir_all` symlink refusal | Struct layout differs on ARM64/macOS/BSD |
| `7` | `poll` | `_rt_sys_run` non-blocking stdout/stderr drain | `poll`/`kqueue`/Win32 overlapped I/O |
| `9` | `mmap` | GC heap & growable `fs.read` / `_rt_sys_run` buffers | `MAP_ANONYMOUS` flag differs by OS; Win32 `VirtualAlloc` |
| `11` | `munmap` | GC large-block reclaim & unused buffer tail trimming | POSIX `munmap(2)` / Win32 `VirtualFree` |
| `22` | `pipe` | `_rt_sys_run` stdout/stderr pipes | POSIX `pipe(2)` / Win32 `CreatePipe` |
| `57` | `fork` | `_rt_sys_run` child process spawn | Absent on Windows (`CreateProcessW`) |
| `293` | `pipe2` | `_rt_sys_run` `O_CLOEXEC` exec-errno reporting pipe | Linux-only; fallback to `pipe` + `fcntl(FD_CLOEXEC)` |
| `59` | `execve` | `_rt_sys_run` direct `argv` execution (no shell) | Absent on Windows (`CreateProcessW`) |
| `60` | `exit` | `sys.exit(code:int)` (`#178`) & normal program return | POSIX `_exit` / Win32 `ExitProcess` |
| `61` | `wait4` | `_rt_sys_run` child status collection (EINTR retry) | `waitpid` / Win32 `WaitForSingleObject` |
| `82` | `rename` | `fs.rename` | POSIX `rename(2)` / Win32 `MoveFileExW` |
| `83` | `mkdir` | `fs.create_dir_all` (`0755`) | POSIX `mkdir(2)` / Win32 `CreateDirectoryW` |
| `84` | `rmdir` | `fs.remove_dir_all` | POSIX `rmdir(2)` / Win32 `RemoveDirectoryW` |
| `87` | `unlink` | `fs.remove` / `fs.remove_dir_all` | POSIX `unlink(2)` / Win32 `DeleteFileW` |
| `217` | `getdents64` | `fs.read_dir` directory listing | Linux-only; macOS/BSD use `getdirentries`/`readdir` |
| `228` | `clock_gettime` | `sys.now` (`CLOCK_REALTIME = 0`), `sys.monotonic_ms` (`CLOCK_MONOTONIC = 1`, `#179`) | `clock_gettime` differs on Windows (`GetSystemTimeAsFileTime`, `QueryPerformanceCounter`) |
| `231` | `exit_group` | `_rt_sys_run` child exec failure exit (`127`) | Linux-only; POSIX `_exit` |
| `257` | `openat` | `fs.read`, `fs.write` (`O_NOFOLLOW = 0x20000`), `fs.read_dir` (`O_DIRECTORY = 0x10000`) | Numeric `O_*` bit flags are OS- and arch-specific |

## `flow_pkg.flow` & `flow_freestanding.flow` Findings

- **`compiler_fc/flow_pkg.flow`:** Contains **0 direct raw syscalls** — implemented purely using FlowCode stdlib (`fs`, `collections`, `text`, `sys`, `result`). Therefore it is already portable once the compiler backend supports a target OS.
- **`compiler_fc/flow_freestanding.flow`:** Contains **0 Linux syscalls** (explicitly rejects hosted OS modules and `0x0F 0x05` opcodes). Target assumptions are bare-metal `x86_64` long mode, Multiboot2 (`0xE85250D6`), `COM1 (0x3F8)`, and VGA text memory (`0xB8000`).

## Porting Requirements Before ARM64 / Windows

1. Extract numeric syscall IDs, `O_*` open flags, `MAP_*` flags, and `struct stat` field offsets into a target descriptor module.
2. Replace raw `syscall` (`0x0F 0x05`) emission with target lowering hooks (`svc #0` on Linux ARM64, Win32 import stubs on Windows).
3. Abstract process spawn (`fork`/`execve`/`wait4`) behind a unified child-process runtime helper.
4. Keep `FLOW_STATUS_UNSUPPORTED_CAP` (`-101`) as the explicit contract for capabilities unavailable on sandboxed/browser targets.
