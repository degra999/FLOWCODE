use std::collections::HashMap;
use std::error::Error;
use std::fmt;

use crate::ir::{
    FunctionId, IrCallTarget, IrExpr, IrExprKind, IrFunction, IrModule, IrStmt, IrStringPart,
    IrType, SymbolId,
};
use crate::parser::{BinaryOperator, UnaryOperator};

const BASE_ADDR: u64 = 0x40_0000;
const ELF_HEADER_SIZE: usize = 64;
const PHDR_SIZE: usize = 56;
const PHDR_COUNT: usize = 2;
const CODE_OFFSET: usize = ELF_HEADER_SIZE + PHDR_SIZE * PHDR_COUNT; // 176 bytes
const ARENA_SLAB_SIZE: u64 = 1024 * 1024; // 1 MiB
const PAGE_SIZE: u64 = 0x1000;
const BSS_SIZE: u64 = 32; // [arena_cur, arena_end, init_argc, init_argv]

// Linux x86-64 openat constants.
const AT_FDCWD: u64 = (-100i64) as u64;
const O_RDONLY: u64 = 0;
const O_WRONLY_CREAT_TRUNC_NOFOLLOW: u64 = 0x20241; // O_WRONLY | O_CREAT | O_TRUNC | O_NOFOLLOW
const FILE_MODE_0644: u64 = 0o644;
const INITIAL_READ_CAP: u64 = 64 * 1024; // 64 KiB (doubles automatically on larger files)

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeError {
    pub message: String,
}

impl NativeError {
    fn unsupported(message: impl Into<String>) -> Self {
        Self {
            message: format!("native-x64 backend does not support: {}", message.into()),
        }
    }
}

impl fmt::Display for NativeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl Error for NativeError {}

/// Compiles a verified `IrModule` subset directly into a standalone Linux x86-64 ELF64 binary.
///
/// Requires zero external linker, `gcc`, or `rustc`. Uses strict W^X ELF64 segments:
/// segment 1 (`PF_R | PF_X`) holds code and read-only string descriptors/bytes; segment 2
/// (`PF_R | PF_W`, `.bss`) holds the arena allocator state and initial `argc`/`argv`.
///
/// **Security note:** Native binaries run with the invoking OS user's permissions without
/// VM step/memory limits or project-root path confinement. `fs.write`/`fs.write_bytes` pass
/// `O_NOFOLLOW` to refuse writing through leaf symlinks, matching `runtime.rs`.
pub fn compile_elf64(module: &IrModule) -> Result<Vec<u8>, NativeError> {
    if !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        return Err(NativeError::unsupported(
            "the current host must be Linux x86-64",
        ));
    }

    crate::ir::verify(module).map_err(|error| NativeError {
        message: format!("invalid IR: {}", error.message),
    })?;

    if module.capabilities.process || module.capabilities.stdin || module.capabilities.clock {
        return Err(NativeError::unsupported(
            "OS capabilities `process`, `stdin`, and `clock` are not implemented in native-x64 v1",
        ));
    }

    let mut emitter = Emitter::default();

    // _start: save Linux ELF initial argc/argv into .bss before calling main.
    // On entry: [rsp] = argc, [rsp + 8] = &argv[0]
    emitter.emit(&[0x48, 0x8B, 0x04, 0x24]); // mov rax, [rsp]
    let argc_save_fix = emitter.emit_mov_r8_imm64_placeholder();
    emitter.emit(&[0x49, 0x89, 0x00]); // mov [r8], rax
    emitter.emit(&[0x48, 0x8D, 0x44, 0x24, 0x08]); // lea rax, [rsp + 8]
    let argv_save_fix = emitter.emit_mov_r8_imm64_placeholder();
    emitter.emit(&[0x49, 0x89, 0x00]); // mov [r8], rax

    let call_main = emitter.emit_call_placeholder();
    emitter.emit_mov_rdi_imm64(0);
    emitter.emit_mov_rax_imm64(60);
    emitter.emit_syscall();

    // Runtime helpers (raw Linux syscalls)
    let rt_div_zero = emitter.emit_rt_error("runtime error: division by zero\n");
    let rt_overflow = emitter.emit_rt_error("runtime error: integer overflow\n");
    let rt_oom = emitter.emit_rt_error("runtime error: out of memory\n");
    let rt_unwrap_none = emitter.emit_rt_error("runtime error: option.unwrap on None\n");
    let rt_unwrap_err = emitter.emit_rt_error("runtime error: result.unwrap on Err\n");
    let (rt_alloc, arena_cur_fixup1, arena_end_fixup1, arena_cur_fixup2, arena_end_fixup2) =
        emitter.emit_rt_alloc(rt_oom);
    let rt_write_str_desc = emitter.emit_rt_write_str_desc();
    let rt_write_int = emitter.emit_rt_write_int();
    let rt_write_bool = emitter.emit_rt_write_bool();
    let rt_str_eq = emitter.emit_rt_str_eq();
    let rt_str_concat = emitter.emit_rt_str_concat(rt_alloc);
    let rt_list_add = emitter.emit_rt_list_add(rt_alloc);
    let rt_list_at = emitter.emit_rt_list_at(rt_alloc);
    let (rt_sys_args, argc_load_fix, argv_load_fix) = if module.capabilities.cli_args {
        let (addr, cfix, vfix) = emitter.emit_rt_sys_args(rt_alloc);
        (Some(addr), Some(cfix), Some(vfix))
    } else {
        (None, None, None)
    };

    let used = UsedHelpers::scan(module);

    let mut string_desc_fixups = Vec::new();
    let mut strings: Vec<Vec<u8>> = Vec::new();
    let intern = |strings: &mut Vec<Vec<u8>>, s: &str| -> usize {
        let idx = strings.len();
        strings.push(s.as_bytes().to_vec());
        idx
    };

    let rt_str_cmp = if used.map {
        Some(emitter.emit_rt_str_cmp())
    } else {
        None
    };

    let (rt_map_find, rt_map_put, rt_map_get_or) = if let Some(cmp_addr) = rt_str_cmp {
        let find_addr = emitter.emit_rt_map_find(cmp_addr);
        let put_addr = emitter.emit_rt_map_put(rt_alloc, cmp_addr);
        let get_or_addr = emitter.emit_rt_map_get_or(find_addr);
        (Some(find_addr), Some(put_addr), Some(get_or_addr))
    } else {
        (None, None, None)
    };

    let rt_list_extend = if used.list_extend {
        Some(emitter.emit_rt_list_extend(rt_alloc))
    } else {
        None
    };

    let (rt_int_to_str, rt_bool_true_idx, rt_bool_false_idx) = if used.to_str {
        let int_to_str = emitter.emit_rt_int_to_str(rt_alloc);
        let true_idx = intern(&mut strings, "true");
        let false_idx = intern(&mut strings, "false");
        (Some(int_to_str), Some(true_idx), Some(false_idx))
    } else {
        (None, None, None)
    };

    let rt_str_to_int = if used.to_int {
        let err_parse_idx = intern(&mut strings, "invalid integer");
        let (addr, err_fix) = emitter.emit_rt_str_to_int(rt_alloc);
        string_desc_fixups.push((err_fix, err_parse_idx));
        Some(addr)
    } else {
        None
    };

    let (
        rt_str_starts_with,
        rt_str_ends_with,
        rt_str_find,
        rt_str_trim,
        rt_str_bytes,
        rt_str_split,
        rt_str_replace,
    ) = if used.text_extra {
        let sw = emitter.emit_rt_str_starts_with();
        let ew = emitter.emit_rt_str_ends_with();
        let fd = emitter.emit_rt_str_find();
        let tr = emitter.emit_rt_str_trim(rt_alloc);
        let by = emitter.emit_rt_str_bytes(rt_alloc);
        let sp = emitter.emit_rt_str_split(rt_alloc, rt_list_add);
        let rp = emitter.emit_rt_str_replace(rt_alloc);
        (
            Some(sw),
            Some(ew),
            Some(fd),
            Some(tr),
            Some(by),
            Some(sp),
            Some(rp),
        )
    } else {
        (None, None, None, None, None, None, None)
    };

    let rt_debug_fail = if used.debug_fail {
        Some(emitter.emit_rt_debug_fail())
    } else {
        None
    };

    let rt_str_remove_last = if used.text_remove_last {
        Some(emitter.emit_rt_str_remove_last(rt_alloc))
    } else {
        None
    };

    let rt_str_remove = if used.text_remove {
        let err_bounds_idx = intern(&mut strings, "text index out of bounds");
        let (addr, err_fix) = emitter.emit_rt_str_remove(rt_alloc);
        string_desc_fixups.push((err_fix, err_bounds_idx));
        Some(addr)
    } else {
        None
    };

    let (rt_list_contains_word, rt_list_contains_str) = if used.list_contains {
        (
            Some(emitter.emit_rt_list_contains_word()),
            Some(emitter.emit_rt_list_contains_str(rt_str_eq)),
        )
    } else {
        (None, None)
    };

    let rt_list_flatten = if used.list_flatten {
        Some(emitter.emit_rt_list_flatten(rt_alloc))
    } else {
        None
    };

    let (rt_fs_read, rt_fs_write_raw, rt_fs_write_bytes) = if module.capabilities.filesystem {
        let rt_str_to_cstr = emitter.emit_rt_str_to_cstr(rt_alloc);
        let rt_make_err_io = emitter.emit_rt_make_err_io(rt_alloc);
        let err_open_idx = intern(&mut strings, "cannot open file");
        let err_read_idx = intern(&mut strings, "cannot read file");
        let err_write_idx = intern(&mut strings, "cannot write file");
        let err_byte_idx = intern(&mut strings, "byte value must be between 0 and 255");

        let (read_addr, open_err_fix, read_err_fix) =
            emitter.emit_rt_fs_read(rt_alloc, rt_str_to_cstr, rt_make_err_io);
        string_desc_fixups.push((open_err_fix, err_open_idx));
        string_desc_fixups.push((read_err_fix, err_read_idx));

        let (write_raw_addr, write_open_err_fix, write_io_err_fix) =
            emitter.emit_rt_fs_write_raw(rt_alloc, rt_str_to_cstr, rt_make_err_io);
        string_desc_fixups.push((write_open_err_fix, err_write_idx));
        string_desc_fixups.push((write_io_err_fix, err_write_idx));

        let (write_bytes_addr, wb_byte_err_fix) =
            emitter.emit_rt_fs_write_bytes(rt_alloc, write_raw_addr, rt_make_err_io);
        string_desc_fixups.push((wb_byte_err_fix, err_byte_idx));
        (
            Some(read_addr),
            Some(write_raw_addr),
            Some(write_bytes_addr),
        )
    } else {
        (None, None, None)
    };

    let mut rt = RuntimeAddrs {
        alloc: rt_alloc,
        write_str_desc: rt_write_str_desc,
        write_int: rt_write_int,
        write_bool: rt_write_bool,
        str_eq: rt_str_eq,
        str_concat: rt_str_concat,
        list_add: rt_list_add,
        list_at: rt_list_at,
        list_extend: rt_list_extend,
        map_find: rt_map_find,
        map_put: rt_map_put,
        map_get_or: rt_map_get_or,
        int_to_str: rt_int_to_str,
        bool_true_idx: rt_bool_true_idx,
        bool_false_idx: rt_bool_false_idx,
        str_to_int: rt_str_to_int,
        str_starts_with: rt_str_starts_with,
        str_ends_with: rt_str_ends_with,
        str_find: rt_str_find,
        str_trim: rt_str_trim,
        str_bytes: rt_str_bytes,
        str_split: rt_str_split,
        str_replace: rt_str_replace,
        str_remove_last: rt_str_remove_last,
        str_remove: rt_str_remove,
        list_contains_word: rt_list_contains_word,
        list_contains_str: rt_list_contains_str,
        list_flatten: rt_list_flatten,
        debug_fail: rt_debug_fail,
        sys_args: rt_sys_args,
        fs_read: rt_fs_read,
        fs_write_raw: rt_fs_write_raw,
        fs_write_bytes: rt_fs_write_bytes,
        div_zero: rt_div_zero,
        overflow: rt_overflow,
        unwrap_none: rt_unwrap_none,
        unwrap_err: rt_unwrap_err,
    };

    // Compile all functions and record entry offsets
    let mut fn_offsets = HashMap::new();
    let mut call_fixups = Vec::new();

    for function in &module.functions {
        let offset = emitter.code.len();
        fn_offsets.insert(function.id, offset);
        let mut fc = FuncCompiler {
            emitter: &mut emitter,
            rt: &mut rt,
            slots: HashMap::new(),
            local_types: HashMap::new(),
            next_slot: 0,
            loop_stack: Vec::new(),
            call_fixups: &mut call_fixups,
            string_desc_fixups: &mut string_desc_fixups,
            strings: &mut strings,
            module,
        };
        fc.compile_function(function)?;
    }

    // Patch _start -> main
    let main_off = *fn_offsets
        .get(&module.entry)
        .ok_or_else(|| NativeError::unsupported("missing entry function"))?;
    emitter.patch_rel32(call_main, main_off);

    // Patch user calls
    for (patch_pos, target_fn) in call_fixups {
        let target_off = *fn_offsets
            .get(&target_fn)
            .ok_or_else(|| NativeError::unsupported("call to unknown function"))?;
        emitter.patch_rel32(patch_pos, target_off);
    }

    // Align rodata to 8 bytes so string descriptors are naturally aligned.
    while !(CODE_OFFSET + emitter.code.len()).is_multiple_of(8) {
        emitter.emit_u8(0x90); // nop
    }

    let rodata_offset = CODE_OFFSET + emitter.code.len();
    let mut rodata = Vec::new();
    let mut desc_vaddrs = Vec::with_capacity(strings.len());

    // Emit 16-byte { ptr, len } descriptors first, then raw byte slices.
    let desc_table_size = strings.len() * 16;
    let mut data_cursor = rodata_offset + desc_table_size;
    for raw in &strings {
        let desc_vaddr = BASE_ADDR + (rodata_offset + rodata.len()) as u64;
        let data_vaddr = BASE_ADDR + data_cursor as u64;
        rodata.extend_from_slice(&data_vaddr.to_le_bytes());
        rodata.extend_from_slice(&(raw.len() as u64).to_le_bytes());
        desc_vaddrs.push(desc_vaddr);
        data_cursor += raw.len();
    }
    for raw in &strings {
        rodata.extend_from_slice(raw);
    }

    for (patch_pos, str_idx) in string_desc_fixups {
        emitter.patch_u64_abs(patch_pos, desc_vaddrs[str_idx]);
    }

    let total_rx_size = CODE_OFFSET + emitter.code.len() + rodata.len();
    let bss_vaddr = (BASE_ADDR + total_rx_size as u64).div_ceil(PAGE_SIZE) * PAGE_SIZE;
    let arena_cur_vaddr = bss_vaddr;
    let arena_end_vaddr = bss_vaddr + 8;
    let init_argc_vaddr = bss_vaddr + 16;
    let init_argv_vaddr = bss_vaddr + 24;

    emitter.patch_u64_abs(arena_cur_fixup1, arena_cur_vaddr);
    emitter.patch_u64_abs(arena_end_fixup1, arena_end_vaddr);
    emitter.patch_u64_abs(arena_cur_fixup2, arena_cur_vaddr);
    emitter.patch_u64_abs(arena_end_fixup2, arena_end_vaddr);
    emitter.patch_u64_abs(argc_save_fix, init_argc_vaddr);
    emitter.patch_u64_abs(argv_save_fix, init_argv_vaddr);
    if let (Some(cfix), Some(vfix)) = (argc_load_fix, argv_load_fix) {
        emitter.patch_u64_abs(cfix, init_argc_vaddr);
        emitter.patch_u64_abs(vfix, init_argv_vaddr);
    }

    let entry_vaddr = BASE_ADDR + CODE_OFFSET as u64;
    let mut elf = Vec::with_capacity(total_rx_size);
    write_elf64_header(&mut elf, entry_vaddr, total_rx_size as u64, bss_vaddr);
    elf.extend_from_slice(&emitter.code);
    elf.extend_from_slice(&rodata);
    Ok(elf)
}

fn write_elf64_header(out: &mut Vec<u8>, entry_vaddr: u64, rx_size: u64, bss_vaddr: u64) {
    // e_ident
    out.extend_from_slice(&[0x7F, b'E', b'L', b'F']);
    out.push(2); // ELFCLASS64
    out.push(1); // ELFDATA2LSB
    out.push(1); // EV_CURRENT
    out.push(0); // ELFOSABI_NONE
    out.extend_from_slice(&[0; 8]); // padding
    out.extend_from_slice(&2u16.to_le_bytes()); // e_type = ET_EXEC
    out.extend_from_slice(&62u16.to_le_bytes()); // e_machine = EM_X86_64
    out.extend_from_slice(&1u32.to_le_bytes()); // e_version
    out.extend_from_slice(&entry_vaddr.to_le_bytes()); // e_entry
    out.extend_from_slice(&(ELF_HEADER_SIZE as u64).to_le_bytes()); // e_phoff
    out.extend_from_slice(&0u64.to_le_bytes()); // e_shoff
    out.extend_from_slice(&0u32.to_le_bytes()); // e_flags
    out.extend_from_slice(&(ELF_HEADER_SIZE as u16).to_le_bytes()); // e_ehsize
    out.extend_from_slice(&(PHDR_SIZE as u16).to_le_bytes()); // e_phentsize
    out.extend_from_slice(&(PHDR_COUNT as u16).to_le_bytes()); // e_phnum
    out.extend_from_slice(&0u16.to_le_bytes()); // e_shentsize
    out.extend_from_slice(&0u16.to_le_bytes()); // e_shnum
    out.extend_from_slice(&0u16.to_le_bytes()); // e_shstrndx
    debug_assert_eq!(out.len(), ELF_HEADER_SIZE);

    // Segment 1: Code and read-only data (PF_R | PF_X, never writable).
    out.extend_from_slice(&1u32.to_le_bytes()); // p_type = PT_LOAD
    out.extend_from_slice(&5u32.to_le_bytes()); // p_flags = PF_R | PF_X
    out.extend_from_slice(&0u64.to_le_bytes()); // p_offset
    out.extend_from_slice(&BASE_ADDR.to_le_bytes()); // p_vaddr
    out.extend_from_slice(&BASE_ADDR.to_le_bytes()); // p_paddr
    out.extend_from_slice(&rx_size.to_le_bytes()); // p_filesz
    out.extend_from_slice(&rx_size.to_le_bytes()); // p_memsz
    out.extend_from_slice(&PAGE_SIZE.to_le_bytes()); // p_align

    // Segment 2: Zero-initialized .bss for arena & argv state (PF_R | PF_W, never executable).
    out.extend_from_slice(&1u32.to_le_bytes()); // p_type = PT_LOAD
    out.extend_from_slice(&6u32.to_le_bytes()); // p_flags = PF_R | PF_W
    out.extend_from_slice(&0u64.to_le_bytes()); // p_offset
    out.extend_from_slice(&bss_vaddr.to_le_bytes()); // p_vaddr
    out.extend_from_slice(&bss_vaddr.to_le_bytes()); // p_paddr
    out.extend_from_slice(&0u64.to_le_bytes()); // p_filesz
    out.extend_from_slice(&BSS_SIZE.to_le_bytes()); // p_memsz
    out.extend_from_slice(&PAGE_SIZE.to_le_bytes()); // p_align
    debug_assert_eq!(out.len(), CODE_OFFSET);
}

#[derive(Default)]
struct UsedHelpers {
    map: bool,
    list_extend: bool,
    to_str: bool,
    to_int: bool,
    text_extra: bool,
    text_remove_last: bool,
    text_remove: bool,
    list_contains: bool,
    list_flatten: bool,
    debug_fail: bool,
}

impl UsedHelpers {
    fn scan(module: &IrModule) -> Self {
        let mut used = Self::default();
        for func in &module.functions {
            used.scan_type(&func.return_type);
            for local in &func.locals {
                used.scan_type(&local.ty);
            }
            used.scan_stmts(&func.body);
        }
        used
    }

    fn scan_type(&mut self, ty: &IrType) {
        match ty {
            IrType::Map(inner) => {
                self.map = true;
                self.scan_type(inner);
            }
            IrType::List(inner) | IrType::Option(inner) => self.scan_type(inner),
            IrType::Result(ok, err) => {
                self.scan_type(ok);
                self.scan_type(err);
            }
            _ => {}
        }
    }

    fn scan_stmts(&mut self, stmts: &[IrStmt]) {
        for stmt in stmts {
            match stmt {
                IrStmt::Expr(expr)
                | IrStmt::Bind { value: expr, .. }
                | IrStmt::Assign { value: expr, .. } => self.scan_expr(expr),
                IrStmt::If {
                    condition, yes, no, ..
                } => {
                    self.scan_expr(condition);
                    self.scan_stmts(yes);
                    self.scan_stmts(no);
                }
                IrStmt::LoopWhile {
                    condition, body, ..
                } => {
                    self.scan_expr(condition);
                    self.scan_stmts(body);
                }
                IrStmt::LoopCount { count, body, .. } => {
                    self.scan_expr(count);
                    self.scan_stmts(body);
                }
                IrStmt::LoopEach {
                    collection, body, ..
                } => {
                    self.scan_expr(collection);
                    self.scan_stmts(body);
                }
                IrStmt::Match { target, arms, .. } => {
                    self.scan_expr(target);
                    for arm in arms {
                        self.scan_stmts(&arm.body);
                    }
                }
                IrStmt::Return { value, .. } => {
                    if let Some(expr) = value {
                        self.scan_expr(expr);
                    }
                }
                IrStmt::Stop { .. } | IrStmt::Next { .. } => {}
            }
        }
    }

    fn scan_expr(&mut self, expr: &IrExpr) {
        self.scan_type(&expr.ty);
        match &expr.kind {
            IrExprKind::FormatString(_) => {
                self.to_str = true;
            }
            IrExprKind::List(items) => {
                for item in items {
                    self.scan_expr(item);
                }
            }
            IrExprKind::Map(entries) => {
                self.map = true;
                for (_, val) in entries {
                    self.scan_expr(val);
                }
            }
            IrExprKind::Field { target, .. } => self.scan_expr(target),
            IrExprKind::Unary { operand, .. } => self.scan_expr(operand),
            IrExprKind::Binary { left, right, .. } => {
                self.scan_expr(left);
                self.scan_expr(right);
            }
            IrExprKind::Fallback { value, fallback } => {
                self.scan_expr(value);
                self.scan_expr(fallback);
            }
            IrExprKind::Call { target, arguments } => {
                if let IrCallTarget::Std { module, member } = target {
                    match (module.as_str(), member.as_str()) {
                        ("collections", "map_new" | "put" | "get" | "get_or" | "contains_key") => {
                            self.map = true
                        }
                        ("collections", "extend") => self.list_extend = true,
                        ("collections", "contains") => self.list_contains = true,
                        ("collections", "flatten") => self.list_flatten = true,
                        ("convert", "to_str") => self.to_str = true,
                        ("convert", "to_int") => self.to_int = true,
                        (
                            "text",
                            "starts_with" | "ends_with" | "contains" | "find" | "trim" | "bytes"
                            | "split" | "replace",
                        ) => self.text_extra = true,
                        ("text", "remove_last") => self.text_remove_last = true,
                        ("text", "remove") => self.text_remove = true,
                        ("fs", "read_bytes") => self.text_extra = true,
                        ("debug", "fail") => self.debug_fail = true,
                        _ => {}
                    }
                }
                for arg in arguments {
                    self.scan_expr(arg);
                }
            }
            _ => {}
        }
    }
}

#[derive(Clone, Copy)]
struct RuntimeAddrs {
    alloc: usize,
    write_str_desc: usize,
    write_int: usize,
    write_bool: usize,
    str_eq: usize,
    str_concat: usize,
    list_add: usize,
    list_at: usize,
    list_extend: Option<usize>,
    map_find: Option<usize>,
    map_put: Option<usize>,
    map_get_or: Option<usize>,
    int_to_str: Option<usize>,
    bool_true_idx: Option<usize>,
    bool_false_idx: Option<usize>,
    str_to_int: Option<usize>,
    str_starts_with: Option<usize>,
    str_ends_with: Option<usize>,
    str_find: Option<usize>,
    str_trim: Option<usize>,
    str_bytes: Option<usize>,
    str_split: Option<usize>,
    str_replace: Option<usize>,
    str_remove_last: Option<usize>,
    str_remove: Option<usize>,
    list_contains_word: Option<usize>,
    list_contains_str: Option<usize>,
    list_flatten: Option<usize>,
    debug_fail: Option<usize>,
    sys_args: Option<usize>,
    fs_read: Option<usize>,
    fs_write_raw: Option<usize>,
    fs_write_bytes: Option<usize>,
    div_zero: usize,
    overflow: usize,
    unwrap_none: usize,
    unwrap_err: usize,
}

#[derive(Default)]
struct Emitter {
    code: Vec<u8>,
}

impl Emitter {
    fn emit(&mut self, bytes: &[u8]) {
        self.code.extend_from_slice(bytes);
    }

    fn emit_u8(&mut self, b: u8) {
        self.code.push(b);
    }

    fn emit_i32(&mut self, v: i32) {
        self.code.extend_from_slice(&v.to_le_bytes());
    }

    fn emit_u64(&mut self, v: u64) {
        self.code.extend_from_slice(&v.to_le_bytes());
    }

    fn emit_syscall(&mut self) {
        self.emit(&[0x0F, 0x05]);
    }

    fn emit_ret(&mut self) {
        self.emit_u8(0xC3);
    }

    fn emit_mov_rax_imm64(&mut self, v: u64) {
        self.emit(&[0x48, 0xB8]);
        self.emit_u64(v);
    }

    fn emit_mov_rcx_imm64(&mut self, v: u64) {
        self.emit(&[0x48, 0xB9]);
        self.emit_u64(v);
    }

    fn emit_mov_rdi_imm64(&mut self, v: u64) {
        self.emit(&[0x48, 0xBF]);
        self.emit_u64(v);
    }

    fn emit_mov_rsi_imm64(&mut self, v: u64) {
        self.emit(&[0x48, 0xBE]);
        self.emit_u64(v);
    }

    fn emit_mov_rdx_imm64(&mut self, v: u64) {
        self.emit(&[0x48, 0xBA]);
        self.emit_u64(v);
    }

    fn emit_mov_r8_imm64_placeholder(&mut self) -> usize {
        self.emit(&[0x49, 0xB8]);
        let pos = self.code.len();
        self.emit_u64(0);
        pos
    }

    fn emit_mov_r9_imm64_placeholder(&mut self) -> usize {
        self.emit(&[0x49, 0xB9]);
        let pos = self.code.len();
        self.emit_u64(0);
        pos
    }

    fn emit_mov_rax_imm64_placeholder(&mut self) -> usize {
        self.emit(&[0x48, 0xB8]);
        let pos = self.code.len();
        self.emit_u64(0);
        pos
    }

    fn emit_mov_rdi_imm64_placeholder(&mut self) -> usize {
        self.emit(&[0x48, 0xBF]);
        let pos = self.code.len();
        self.emit_u64(0);
        pos
    }

    fn patch_u64_abs(&mut self, pos: usize, value: u64) {
        self.code[pos..pos + 8].copy_from_slice(&value.to_le_bytes());
    }

    fn emit_call_placeholder(&mut self) -> usize {
        self.emit_u8(0xE8);
        let pos = self.code.len();
        self.emit_i32(0);
        pos
    }

    fn emit_call_to(&mut self, target: usize) {
        let pos = self.emit_call_placeholder();
        self.patch_rel32(pos, target);
    }

    fn emit_jmp_placeholder(&mut self) -> usize {
        self.emit_u8(0xE9);
        let pos = self.code.len();
        self.emit_i32(0);
        pos
    }

    fn emit_jmp_to(&mut self, target: usize) {
        let pos = self.emit_jmp_placeholder();
        self.patch_rel32(pos, target);
    }

    fn emit_jcc_placeholder(&mut self, cc: u8) -> usize {
        self.emit(&[0x0F, cc]);
        let pos = self.code.len();
        self.emit_i32(0);
        pos
    }

    fn emit_jcc_to(&mut self, cc: u8, target: usize) {
        let pos = self.emit_jcc_placeholder(cc);
        self.patch_rel32(pos, target);
    }

    fn patch_rel32(&mut self, pos: usize, target: usize) {
        let next_ip = (pos + 4) as i64;
        let rel = (target as i64 - next_ip) as i32;
        self.code[pos..pos + 4].copy_from_slice(&rel.to_le_bytes());
    }

    fn emit_load_rbp(&mut self, disp: i32) {
        self.emit(&[0x48, 0x8B, 0x85]);
        self.emit_i32(disp);
    }

    fn emit_store_rbp(&mut self, disp: i32) {
        self.emit(&[0x48, 0x89, 0x85]);
        self.emit_i32(disp);
    }

    fn emit_prologue(&mut self, frame_bytes: i32) {
        self.emit_u8(0x55); // push rbp
        self.emit(&[0x48, 0x89, 0xE5]); // mov rbp, rsp
        if frame_bytes > 0 {
            self.emit(&[0x48, 0x81, 0xEC]); // sub rsp, frame_bytes
            self.emit_i32(frame_bytes);
        }
    }

    fn emit_epilogue(&mut self) {
        self.emit(&[0x48, 0x89, 0xEC]); // mov rsp, rbp
        self.emit_u8(0x5D); // pop rbp
        self.emit_ret();
    }

    /// `_rt_alloc(rdi = size_bytes) -> rax = ptr`
    fn emit_rt_alloc(&mut self, oom_addr: usize) -> (usize, usize, usize, usize, usize) {
        let start = self.code.len();
        self.emit(&[0x48, 0x85, 0xFF]); // test rdi, rdi
        let jnz_nonempty = self.emit_jcc_placeholder(0x85);
        self.emit_mov_rdi_imm64(8);
        let nonempty = self.code.len();
        self.patch_rel32(jnz_nonempty, nonempty);
        self.emit(&[0x48, 0x83, 0xC7, 0x07]); // add rdi, 7
        self.emit(&[0x48, 0x83, 0xE7, 0xF8]); // and rdi, -8

        let cur_fix1 = self.emit_mov_r8_imm64_placeholder();
        let end_fix1 = self.emit_mov_r9_imm64_placeholder();
        self.emit(&[0x49, 0x8B, 0x00]); // mov rax, [r8]
        self.emit(&[0x49, 0x8B, 0x09]); // mov rcx, [r9]
        self.emit(&[0x48, 0x89, 0xC2]); // mov rdx, rax
        self.emit(&[0x48, 0x01, 0xFA]); // add rdx, rdi
        let jc_slow = self.emit_jcc_placeholder(0x82);
        self.emit(&[0x48, 0x39, 0xCA]); // cmp rdx, rcx
        let ja_slow = self.emit_jcc_placeholder(0x87);
        self.emit(&[0x49, 0x89, 0x10]); // mov [r8], rdx
        self.emit_ret();

        let slow = self.code.len();
        self.patch_rel32(jc_slow, slow);
        self.patch_rel32(ja_slow, slow);
        self.emit(&[0x57]); // push rdi
        self.emit_mov_rsi_imm64(ARENA_SLAB_SIZE);
        self.emit(&[0x48, 0x39, 0xFE]); // cmp rsi, rdi
        let jae_slab = self.emit_jcc_placeholder(0x83);
        self.emit(&[0x48, 0x89, 0xFE]); // mov rsi, rdi
        let do_mmap = self.code.len();
        self.patch_rel32(jae_slab, do_mmap);
        self.emit(&[0x56]); // push rsi
        self.emit_mov_rdi_imm64(0); // addr = NULL
        self.emit_mov_rdx_imm64(3); // PROT_READ | PROT_WRITE
        self.emit(&[0x41, 0xBA, 0x22, 0x00, 0x00, 0x00]); // mov r10d, MAP_PRIVATE|MAP_ANONYMOUS
        self.emit(&[0x49, 0xC7, 0xC0, 0xFF, 0xFF, 0xFF, 0xFF]); // mov r8, -1
        self.emit(&[0x4D, 0x31, 0xC9]); // xor r9, r9
        self.emit_mov_rax_imm64(9); // sys_mmap
        self.emit_syscall();
        self.emit(&[0x5E]); // pop rsi
        self.emit(&[0x5F]); // pop rdi
        self.emit(&[0x48, 0x85, 0xC0]); // test rax, rax
        self.emit_jcc_to(0x88, oom_addr); // js oom
        let cur_fix2 = self.emit_mov_r8_imm64_placeholder();
        let end_fix2 = self.emit_mov_r9_imm64_placeholder();
        self.emit(&[0x48, 0x89, 0xC2]); // mov rdx, rax
        self.emit(&[0x48, 0x01, 0xFA]); // add rdx, rdi
        self.emit(&[0x49, 0x89, 0x10]); // mov [r8], rdx
        self.emit(&[0x48, 0x89, 0xC1]); // mov rcx, rax
        self.emit(&[0x48, 0x01, 0xF1]); // add rcx, rsi
        self.emit(&[0x49, 0x89, 0x09]); // mov [r9], rcx
        self.emit_ret();
        (start, cur_fix1, end_fix1, cur_fix2, end_fix2)
    }

    /// `_rt_write_str_desc(rdi = desc_ptr, rsi = fd, rdx = add_newline)`
    fn emit_rt_write_str_desc(&mut self) -> usize {
        let start = self.code.len();
        self.emit(&[0x52]); // push rdx (add_newline)
        self.emit(&[0x56]); // push rsi (fd)
        self.emit(&[0x48, 0x8B, 0x4F, 0x08]); // mov rcx, [rdi + 8] (len)
        self.emit(&[0x48, 0x8B, 0x37]); // mov rsi, [rdi] (ptr)
        self.emit(&[0x48, 0x89, 0xCA]); // mov rdx, rcx (len)
        self.emit(&[0x5F]); // pop rdi (fd)
        self.emit(&[0x57]); // push rdi
        self.emit(&[0x48, 0x85, 0xD2]); // test rdx, rdx
        let jz_skip_body = self.emit_jcc_placeholder(0x84);
        self.emit_mov_rax_imm64(1); // sys_write
        self.emit_syscall();
        let after_body = self.code.len();
        self.patch_rel32(jz_skip_body, after_body);
        self.emit(&[0x5F]); // pop rdi
        self.emit(&[0x5A]); // pop rdx
        self.emit(&[0x48, 0x85, 0xD2]); // test rdx, rdx
        let jz_done = self.emit_jcc_placeholder(0x84);
        self.emit_mov_rax_imm64(u64::from_le_bytes(*b"\n\0\0\0\0\0\0\0"));
        self.emit_u8(0x50); // push rax
        self.emit(&[0x48, 0x89, 0xE6]); // mov rsi, rsp
        self.emit_mov_rdx_imm64(1);
        self.emit_mov_rax_imm64(1); // sys_write
        self.emit_syscall();
        self.emit_u8(0x58); // pop rax
        let done = self.code.len();
        self.patch_rel32(jz_done, done);
        self.emit_ret();
        start
    }

    /// `_rt_str_eq(rdi = desc_a, rsi = desc_b) -> rax = 0|1`
    fn emit_rt_str_eq(&mut self) -> usize {
        let start = self.code.len();
        self.emit(&[0x48, 0x8B, 0x4F, 0x08]); // mov rcx, [rdi + 8]
        self.emit(&[0x48, 0x3B, 0x4E, 0x08]); // cmp rcx, [rsi + 8]
        let jne_false = self.emit_jcc_placeholder(0x85);
        self.emit(&[0x48, 0x8B, 0x3F]); // mov rdi, [rdi]
        self.emit(&[0x48, 0x8B, 0x36]); // mov rsi, [rsi]
        self.emit(&[0x48, 0x85, 0xC9]); // test rcx, rcx
        let jz_true = self.emit_jcc_placeholder(0x84);
        self.emit(&[0xFC]); // cld
        self.emit(&[0xF3, 0xA6]); // repe cmpsb
        let jne_cmp_false = self.emit_jcc_placeholder(0x85);
        let ret_true = self.code.len();
        self.patch_rel32(jz_true, ret_true);
        self.emit_mov_rax_imm64(1);
        self.emit_ret();
        let ret_false = self.code.len();
        self.patch_rel32(jne_false, ret_false);
        self.patch_rel32(jne_cmp_false, ret_false);
        self.emit(&[0x48, 0x31, 0xC0]); // xor rax, rax
        self.emit_ret();
        start
    }

    /// `_rt_str_concat(rdi = desc_a, rsi = desc_b) -> rax = new_desc`
    fn emit_rt_str_concat(&mut self, alloc_addr: usize) -> usize {
        let start = self.code.len();
        self.emit_prologue(48);
        self.emit(&[0x48, 0x89, 0xBD]);
        self.emit_i32(-8); // desc_a
        self.emit(&[0x48, 0x89, 0xB5]);
        self.emit_i32(-16); // desc_b
        self.emit(&[0x48, 0x8B, 0x47, 0x08]); // len_a
        self.emit(&[0x48, 0x03, 0x46, 0x08]); // + len_b
        self.emit_store_rbp(-24); // total_len
        self.emit(&[0x48, 0x89, 0xC7]);
        self.emit_call_to(alloc_addr);
        self.emit_store_rbp(-32); // dst_buf
        self.emit_mov_rdi_imm64(16);
        self.emit_call_to(alloc_addr);
        self.emit_store_rbp(-40); // new_desc
        self.emit(&[0x48, 0x8B, 0x95]);
        self.emit_i32(-8);
        self.emit(&[0x48, 0x8B, 0x32]);
        self.emit(&[0x48, 0x8B, 0x4A, 0x08]);
        self.emit(&[0x48, 0x8B, 0xBD]);
        self.emit_i32(-32);
        self.emit(&[0xFC, 0xF3, 0xA4]); // cld; rep movsb
        self.emit(&[0x48, 0x8B, 0x95]);
        self.emit_i32(-16);
        self.emit(&[0x48, 0x8B, 0x32]);
        self.emit(&[0x48, 0x8B, 0x4A, 0x08]);
        self.emit(&[0xF3, 0xA4]); // rep movsb
        self.emit_load_rbp(-40);
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-32);
        self.emit(&[0x48, 0x89, 0x08]);
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-24);
        self.emit(&[0x48, 0x89, 0x48, 0x08]);
        self.emit_epilogue();
        start
    }

    /// `_rt_list_add(rdi = list_ptr, rsi = value) -> rax = new_list_ptr`
    ///
    /// Immutable O(1)-amortized append using a 2-word `[cap, filled_len]` prefix
    /// right before `data_ptr` (`[data_ptr - 16]` = cap, `[data_ptr - 8]` = filled_len).
    /// Fast path mutates only the previously-unused tail slot when `len == filled_len < cap`,
    /// so every existing list header remains strictly immutable (including after branching
    /// or `remove_last`).
    fn emit_rt_list_add(&mut self, alloc_addr: usize) -> usize {
        let start = self.code.len();
        self.emit_prologue(48);
        self.emit(&[0x48, 0x89, 0xBD]);
        self.emit_i32(-8); // list_ptr
        self.emit(&[0x48, 0x89, 0xB5]);
        self.emit_i32(-16); // value
        self.emit(&[0x48, 0x8B, 0x17]); // rdx = data_ptr
        self.emit(&[0x48, 0x8B, 0x4F, 0x08]); // rcx = old_len
        self.emit(&[0x48, 0x89, 0x4D, 0xE8]); // [rbp - 24] = old_len

        // Fast path check: old_len > 0 && data_ptr != 0 && old_len == filled_len && old_len < cap
        self.emit(&[0x48, 0x85, 0xC9]); // test rcx, rcx
        let jz_slow = self.emit_jcc_placeholder(0x84);
        self.emit(&[0x48, 0x85, 0xD2]); // test rdx, rdx
        let jz_slow2 = self.emit_jcc_placeholder(0x84);
        self.emit(&[0x48, 0x3B, 0x4A, 0xF8]); // cmp rcx, [rdx - 8] (filled_len)
        let jne_slow = self.emit_jcc_placeholder(0x85);
        self.emit(&[0x48, 0x3B, 0x4A, 0xF0]); // cmp rcx, [rdx - 16] (cap)
        let jae_slow = self.emit_jcc_placeholder(0x83);

        // Fast path: write value into unused tail slot, bump filled_len, allocate header only.
        self.emit(&[0x48, 0x8B, 0x45, 0xF0]); // rax = value
        self.emit(&[0x48, 0x89, 0x04, 0xCA]); // mov [rdx + rcx*8], rax
        self.emit(&[0x48, 0xFF, 0x42, 0xF8]); // inc qword [rdx - 8]
        self.emit(&[0x48, 0x89, 0x55, 0xE0]); // mov [rbp - 32], rdx (data_ptr)
        self.emit_mov_rdi_imm64(16);
        self.emit_call_to(alloc_addr);
        self.emit(&[0x48, 0x8B, 0x4D, 0xE0]); // rcx = data_ptr
        self.emit(&[0x48, 0x89, 0x08]); // hdr.data_ptr = data_ptr
        self.emit(&[0x48, 0x8B, 0x4D, 0xE8]); // rcx = old_len
        self.emit(&[0x48, 0xFF, 0xC1]); // old_len + 1
        self.emit(&[0x48, 0x89, 0x48, 0x08]); // hdr.len = old_len + 1
        self.emit_epilogue();

        // Slow path: new_cap = max(8, old_len * 2)
        let slow = self.code.len();
        self.patch_rel32(jz_slow, slow);
        self.patch_rel32(jz_slow2, slow);
        self.patch_rel32(jne_slow, slow);
        self.patch_rel32(jae_slow, slow);
        self.emit_load_rbp(-24); // old_len
        self.emit(&[0x48, 0xD1, 0xE0]); // old_len * 2
        self.emit(&[0x48, 0x83, 0xF8, 0x08]); // cmp rax, 8
        let jae_cap = self.emit_jcc_placeholder(0x83);
        self.emit_mov_rax_imm64(8);
        let have_cap = self.code.len();
        self.patch_rel32(jae_cap, have_cap);
        self.emit_store_rbp(-48); // new_cap
        // alloc((new_cap + 2) * 8)
        self.emit(&[0x48, 0x83, 0xC0, 0x02]); // new_cap + 2
        self.emit(&[0x48, 0xC1, 0xE0, 0x03]); // * 8
        self.emit(&[0x48, 0x89, 0xC7]);
        self.emit_call_to(alloc_addr);
        // [rax] = new_cap, [rax + 8] = old_len + 1, new_data = rax + 16
        self.emit(&[0x48, 0x8B, 0x4D, 0xD0]); // rcx = new_cap
        self.emit(&[0x48, 0x89, 0x08]);
        self.emit(&[0x48, 0x8B, 0x4D, 0xE8]); // old_len
        self.emit(&[0x48, 0xFF, 0xC1]); // old_len + 1
        self.emit(&[0x48, 0x89, 0x48, 0x08]);
        self.emit(&[0x48, 0x83, 0xC0, 0x10]); // rax = new_data
        self.emit_store_rbp(-32); // new_data
        // new_hdr = alloc(16)
        self.emit_mov_rdi_imm64(16);
        self.emit_call_to(alloc_addr);
        self.emit_store_rbp(-40); // new_hdr
        // copy old_len * 8 bytes
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-24); // rcx = old_len
        self.emit(&[0x48, 0x85, 0xC9]);
        let jz_skip_copy = self.emit_jcc_placeholder(0x84);
        self.emit(&[0x48, 0xC1, 0xE1, 0x03]); // shl rcx, 3
        self.emit(&[0x48, 0x8B, 0x95]);
        self.emit_i32(-8); // rdx = list_ptr
        self.emit(&[0x48, 0x8B, 0x32]); // rsi = old_data
        self.emit(&[0x48, 0x8B, 0xBD]);
        self.emit_i32(-32); // rdi = new_data
        self.emit(&[0xFC, 0xF3, 0xA4]); // cld; rep movsb
        let after_copy = self.code.len();
        self.patch_rel32(jz_skip_copy, after_copy);
        // append value at new_data[old_len]
        self.emit(&[0x48, 0x8B, 0x7D, 0xE0]); // rdi = new_data
        self.emit(&[0x48, 0x8B, 0x4D, 0xE8]); // rcx = old_len
        self.emit(&[0x48, 0x8B, 0x45, 0xF0]); // rax = value
        self.emit(&[0x48, 0x89, 0x04, 0xCF]); // mov [rdi + rcx*8], rax
        // write header
        self.emit_load_rbp(-40); // new_hdr
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-32);
        self.emit(&[0x48, 0x89, 0x08]); // data_ptr
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-24);
        self.emit(&[0x48, 0xFF, 0xC1]); // old_len + 1
        self.emit(&[0x48, 0x89, 0x48, 0x08]); // len
        self.emit_epilogue();
        start
    }

    /// `_rt_list_at(rdi = list_ptr, rsi = idx) -> rax = Option<T> ({ tag, payload })`
    fn emit_rt_list_at(&mut self, alloc_addr: usize) -> usize {
        let start = self.code.len();
        self.emit_prologue(32);
        self.emit(&[0x48, 0x89, 0xBD]);
        self.emit_i32(-8); // list_ptr
        self.emit(&[0x48, 0x89, 0xB5]);
        self.emit_i32(-16); // idx
        // bounds check: idx < 0 || idx >= len -> None
        self.emit(&[0x48, 0x85, 0xF6]); // test rsi, rsi
        let js_none = self.emit_jcc_placeholder(0x88);
        self.emit(&[0x48, 0x3B, 0x77, 0x08]); // cmp rsi, [rdi + 8]
        let jae_none = self.emit_jcc_placeholder(0x83);
        // Load element
        self.emit(&[0x48, 0x8B, 0x07]); // mov rax, [rdi] (data_ptr)
        self.emit(&[0x48, 0x8B, 0x04, 0xF0]); // mov rax, [rax + rsi*8]
        self.emit_store_rbp(-24); // elem
        self.emit_mov_rdi_imm64(16);
        self.emit_call_to(alloc_addr);
        self.emit_mov_rcx_imm64(1); // Some
        self.emit(&[0x48, 0x89, 0x08]);
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-24);
        self.emit(&[0x48, 0x89, 0x48, 0x08]);
        self.emit_epilogue();

        let none = self.code.len();
        self.patch_rel32(js_none, none);
        self.patch_rel32(jae_none, none);
        self.emit_mov_rdi_imm64(16);
        self.emit_call_to(alloc_addr);
        self.emit(&[0x48, 0xC7, 0x00, 0, 0, 0, 0]); // tag = 0 (None)
        self.emit(&[0x48, 0xC7, 0x40, 0x08, 0, 0, 0, 0]); // payload = 0
        self.emit_epilogue();
        start
    }

    /// `_rt_sys_args() -> rax = list<string>` (returns `argv[1..argc]`)
    fn emit_rt_sys_args(&mut self, alloc_addr: usize) -> (usize, usize, usize) {
        let start = self.code.len();
        self.emit_prologue(48);
        // [rbp - 8]  = user_count
        // [rbp - 16] = argv_ptr (pointing to argv[1])
        // [rbp - 24] = data_buf
        // [rbp - 32] = list_hdr
        // [rbp - 40] = i
        let argc_fix = self.emit_mov_r8_imm64_placeholder();
        self.emit(&[0x49, 0x8B, 0x00]); // mov rax, [r8] (argc)
        self.emit(&[0x48, 0x83, 0xF8, 0x01]); // cmp rax, 1
        let jg_has_args = self.emit_jcc_placeholder(0x8F);
        self.emit(&[0x48, 0x31, 0xC0]); // xor rax, rax (0 user args)
        let jmp_store = self.emit_jmp_placeholder();
        let has_args = self.code.len();
        self.patch_rel32(jg_has_args, has_args);
        self.emit(&[0x48, 0xFF, 0xC8]); // dec rax (argc - 1)
        let store_cnt = self.code.len();
        self.patch_rel32(jmp_store, store_cnt);
        self.emit_store_rbp(-8); // user_count

        let argv_fix = self.emit_mov_r8_imm64_placeholder();
        self.emit(&[0x49, 0x8B, 0x00]); // mov rax, [r8] (argv)
        self.emit(&[0x48, 0x83, 0xC0, 0x08]); // add rax, 8 (&argv[1])
        self.emit_store_rbp(-16);

        // data_buf = alloc((user_count + 2) * 8) with [cap, filled] prefix
        self.emit_load_rbp(-8);
        self.emit(&[0x48, 0x83, 0xC0, 0x02]);
        self.emit(&[0x48, 0xC1, 0xE0, 0x03]); // shl rax, 3
        self.emit(&[0x48, 0x89, 0xC7]);
        self.emit_call_to(alloc_addr);
        self.emit(&[0x48, 0x8B, 0x4D, 0xF8]); // user_count
        self.emit(&[0x48, 0x89, 0x08]); // cap
        self.emit(&[0x48, 0x89, 0x48, 0x08]); // filled
        self.emit(&[0x48, 0x83, 0xC0, 0x10]); // data_ptr = buf + 16
        self.emit_store_rbp(-24);

        // list_hdr = alloc(16)
        self.emit_mov_rdi_imm64(16);
        self.emit_call_to(alloc_addr);
        self.emit_store_rbp(-32);
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-24);
        self.emit(&[0x48, 0x89, 0x08]); // hdr.data_ptr = data_buf
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-8);
        self.emit(&[0x48, 0x89, 0x48, 0x08]); // hdr.len = user_count

        // i = 0
        self.emit(&[0x48, 0x31, 0xC0]);
        self.emit_store_rbp(-40);
        let loop_head = self.code.len();
        self.emit_load_rbp(-40); // i
        self.emit(&[0x48, 0x3B, 0x85]);
        self.emit_i32(-8); // cmp i, user_count
        let jae_done = self.emit_jcc_placeholder(0x83);

        // alloc 16-byte string descriptor for argv[i + 1]
        self.emit_mov_rdi_imm64(16);
        self.emit_call_to(alloc_addr); // rax = desc
        self.emit(&[0x48, 0x89, 0xC2]); // mov rdx, rax (desc)
        self.emit(&[0x48, 0x8B, 0x85]);
        self.emit_i32(-40); // i
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-16); // argv_ptr (&argv[1])
        self.emit(&[0x48, 0x8B, 0x34, 0xC1]); // mov rsi, [rcx + rax*8] (cstr)
        // strlen(rsi) -> rcx
        self.emit(&[0x48, 0x31, 0xC9]); // xor rcx, rcx
        let strlen_loop = self.code.len();
        self.emit(&[0x80, 0x3C, 0x0E, 0x00]); // cmp byte [rsi + rcx], 0
        let jz_strlen_done = self.emit_jcc_placeholder(0x84);
        self.emit(&[0x48, 0xFF, 0xC1]); // inc rcx
        self.emit_jmp_to(strlen_loop);
        let strlen_done = self.code.len();
        self.patch_rel32(jz_strlen_done, strlen_done);
        // desc = { ptr: rsi, len: rcx }
        self.emit(&[0x48, 0x89, 0x32]); // mov [rdx], rsi
        self.emit(&[0x48, 0x89, 0x4A, 0x08]); // mov [rdx + 8], rcx
        // data_buf[i] = desc
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-24); // data_buf
        self.emit(&[0x48, 0x89, 0x14, 0xC1]); // mov [rcx + rax*8], rdx
        // i += 1
        self.emit(&[0x48, 0xFF, 0xC0]);
        self.emit_store_rbp(-40);
        self.emit_jmp_to(loop_head);

        let done = self.code.len();
        self.patch_rel32(jae_done, done);
        self.emit_load_rbp(-32); // return list_hdr
        self.emit_epilogue();
        (start, argc_fix, argv_fix)
    }

    /// `_rt_str_to_cstr(rdi = desc_ptr) -> rax = NUL-terminated buffer`
    fn emit_rt_str_to_cstr(&mut self, alloc_addr: usize) -> usize {
        let start = self.code.len();
        self.emit_prologue(32);
        self.emit(&[0x48, 0x89, 0xBD]);
        self.emit_i32(-8); // desc
        self.emit(&[0x48, 0x8B, 0x47, 0x08]); // len
        self.emit_store_rbp(-16);
        self.emit(&[0x48, 0xFF, 0xC0]); // len + 1
        self.emit(&[0x48, 0x89, 0xC7]);
        self.emit_call_to(alloc_addr);
        self.emit_store_rbp(-24); // dst
        self.emit(&[0x48, 0x8B, 0x95]);
        self.emit_i32(-8); // desc
        self.emit(&[0x48, 0x8B, 0x32]); // src
        self.emit(&[0x48, 0x8B, 0x4A, 0x08]); // len
        self.emit(&[0x48, 0x8B, 0xBD]);
        self.emit_i32(-24); // dst
        self.emit(&[0xFC, 0xF3, 0xA4]); // cld; rep movsb
        self.emit(&[0xC6, 0x07, 0x00]); // mov byte [rdi], 0
        self.emit_load_rbp(-24);
        self.emit_epilogue();
        start
    }

    /// `_rt_make_err_io(rdi = message_desc) -> rax = Result<_, #IoError>`
    fn emit_rt_make_err_io(&mut self, alloc_addr: usize) -> usize {
        let start = self.code.len();
        self.emit_prologue(16);
        self.emit(&[0x48, 0x89, 0xBD]);
        self.emit_i32(-8); // msg_desc
        self.emit_mov_rdi_imm64(8); // #IoError { message: string }
        self.emit_call_to(alloc_addr);
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-8);
        self.emit(&[0x48, 0x89, 0x08]); // io_err.message = msg_desc
        self.emit_store_rbp(-16); // io_err
        self.emit_mov_rdi_imm64(16); // Result { tag: 0 (Err), payload: io_err }
        self.emit_call_to(alloc_addr);
        self.emit(&[0x48, 0xC7, 0x00, 0, 0, 0, 0]);
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-16);
        self.emit(&[0x48, 0x89, 0x48, 0x08]);
        self.emit_epilogue();
        start
    }

    /// `_rt_fs_read(rdi = path_desc) -> rax = Result<string, #IoError>`
    fn emit_rt_fs_read(
        &mut self,
        alloc_addr: usize,
        str_to_cstr: usize,
        make_err_io: usize,
    ) -> (usize, usize, usize) {
        let start = self.code.len();
        self.emit_prologue(48);
        // [rbp - 8]  = fd
        // [rbp - 16] = buf
        // [rbp - 24] = cap
        // [rbp - 32] = total
        // [rbp - 40] = new_buf / desc
        self.emit_call_to(str_to_cstr); // rax = cstr
        self.emit(&[0x48, 0x89, 0xC6]); // mov rsi, rax (pathname)
        self.emit_mov_rdi_imm64(AT_FDCWD);
        self.emit_mov_rdx_imm64(O_RDONLY);
        self.emit(&[0x4D, 0x31, 0xD2]); // xor r10, r10 (mode = 0)
        self.emit_mov_rax_imm64(257); // sys_openat
        self.emit_syscall();
        self.emit(&[0x48, 0x85, 0xC0]); // test rax, rax
        let js_open_err = self.emit_jcc_placeholder(0x88);
        self.emit_store_rbp(-8); // fd

        self.emit_mov_rax_imm64(INITIAL_READ_CAP);
        self.emit_store_rbp(-24); // cap
        self.emit(&[0x48, 0x89, 0xC7]);
        self.emit_call_to(alloc_addr);
        self.emit_store_rbp(-16); // buf
        self.emit(&[0x48, 0x31, 0xC0]);
        self.emit_store_rbp(-32); // total = 0

        let read_loop = self.code.len();
        // If total == cap, double buffer
        self.emit_load_rbp(-32); // total
        self.emit(&[0x48, 0x3B, 0x85]);
        self.emit_i32(-24); // cmp total, cap
        let jb_have_space = self.emit_jcc_placeholder(0x82);
        self.emit_load_rbp(-24); // old cap
        self.emit(&[0x48, 0xD1, 0xE0]); // shl rax, 1 (new_cap)
        self.emit_store_rbp(-24);
        self.emit(&[0x48, 0x89, 0xC7]);
        self.emit_call_to(alloc_addr);
        self.emit_store_rbp(-40); // new_buf
        self.emit(&[0x48, 0x8B, 0xB5]);
        self.emit_i32(-16); // old buf
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-32); // total
        self.emit(&[0x48, 0x8B, 0xBD]);
        self.emit_i32(-40); // new_buf
        self.emit(&[0xFC, 0xF3, 0xA4]);
        self.emit_load_rbp(-40);
        self.emit_store_rbp(-16); // buf = new_buf

        let have_space = self.code.len();
        self.patch_rel32(jb_have_space, have_space);
        self.emit(&[0x48, 0x8B, 0xBD]);
        self.emit_i32(-8); // fd
        self.emit(&[0x48, 0x8B, 0xB5]);
        self.emit_i32(-16); // buf
        self.emit(&[0x48, 0x03, 0xB5]);
        self.emit_i32(-32); // + total
        self.emit(&[0x48, 0x8B, 0x95]);
        self.emit_i32(-24); // cap
        self.emit(&[0x48, 0x2B, 0x95]);
        self.emit_i32(-32); // - total
        self.emit(&[0x48, 0x31, 0xC0]); // sys_read (0)
        self.emit_syscall();
        self.emit(&[0x48, 0x85, 0xC0]);
        let js_read_err = self.emit_jcc_placeholder(0x88);
        let jz_eof = self.emit_jcc_placeholder(0x84);
        self.emit(&[0x48, 0x01, 0x85]);
        self.emit_i32(-32); // total += n
        self.emit_jmp_to(read_loop);

        let eof = self.code.len();
        self.patch_rel32(jz_eof, eof);
        self.emit(&[0x48, 0x8B, 0xBD]);
        self.emit_i32(-8); // fd
        self.emit_mov_rax_imm64(3); // sys_close
        self.emit_syscall();
        // alloc string descriptor
        self.emit_mov_rdi_imm64(16);
        self.emit_call_to(alloc_addr);
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-16); // buf
        self.emit(&[0x48, 0x89, 0x08]);
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-32); // total
        self.emit(&[0x48, 0x89, 0x48, 0x08]);
        self.emit_store_rbp(-40); // desc
        // Ok(desc)
        self.emit_mov_rdi_imm64(16);
        self.emit_call_to(alloc_addr);
        self.emit_mov_rcx_imm64(1);
        self.emit(&[0x48, 0x89, 0x08]);
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-40);
        self.emit(&[0x48, 0x89, 0x48, 0x08]);
        self.emit_epilogue();

        let open_err = self.code.len();
        self.patch_rel32(js_open_err, open_err);
        let open_err_fix = self.emit_mov_rdi_imm64_placeholder();
        self.emit_call_to(make_err_io);
        self.emit_epilogue();

        let read_err = self.code.len();
        self.patch_rel32(js_read_err, read_err);
        self.emit(&[0x48, 0x8B, 0xBD]);
        self.emit_i32(-8);
        self.emit_mov_rax_imm64(3); // sys_close
        self.emit_syscall();
        let read_err_fix = self.emit_mov_rdi_imm64_placeholder();
        self.emit_call_to(make_err_io);
        self.emit_epilogue();
        (start, open_err_fix, read_err_fix)
    }

    /// `_rt_fs_write_raw(rdi = path_desc, rsi = data_ptr, rdx = data_len) -> rax = Result<unit, #IoError>`
    fn emit_rt_fs_write_raw(
        &mut self,
        alloc_addr: usize,
        str_to_cstr: usize,
        make_err_io: usize,
    ) -> (usize, usize, usize) {
        let start = self.code.len();
        self.emit_prologue(48);
        // [rbp - 8]  = data_ptr
        // [rbp - 16] = data_len
        // [rbp - 24] = fd
        // [rbp - 32] = written
        self.emit(&[0x48, 0x89, 0xB5]);
        self.emit_i32(-8);
        self.emit(&[0x48, 0x89, 0x95]);
        self.emit_i32(-16);
        self.emit_call_to(str_to_cstr);
        self.emit(&[0x48, 0x89, 0xC6]); // rsi = pathname
        self.emit_mov_rdi_imm64(AT_FDCWD);
        self.emit_mov_rdx_imm64(O_WRONLY_CREAT_TRUNC_NOFOLLOW);
        self.emit(&[0x41, 0xBA]);
        self.emit_i32(FILE_MODE_0644 as i32); // mov r10d, 0644
        self.emit_mov_rax_imm64(257); // sys_openat
        self.emit_syscall();
        self.emit(&[0x48, 0x85, 0xC0]);
        let js_open_err = self.emit_jcc_placeholder(0x88);
        self.emit_store_rbp(-24); // fd
        self.emit(&[0x48, 0x31, 0xC0]);
        self.emit_store_rbp(-32); // written = 0

        let write_loop = self.code.len();
        self.emit_load_rbp(-32); // written
        self.emit(&[0x48, 0x3B, 0x85]);
        self.emit_i32(-16); // cmp written, data_len
        let jae_done = self.emit_jcc_placeholder(0x83);
        self.emit(&[0x48, 0x8B, 0xBD]);
        self.emit_i32(-24); // fd
        self.emit(&[0x48, 0x8B, 0xB5]);
        self.emit_i32(-8); // data_ptr
        self.emit(&[0x48, 0x03, 0xB5]);
        self.emit_i32(-32); // + written
        self.emit(&[0x48, 0x8B, 0x95]);
        self.emit_i32(-16); // data_len
        self.emit(&[0x48, 0x2B, 0x95]);
        self.emit_i32(-32); // - written
        self.emit_mov_rax_imm64(1); // sys_write
        self.emit_syscall();
        self.emit(&[0x48, 0x85, 0xC0]);
        let js_write_err = self.emit_jcc_placeholder(0x88);
        self.emit(&[0x48, 0x01, 0x85]);
        self.emit_i32(-32); // written += n
        self.emit_jmp_to(write_loop);

        let done = self.code.len();
        self.patch_rel32(jae_done, done);
        self.emit(&[0x48, 0x8B, 0xBD]);
        self.emit_i32(-24);
        self.emit_mov_rax_imm64(3); // sys_close
        self.emit_syscall();
        // Ok(unit)
        self.emit_mov_rdi_imm64(16);
        self.emit_call_to(alloc_addr);
        self.emit_mov_rcx_imm64(1);
        self.emit(&[0x48, 0x89, 0x08]);
        self.emit(&[0x48, 0xC7, 0x40, 0x08, 0, 0, 0, 0]);
        self.emit_epilogue();

        let open_err = self.code.len();
        self.patch_rel32(js_open_err, open_err);
        let open_err_fix = self.emit_mov_rdi_imm64_placeholder();
        self.emit_call_to(make_err_io);
        self.emit_epilogue();

        let write_err = self.code.len();
        self.patch_rel32(js_write_err, write_err);
        self.emit(&[0x48, 0x8B, 0xBD]);
        self.emit_i32(-24);
        self.emit_mov_rax_imm64(3); // sys_close
        self.emit_syscall();
        let write_err_fix = self.emit_mov_rdi_imm64_placeholder();
        self.emit_call_to(make_err_io);
        self.emit_epilogue();
        (start, open_err_fix, write_err_fix)
    }

    /// `_rt_fs_write_bytes(rdi = path_desc, rsi = list_int) -> rax = Result<unit, #IoError>`
    fn emit_rt_fs_write_bytes(
        &mut self,
        alloc_addr: usize,
        fs_write_raw: usize,
        make_err_io: usize,
    ) -> (usize, usize) {
        let start = self.code.len();
        self.emit_prologue(32);
        // [rbp - 8]  = path_desc
        // [rbp - 16] = list_ptr
        // [rbp - 24] = len
        // [rbp - 32] = byte_buf
        self.emit(&[0x48, 0x89, 0xBD]);
        self.emit_i32(-8);
        self.emit(&[0x48, 0x89, 0xB5]);
        self.emit_i32(-16);
        self.emit(&[0x48, 0x8B, 0x46, 0x08]); // len
        self.emit_store_rbp(-24);
        self.emit(&[0x48, 0x89, 0xC7]);
        self.emit_call_to(alloc_addr);
        self.emit_store_rbp(-32);

        // Validate 0..=255 and pack bytes
        self.emit(&[0x48, 0x8B, 0x95]);
        self.emit_i32(-16); // list_ptr
        self.emit(&[0x48, 0x8B, 0x32]); // data_ptr
        self.emit(&[0x48, 0x8B, 0xBD]);
        self.emit_i32(-32); // byte_buf
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-24); // len
        self.emit(&[0x4D, 0x31, 0xC0]); // xor r8, r8 (idx)
        let loop_head = self.code.len();
        self.emit(&[0x49, 0x39, 0xC8]); // cmp r8, rcx
        let jae_write = self.emit_jcc_placeholder(0x83);
        self.emit(&[0x4A, 0x8B, 0x04, 0xC6]); // mov rax, [rsi + r8*8]
        self.emit(&[0x48, 0x85, 0xC0]); // test rax, rax
        let js_bad_byte = self.emit_jcc_placeholder(0x88);
        self.emit(&[0x48, 0x3D, 0xFF, 0x00, 0x00, 0x00]); // cmp rax, 255
        let ja_bad_byte = self.emit_jcc_placeholder(0x87);
        self.emit(&[0x42, 0x88, 0x04, 0x07]); // mov [rdi + r8], al
        self.emit(&[0x49, 0xFF, 0xC0]); // inc r8
        self.emit_jmp_to(loop_head);

        let do_write = self.code.len();
        self.patch_rel32(jae_write, do_write);
        self.emit(&[0x48, 0x8B, 0xBD]);
        self.emit_i32(-8); // path_desc
        self.emit(&[0x48, 0x8B, 0xB5]);
        self.emit_i32(-32); // byte_buf
        self.emit(&[0x48, 0x8B, 0x95]);
        self.emit_i32(-24); // len
        self.emit_call_to(fs_write_raw);
        self.emit_epilogue();

        let bad_byte = self.code.len();
        self.patch_rel32(js_bad_byte, bad_byte);
        self.patch_rel32(ja_bad_byte, bad_byte);
        let bad_byte_fix = self.emit_mov_rdi_imm64_placeholder();
        self.emit_call_to(make_err_io);
        self.emit_epilogue();
        (start, bad_byte_fix)
    }

    /// `_rt_write_bool(rdi = 0|1)` -> writes `"true\n"` or `"false\n"` to stdout
    fn emit_rt_write_bool(&mut self) -> usize {
        let start = self.code.len();
        self.emit(&[0x48, 0x85, 0xFF]); // test rdi, rdi
        let jz_false = self.emit_jcc_placeholder(0x84);
        self.emit_mov_rax_imm64(u64::from_le_bytes(*b"true\n\0\0\0"));
        self.emit_u8(0x50); // push rax
        self.emit(&[0x48, 0x89, 0xE6]); // mov rsi, rsp
        self.emit_mov_rdx_imm64(5);
        self.emit_mov_rdi_imm64(1);
        self.emit_mov_rax_imm64(1);
        self.emit_syscall();
        self.emit_u8(0x58); // pop rax
        self.emit_ret();

        let false_label = self.code.len();
        self.patch_rel32(jz_false, false_label);
        self.emit_mov_rax_imm64(u64::from_le_bytes(*b"false\n\0\0"));
        self.emit_u8(0x50); // push rax
        self.emit(&[0x48, 0x89, 0xE6]); // mov rsi, rsp
        self.emit_mov_rdx_imm64(6);
        self.emit_mov_rdi_imm64(1);
        self.emit_mov_rax_imm64(1);
        self.emit_syscall();
        self.emit_u8(0x58); // pop rax
        self.emit_ret();
        start
    }

    /// `_rt_write_int(rdi = signed i64)` -> converts signed 64-bit integer to decimal + `\n`
    fn emit_rt_write_int(&mut self) -> usize {
        let start = self.code.len();
        self.emit_prologue(32);
        self.emit(&[0x48, 0x89, 0xE6]); // mov rsi, rsp
        self.emit(&[0x48, 0x83, 0xC6, 0x1F]); // add rsi, 31
        self.emit(&[0xC6, 0x06, b'\n']);
        self.emit(&[0x41, 0xB8, 0, 0, 0, 0]); // r8d = 0
        self.emit(&[0x48, 0x89, 0xF8]); // mov rax, rdi
        self.emit(&[0x48, 0x85, 0xC0]);
        let jge_pos = self.emit_jcc_placeholder(0x8D);
        self.emit(&[0x41, 0xB8, 1, 0, 0, 0]);
        self.emit(&[0x48, 0xF7, 0xD8]); // neg rax
        let positive = self.code.len();
        self.patch_rel32(jge_pos, positive);
        self.emit_mov_rcx_imm64(10);
        let loop_head = self.code.len();
        self.emit(&[0x48, 0x31, 0xD2]);
        self.emit(&[0x48, 0xF7, 0xF1]);
        self.emit(&[0x80, 0xC2, b'0']);
        self.emit(&[0x48, 0xFF, 0xCE]);
        self.emit(&[0x88, 0x16]);
        self.emit(&[0x48, 0x85, 0xC0]);
        self.emit_jcc_to(0x85, loop_head);
        self.emit(&[0x45, 0x85, 0xC0]);
        let jz_write = self.emit_jcc_placeholder(0x84);
        self.emit(&[0x48, 0xFF, 0xCE]);
        self.emit(&[0xC6, 0x06, b'-']);
        let do_write = self.code.len();
        self.patch_rel32(jz_write, do_write);
        self.emit(&[0x48, 0x89, 0xEA]);
        self.emit(&[0x48, 0x29, 0xF2]);
        self.emit_mov_rdi_imm64(1);
        self.emit_mov_rax_imm64(1);
        self.emit_syscall();
        self.emit_epilogue();
        start
    }

    /// `_rt_str_cmp(rdi = desc_a, rsi = desc_b) -> rax = -1 | 0 | 1` (UTF-8 byte order)
    fn emit_rt_str_cmp(&mut self) -> usize {
        let start = self.code.len();
        self.emit(&[0x4C, 0x8B, 0x07]); // mov r8, [rdi] (ptr_a)
        self.emit(&[0x4C, 0x8B, 0x4F, 0x08]); // mov r9, [rdi + 8] (len_a)
        self.emit(&[0x4C, 0x8B, 0x16]); // mov r10, [rsi] (ptr_b)
        self.emit(&[0x4C, 0x8B, 0x5E, 0x08]); // mov r11, [rsi + 8] (len_b)
        // min_len = rcx
        self.emit(&[0x4C, 0x89, 0xC9]); // mov rcx, r9
        self.emit(&[0x4D, 0x39, 0xD9]); // cmp r9, r11
        let jbe_min = self.emit_jcc_placeholder(0x86);
        self.emit(&[0x4C, 0x89, 0xD9]); // mov rcx, r11
        let min_done = self.code.len();
        self.patch_rel32(jbe_min, min_done);

        self.emit(&[0x48, 0x31, 0xD2]); // xor rdx, rdx (i = 0)
        let loop_head = self.code.len();
        self.emit(&[0x48, 0x39, 0xCA]); // cmp rdx, rcx
        let jae_prefix = self.emit_jcc_placeholder(0x83);
        self.emit(&[0x41, 0x0F, 0xB6, 0x04, 0x10]); // movzx eax, byte [r8 + rdx]
        self.emit(&[0x41, 0x0F, 0xB6, 0x34, 0x12]); // movzx esi, byte [r10 + rdx]
        self.emit(&[0x39, 0xF0]); // cmp eax, esi
        let jb_lt = self.emit_jcc_placeholder(0x82);
        let ja_gt = self.emit_jcc_placeholder(0x87);
        self.emit(&[0x48, 0xFF, 0xC2]); // inc rdx
        self.emit_jmp_to(loop_head);

        let prefix = self.code.len();
        self.patch_rel32(jae_prefix, prefix);
        self.emit(&[0x4D, 0x39, 0xD9]); // cmp r9, r11
        let jb_lt2 = self.emit_jcc_placeholder(0x82);
        let ja_gt2 = self.emit_jcc_placeholder(0x87);
        self.emit(&[0x48, 0x31, 0xC0]); // xor rax, rax (0)
        self.emit_ret();

        let lt = self.code.len();
        self.patch_rel32(jb_lt, lt);
        self.patch_rel32(jb_lt2, lt);
        self.emit_mov_rax_imm64((-1i64) as u64);
        self.emit_ret();

        let gt = self.code.len();
        self.patch_rel32(ja_gt, gt);
        self.patch_rel32(ja_gt2, gt);
        self.emit_mov_rax_imm64(1);
        self.emit_ret();
        start
    }

    /// `_rt_map_find(rdi = map_ptr, rsi = key_desc) -> rax = index or -1`
    fn emit_rt_map_find(&mut self, str_cmp: usize) -> usize {
        let start = self.code.len();
        self.emit_prologue(32);
        // [rbp - 8]  = entries_ptr
        // [rbp - 16] = len
        // [rbp - 24] = key_desc
        // [rbp - 32] = i
        self.emit(&[0x48, 0x8B, 0x07]); // mov rax, [rdi]
        self.emit_store_rbp(-8);
        self.emit(&[0x48, 0x8B, 0x47, 0x08]); // mov rax, [rdi + 8]
        self.emit_store_rbp(-16);
        self.emit(&[0x48, 0x89, 0xB5]);
        self.emit_i32(-24);
        self.emit(&[0x48, 0x31, 0xC0]);
        self.emit_store_rbp(-32);

        let loop_head = self.code.len();
        self.emit_load_rbp(-32); // i
        self.emit(&[0x48, 0x3B, 0x85]);
        self.emit_i32(-16); // cmp i, len
        let jae_not_found = self.emit_jcc_placeholder(0x83);
        self.emit(&[0x48, 0xC1, 0xE0, 0x04]); // i * 16
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-8); // entries_ptr
        self.emit(&[0x48, 0x8B, 0x3C, 0x01]); // rdi = entries[i].key
        self.emit(&[0x48, 0x8B, 0xB5]);
        self.emit_i32(-24); // rsi = key_desc
        self.emit_call_to(str_cmp);
        self.emit(&[0x48, 0x85, 0xC0]);
        let jz_found = self.emit_jcc_placeholder(0x84);
        self.emit_load_rbp(-32);
        self.emit(&[0x48, 0xFF, 0xC0]);
        self.emit_store_rbp(-32);
        self.emit_jmp_to(loop_head);

        let found = self.code.len();
        self.patch_rel32(jz_found, found);
        self.emit_load_rbp(-32);
        self.emit_epilogue();

        let not_found = self.code.len();
        self.patch_rel32(jae_not_found, not_found);
        self.emit_mov_rax_imm64((-1i64) as u64);
        self.emit_epilogue();
        start
    }

    /// `_rt_map_get_or(rdi = map_ptr, rsi = key_desc, rdx = default_val) -> rax = val`
    fn emit_rt_map_get_or(&mut self, map_find: usize) -> usize {
        let start = self.code.len();
        self.emit_prologue(16);
        self.emit(&[0x48, 0x89, 0xBD]);
        self.emit_i32(-8); // map_ptr
        self.emit(&[0x48, 0x89, 0x95]);
        self.emit_i32(-16); // default_val
        self.emit_call_to(map_find);
        self.emit(&[0x48, 0x85, 0xC0]);
        let js_miss = self.emit_jcc_placeholder(0x88);
        self.emit(&[0x48, 0xC1, 0xE0, 0x04]); // idx * 16
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-8); // map_ptr
        self.emit(&[0x48, 0x8B, 0x09]); // entries_ptr
        self.emit(&[0x48, 0x8B, 0x44, 0x01, 0x08]); // entries[idx].val
        self.emit_epilogue();

        let miss = self.code.len();
        self.patch_rel32(js_miss, miss);
        self.emit_load_rbp(-16);
        self.emit_epilogue();
        start
    }

    /// `_rt_map_put(rdi = map_ptr, rsi = key_desc, rdx = val) -> rax = new_map_ptr`
    fn emit_rt_map_put(&mut self, alloc_addr: usize, str_cmp: usize) -> usize {
        let start = self.code.len();
        self.emit_prologue(64);
        // [rbp - 8]  = old_entries
        // [rbp - 16] = old_len
        // [rbp - 24] = key_desc
        // [rbp - 32] = val
        // [rbp - 40] = pos
        // [rbp - 48] = new_buf
        // [rbp - 56] = new_hdr
        self.emit(&[0x48, 0x8B, 0x07]);
        self.emit_store_rbp(-8);
        self.emit(&[0x48, 0x8B, 0x47, 0x08]);
        self.emit_store_rbp(-16);
        self.emit(&[0x48, 0x89, 0xB5]);
        self.emit_i32(-24);
        self.emit(&[0x48, 0x89, 0x95]);
        self.emit_i32(-32);
        self.emit(&[0x48, 0x31, 0xC0]);
        self.emit_store_rbp(-40); // pos = 0

        let search_loop = self.code.len();
        self.emit_load_rbp(-40); // pos
        self.emit(&[0x48, 0x3B, 0x85]);
        self.emit_i32(-16); // cmp pos, old_len
        let jae_insert = self.emit_jcc_placeholder(0x83);
        self.emit(&[0x48, 0xC1, 0xE0, 0x04]); // pos * 16
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-8); // old_entries
        self.emit(&[0x48, 0x8B, 0x3C, 0x01]); // rdi = old_entries[pos].key
        self.emit(&[0x48, 0x8B, 0xB5]);
        self.emit_i32(-24); // rsi = key_desc
        self.emit_call_to(str_cmp);
        self.emit(&[0x48, 0x85, 0xC0]);
        let jz_replace = self.emit_jcc_placeholder(0x84);
        let jg_insert = self.emit_jcc_placeholder(0x8F);
        self.emit_load_rbp(-40);
        self.emit(&[0x48, 0xFF, 0xC0]);
        self.emit_store_rbp(-40);
        self.emit_jmp_to(search_loop);

        // Replace existing entry at pos
        let replace = self.code.len();
        self.patch_rel32(jz_replace, replace);
        self.emit_load_rbp(-16); // old_len
        self.emit(&[0x48, 0xC1, 0xE0, 0x04]); // * 16
        self.emit(&[0x48, 0x89, 0xC7]);
        self.emit_call_to(alloc_addr);
        self.emit_store_rbp(-48); // new_buf
        self.emit_mov_rdi_imm64(16);
        self.emit_call_to(alloc_addr);
        self.emit_store_rbp(-56); // new_hdr
        // copy old_len * 16 bytes
        self.emit(&[0x48, 0x8B, 0xB5]);
        self.emit_i32(-8); // old_entries
        self.emit(&[0x48, 0x8B, 0xBD]);
        self.emit_i32(-48); // new_buf
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-16); // old_len
        self.emit(&[0x48, 0xC1, 0xE1, 0x04]); // * 16
        self.emit(&[0xFC, 0xF3, 0xA4]);
        // overwrite val at pos
        self.emit_load_rbp(-40);
        self.emit(&[0x48, 0xC1, 0xE0, 0x04]);
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-48); // new_buf
        self.emit(&[0x48, 0x8B, 0x95]);
        self.emit_i32(-32); // val
        self.emit(&[0x48, 0x89, 0x54, 0x01, 0x08]); // new_buf[pos].val = val
        // header
        self.emit_load_rbp(-56);
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-48);
        self.emit(&[0x48, 0x89, 0x08]);
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-16);
        self.emit(&[0x48, 0x89, 0x48, 0x08]);
        self.emit_epilogue();

        // Insert new entry at pos
        let insert = self.code.len();
        self.patch_rel32(jae_insert, insert);
        self.patch_rel32(jg_insert, insert);
        self.emit_load_rbp(-16); // old_len
        self.emit(&[0x48, 0xFF, 0xC0]); // old_len + 1
        self.emit(&[0x48, 0xC1, 0xE0, 0x04]); // * 16
        self.emit(&[0x48, 0x89, 0xC7]);
        self.emit_call_to(alloc_addr);
        self.emit_store_rbp(-48); // new_buf
        self.emit_mov_rdi_imm64(16);
        self.emit_call_to(alloc_addr);
        self.emit_store_rbp(-56); // new_hdr
        // copy prefix [0..pos]
        self.emit(&[0x48, 0x8B, 0xB5]);
        self.emit_i32(-8); // old_entries
        self.emit(&[0x48, 0x8B, 0xBD]);
        self.emit_i32(-48); // new_buf
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-40); // pos
        self.emit(&[0x48, 0xC1, 0xE1, 0x04]); // * 16
        self.emit(&[0xFC, 0xF3, 0xA4]);
        // write [key_desc, val] at rdi (new_buf + pos * 16)
        self.emit(&[0x48, 0x8B, 0x85]);
        self.emit_i32(-24);
        self.emit(&[0x48, 0x89, 0x07]); // [rdi] = key_desc
        self.emit(&[0x48, 0x8B, 0x85]);
        self.emit_i32(-32);
        self.emit(&[0x48, 0x89, 0x47, 0x08]); // [rdi + 8] = val
        self.emit(&[0x48, 0x83, 0xC7, 0x10]); // rdi += 16
        // copy suffix [pos..old_len] (rsi already points to old_entries + pos * 16)
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-16); // old_len
        self.emit(&[0x48, 0x2B, 0x8D]);
        self.emit_i32(-40); // - pos
        self.emit(&[0x48, 0xC1, 0xE1, 0x04]); // * 16
        self.emit(&[0xF3, 0xA4]);
        // header
        self.emit_load_rbp(-56);
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-48);
        self.emit(&[0x48, 0x89, 0x08]);
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-16);
        self.emit(&[0x48, 0xFF, 0xC1]); // old_len + 1
        self.emit(&[0x48, 0x89, 0x48, 0x08]);
        self.emit_epilogue();
        start
    }

    /// `_rt_list_extend(rdi = list_a, rsi = list_b) -> rax = new_list`
    fn emit_rt_list_extend(&mut self, alloc_addr: usize) -> usize {
        let start = self.code.len();
        self.emit_prologue(48);
        self.emit(&[0x48, 0x89, 0xBD]);
        self.emit_i32(-8); // list_a
        self.emit(&[0x48, 0x89, 0xB5]);
        self.emit_i32(-16); // list_b
        self.emit(&[0x48, 0x8B, 0x47, 0x08]); // len_a
        self.emit(&[0x48, 0x03, 0x46, 0x08]); // + len_b
        self.emit_store_rbp(-24); // total_len
        self.emit(&[0x48, 0x83, 0xC0, 0x02]); // + 2 prefix words
        self.emit(&[0x48, 0xC1, 0xE0, 0x03]); // * 8
        self.emit(&[0x48, 0x89, 0xC7]);
        self.emit_call_to(alloc_addr);
        self.emit(&[0x48, 0x8B, 0x4D, 0xE8]); // total_len
        self.emit(&[0x48, 0x89, 0x08]); // cap
        self.emit(&[0x48, 0x89, 0x48, 0x08]); // filled
        self.emit(&[0x48, 0x83, 0xC0, 0x10]); // dst = buf + 16
        self.emit_store_rbp(-32); // dst
        self.emit_mov_rdi_imm64(16);
        self.emit_call_to(alloc_addr);
        self.emit_store_rbp(-40); // hdr
        // copy list_a
        self.emit(&[0x48, 0x8B, 0x95]);
        self.emit_i32(-8);
        self.emit(&[0x48, 0x8B, 0x32]); // data_a
        self.emit(&[0x48, 0x8B, 0x4A, 0x08]); // len_a
        self.emit(&[0x48, 0xC1, 0xE1, 0x03]);
        self.emit(&[0x48, 0x8B, 0xBD]);
        self.emit_i32(-32);
        self.emit(&[0xFC, 0xF3, 0xA4]);
        // copy list_b
        self.emit(&[0x48, 0x8B, 0x95]);
        self.emit_i32(-16);
        self.emit(&[0x48, 0x8B, 0x32]); // data_b
        self.emit(&[0x48, 0x8B, 0x4A, 0x08]); // len_b
        self.emit(&[0x48, 0xC1, 0xE1, 0x03]);
        self.emit(&[0xF3, 0xA4]);
        // header
        self.emit_load_rbp(-40);
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-32);
        self.emit(&[0x48, 0x89, 0x08]);
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-24);
        self.emit(&[0x48, 0x89, 0x48, 0x08]);
        self.emit_epilogue();
        start
    }

    /// `_rt_int_to_str(rdi = signed i64) -> rax = string_desc`
    fn emit_rt_int_to_str(&mut self, alloc_addr: usize) -> usize {
        let start = self.code.len();
        self.emit_prologue(64);
        // [rbp - 32 .. rbp] is the 32-byte scratch digit buffer
        // [rbp - 40] = start_ptr
        // [rbp - 48] = str_len
        // [rbp - 56] = heap_buf
        self.emit(&[0x48, 0x89, 0xEE]); // mov rsi, rbp (one past end of scratch buffer)
        self.emit(&[0x41, 0xB8, 0, 0, 0, 0]); // r8d = 0 (neg flag)
        self.emit(&[0x48, 0x89, 0xF8]); // mov rax, rdi
        self.emit(&[0x48, 0x85, 0xC0]);
        let jge_pos = self.emit_jcc_placeholder(0x8D);
        self.emit(&[0x41, 0xB8, 1, 0, 0, 0]); // neg = 1
        self.emit(&[0x48, 0xF7, 0xD8]); // neg rax (unsigned magnitude works for i64::MIN!)
        let positive = self.code.len();
        self.patch_rel32(jge_pos, positive);
        self.emit_mov_rcx_imm64(10);
        let loop_head = self.code.len();
        self.emit(&[0x48, 0x31, 0xD2]);
        self.emit(&[0x48, 0xF7, 0xF1]); // unsigned div 10
        self.emit(&[0x80, 0xC2, b'0']);
        self.emit(&[0x48, 0xFF, 0xCE]);
        self.emit(&[0x88, 0x16]);
        self.emit(&[0x48, 0x85, 0xC0]);
        self.emit_jcc_to(0x85, loop_head);
        self.emit(&[0x45, 0x85, 0xC0]);
        let jz_done_fmt = self.emit_jcc_placeholder(0x84);
        self.emit(&[0x48, 0xFF, 0xCE]);
        self.emit(&[0xC6, 0x06, b'-']);
        let done_fmt = self.code.len();
        self.patch_rel32(jz_done_fmt, done_fmt);
        // start_ptr = rsi, str_len = rbp - rsi
        self.emit(&[0x48, 0x89, 0xB5]);
        self.emit_i32(-40);
        self.emit(&[0x48, 0x89, 0xEA]); // mov rdx, rbp
        self.emit(&[0x48, 0x29, 0xF2]); // sub rdx, rsi
        self.emit(&[0x48, 0x89, 0x95]);
        self.emit_i32(-48);
        self.emit(&[0x48, 0x89, 0xD7]); // rdi = str_len
        self.emit_call_to(alloc_addr);
        self.emit_store_rbp(-56);
        self.emit(&[0x48, 0x8B, 0xB5]);
        self.emit_i32(-40);
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-48);
        self.emit(&[0x48, 0x89, 0xC7]); // rdi = heap_buf
        self.emit(&[0xFC, 0xF3, 0xA4]);
        self.emit_mov_rdi_imm64(16);
        self.emit_call_to(alloc_addr);
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-56);
        self.emit(&[0x48, 0x89, 0x08]);
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-48);
        self.emit(&[0x48, 0x89, 0x48, 0x08]);
        self.emit_epilogue();
        start
    }

    /// `_rt_str_to_int(rdi = desc_ptr) -> rax = Result<int, #ParseError>`
    fn emit_rt_str_to_int(&mut self, alloc_addr: usize) -> (usize, usize) {
        let start = self.code.len();
        self.emit_prologue(32);
        // [rbp - 8]  = ptr
        // [rbp - 16] = len
        // [rbp - 24] = parsed value
        self.emit(&[0x48, 0x8B, 0x37]); // rsi = ptr
        self.emit(&[0x48, 0x8B, 0x4F, 0x08]); // rcx = len
        self.emit(&[0x48, 0x85, 0xC9]); // test rcx, rcx
        let jz_err = self.emit_jcc_placeholder(0x84);
        self.emit(&[0x45, 0x31, 0xC0]); // r8d = 0 (neg flag)
        self.emit(&[0x48, 0x31, 0xD2]); // rdx = 0 (index)
        // Check leading '-' or '+'
        self.emit(&[0x0F, 0xB6, 0x06]); // movzx eax, byte [rsi]
        self.emit(&[0x3C, b'-']);
        let jne_check_plus = self.emit_jcc_placeholder(0x85);
        self.emit(&[0x41, 0xB8, 1, 0, 0, 0]); // neg = 1
        self.emit(&[0x48, 0xFF, 0xC2]); // i = 1
        let jmp_after_sign = self.emit_jmp_placeholder();

        let check_plus = self.code.len();
        self.patch_rel32(jne_check_plus, check_plus);
        self.emit(&[0x3C, b'+']);
        let jne_after_sign = self.emit_jcc_placeholder(0x85);
        self.emit(&[0x48, 0xFF, 0xC2]); // i = 1

        let after_sign = self.code.len();
        self.patch_rel32(jmp_after_sign, after_sign);
        self.patch_rel32(jne_after_sign, after_sign);
        // Require at least one digit
        self.emit(&[0x48, 0x39, 0xCA]); // cmp rdx, rcx
        let jae_err1 = self.emit_jcc_placeholder(0x83);

        self.emit(&[0x48, 0x31, 0xC0]); // rax = acc = 0
        self.emit(&[0x49, 0xB9]); // mov r9, 10
        self.emit_u64(10);
        let loop_head = self.code.len();
        self.emit(&[0x48, 0x39, 0xCA]); // cmp rdx, rcx
        let jae_digits_done = self.emit_jcc_placeholder(0x83);
        self.emit(&[0x44, 0x0F, 0xB6, 0x14, 0x16]); // movzx r10d, byte [rsi + rdx]
        self.emit(&[0x41, 0x80, 0xEA, b'0']); // sub r10b, '0'
        self.emit(&[0x41, 0x80, 0xFA, 9]); // cmp r10b, 9
        let ja_err2 = self.emit_jcc_placeholder(0x87);
        // acc = acc * 10 + digit (overflow checked)
        self.emit(&[0x52]); // push rdx (preserve index across mul)
        self.emit(&[0x49, 0xF7, 0xE1]); // mul r9 (rdx:rax = rax * 10)
        let jc_err3 = self.emit_jcc_placeholder(0x82);
        self.emit(&[0x4C, 0x01, 0xD0]); // add rax, r10
        let jc_err4 = self.emit_jcc_placeholder(0x82);
        self.emit(&[0x5A]); // pop rdx
        self.emit(&[0x48, 0xFF, 0xC2]); // inc rdx
        self.emit_jmp_to(loop_head);

        let digits_done = self.code.len();
        self.patch_rel32(jae_digits_done, digits_done);
        self.emit(&[0x45, 0x85, 0xC0]); // test r8d, r8d
        let jnz_neg = self.emit_jcc_placeholder(0x85);
        // Positive: must be <= i64::MAX
        self.emit(&[0x49, 0xBA]); // mov r10, i64::MAX
        self.emit_u64(i64::MAX as u64);
        self.emit(&[0x4C, 0x39, 0xD0]); // cmp rax, r10
        let ja_err5 = self.emit_jcc_placeholder(0x87);
        let jmp_ok = self.emit_jmp_placeholder();

        let neg_branch = self.code.len();
        self.patch_rel32(jnz_neg, neg_branch);
        // Negative: magnitude must be <= 2^63
        self.emit(&[0x49, 0xBA]); // mov r10, 0x8000_0000_0000_0000
        self.emit_u64(i64::MIN as u64);
        self.emit(&[0x4C, 0x39, 0xD0]); // cmp rax, r10
        let ja_err6 = self.emit_jcc_placeholder(0x87);
        self.emit(&[0x48, 0xF7, 0xD8]); // neg rax

        let ok = self.code.len();
        self.patch_rel32(jmp_ok, ok);
        self.emit_store_rbp(-24);
        self.emit_mov_rdi_imm64(16);
        self.emit_call_to(alloc_addr);
        self.emit_mov_rcx_imm64(1); // Ok
        self.emit(&[0x48, 0x89, 0x08]);
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-24);
        self.emit(&[0x48, 0x89, 0x48, 0x08]);
        self.emit_epilogue();

        let err_pop = self.code.len();
        self.patch_rel32(jc_err3, err_pop);
        self.patch_rel32(jc_err4, err_pop);
        self.emit(&[0x5A]); // clean pushed rdx

        let err = self.code.len();
        self.patch_rel32(jz_err, err);
        self.patch_rel32(jae_err1, err);
        self.patch_rel32(ja_err2, err);
        self.patch_rel32(ja_err5, err);
        self.patch_rel32(ja_err6, err);
        // Allocate #ParseError { message: string }
        self.emit_mov_rdi_imm64(8);
        self.emit_call_to(alloc_addr);
        let err_msg_fix = self.emit_mov_rcx_imm64_placeholder();
        self.emit(&[0x48, 0x89, 0x08]);
        self.emit_store_rbp(-24);
        self.emit_mov_rdi_imm64(16);
        self.emit_call_to(alloc_addr);
        self.emit(&[0x48, 0xC7, 0x00, 0, 0, 0, 0]); // Err
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-24);
        self.emit(&[0x48, 0x89, 0x48, 0x08]);
        self.emit_epilogue();
        (start, err_msg_fix)
    }

    fn emit_mov_rcx_imm64_placeholder(&mut self) -> usize {
        self.emit(&[0x48, 0xB9]);
        let pos = self.code.len();
        self.emit_u64(0);
        pos
    }

    /// `_rt_str_starts_with(rdi = haystack_desc, rsi = prefix_desc) -> rax = 0|1`
    fn emit_rt_str_starts_with(&mut self) -> usize {
        let start = self.code.len();
        self.emit(&[0x48, 0x8B, 0x4E, 0x08]); // rcx = prefix.len
        self.emit(&[0x48, 0x3B, 0x4F, 0x08]); // cmp rcx, haystack.len
        let ja_false = self.emit_jcc_placeholder(0x87);
        self.emit(&[0x48, 0x8B, 0x3F]); // rdi = haystack.ptr
        self.emit(&[0x48, 0x8B, 0x36]); // rsi = prefix.ptr
        self.emit(&[0x48, 0x85, 0xC9]);
        let jz_true = self.emit_jcc_placeholder(0x84);
        self.emit(&[0xFC, 0xF3, 0xA6]); // cld; repe cmpsb
        let jne_false = self.emit_jcc_placeholder(0x85);
        let ret_true = self.code.len();
        self.patch_rel32(jz_true, ret_true);
        self.emit_mov_rax_imm64(1);
        self.emit_ret();
        let ret_false = self.code.len();
        self.patch_rel32(ja_false, ret_false);
        self.patch_rel32(jne_false, ret_false);
        self.emit(&[0x48, 0x31, 0xC0]);
        self.emit_ret();
        start
    }

    /// `_rt_str_ends_with(rdi = haystack_desc, rsi = suffix_desc) -> rax = 0|1`
    fn emit_rt_str_ends_with(&mut self) -> usize {
        let start = self.code.len();
        self.emit(&[0x48, 0x8B, 0x4E, 0x08]); // rcx = suffix.len
        self.emit(&[0x48, 0x8B, 0x57, 0x08]); // rdx = haystack.len
        self.emit(&[0x48, 0x39, 0xD1]); // cmp rcx, rdx
        let ja_false = self.emit_jcc_placeholder(0x87);
        self.emit(&[0x48, 0x29, 0xCA]); // rdx = haystack.len - suffix.len
        self.emit(&[0x48, 0x8B, 0x3F]); // rdi = haystack.ptr
        self.emit(&[0x48, 0x01, 0xD7]); // rdi += rdx
        self.emit(&[0x48, 0x8B, 0x36]); // rsi = suffix.ptr
        self.emit(&[0x48, 0x85, 0xC9]);
        let jz_true = self.emit_jcc_placeholder(0x84);
        self.emit(&[0xFC, 0xF3, 0xA6]); // cld; repe cmpsb
        let jne_false = self.emit_jcc_placeholder(0x85);
        let ret_true = self.code.len();
        self.patch_rel32(jz_true, ret_true);
        self.emit_mov_rax_imm64(1);
        self.emit_ret();
        let ret_false = self.code.len();
        self.patch_rel32(ja_false, ret_false);
        self.patch_rel32(jne_false, ret_false);
        self.emit(&[0x48, 0x31, 0xC0]);
        self.emit_ret();
        start
    }

    /// `_rt_str_find(rdi = haystack_desc, rsi = needle_desc) -> rax = byte_offset or -1`
    fn emit_rt_str_find(&mut self) -> usize {
        let start = self.code.len();
        self.emit(&[0x4C, 0x8B, 0x07]); // r8 = haystack.ptr
        self.emit(&[0x4C, 0x8B, 0x4F, 0x08]); // r9 = haystack.len
        self.emit(&[0x4C, 0x8B, 0x16]); // r10 = needle.ptr
        self.emit(&[0x4C, 0x8B, 0x5E, 0x08]); // r11 = needle.len
        self.emit(&[0x4D, 0x85, 0xDB]); // test r11, r11
        let jz_zero = self.emit_jcc_placeholder(0x84);
        self.emit(&[0x4D, 0x39, 0xCB]); // cmp r11, r9
        let ja_miss = self.emit_jcc_placeholder(0x87);
        // limit = r9 - r11
        self.emit(&[0x4D, 0x29, 0xD9]); // sub r9, r11
        self.emit(&[0x48, 0x31, 0xC0]); // rax = pos = 0

        let outer = self.code.len();
        self.emit(&[0x4C, 0x39, 0xC8]); // cmp rax, r9
        let ja_miss2 = self.emit_jcc_placeholder(0x87);
        // compare r11 bytes at r8 + rax vs r10
        self.emit(&[0x49, 0x8D, 0x3C, 0x00]); // lea rdi, [r8 + rax]
        self.emit(&[0x4C, 0x89, 0xD6]); // mov rsi, r10
        self.emit(&[0x4C, 0x89, 0xD9]); // mov rcx, r11
        self.emit(&[0xFC, 0xF3, 0xA6]); // cld; repe cmpsb
        let jz_found = self.emit_jcc_placeholder(0x84);
        self.emit(&[0x48, 0xFF, 0xC0]); // inc rax
        self.emit_jmp_to(outer);

        let zero = self.code.len();
        self.patch_rel32(jz_zero, zero);
        self.emit(&[0x48, 0x31, 0xC0]);
        self.emit_ret();

        let found = self.code.len();
        self.patch_rel32(jz_found, found);
        self.emit_ret();

        let miss = self.code.len();
        self.patch_rel32(ja_miss, miss);
        self.patch_rel32(ja_miss2, miss);
        self.emit_mov_rax_imm64((-1i64) as u64);
        self.emit_ret();
        start
    }

    /// `_rt_str_trim(rdi = desc_ptr) -> rax = new_desc` (ASCII whitespace: \t \n \x0B \x0C \r space)
    fn emit_rt_str_trim(&mut self, alloc_addr: usize) -> usize {
        let start = self.code.len();
        self.emit_prologue(32);
        // [rbp - 8]  = ptr
        // [rbp - 16] = start_idx
        // [rbp - 24] = trimmed_len
        self.emit(&[0x48, 0x8B, 0x37]); // rsi = ptr
        self.emit(&[0x48, 0x8B, 0x4F, 0x08]); // rcx = len
        self.emit(&[0x48, 0x31, 0xD2]); // rdx = s = 0

        let emit_is_ws_jump = |em: &mut Emitter| -> usize {
            // Tests al against ' ', '\t'(9), '\n'(10), '\x0B'(11), '\x0C'(12), '\r'(13)
            em.emit(&[0x3C, b' ']);
            let j1 = em.emit_jcc_placeholder(0x84);
            em.emit(&[0x2C, 9]); // al -= 9
            em.emit(&[0x3C, 4]); // 0..=4 covers 9..=13
            let j2 = em.emit_jcc_placeholder(0x86);
            let not_ws = em.code.len();
            let jmp_not = em.emit_jmp_placeholder();
            let is_ws = em.code.len();
            em.patch_rel32(j1, is_ws);
            em.patch_rel32(j2, is_ws);
            let _ = not_ws;
            jmp_not
        };

        let left_loop = self.code.len();
        self.emit(&[0x48, 0x39, 0xCA]); // cmp rdx, rcx
        let jae_left_done = self.emit_jcc_placeholder(0x83);
        self.emit(&[0x8A, 0x04, 0x16]); // mov al, [rsi + rdx]
        let not_ws_l = emit_is_ws_jump(self);
        self.emit(&[0x48, 0xFF, 0xC2]); // s++
        self.emit_jmp_to(left_loop);
        let left_done = self.code.len();
        self.patch_rel32(jae_left_done, left_done);
        self.patch_rel32(not_ws_l, left_done);

        let right_loop = self.code.len();
        self.emit(&[0x48, 0x39, 0xD1]); // cmp rcx, rdx (end vs start)
        let jbe_right_done = self.emit_jcc_placeholder(0x86);
        self.emit(&[0x8A, 0x44, 0x0E, 0xFF]); // mov al, [rsi + rcx - 1]
        let not_ws_r = emit_is_ws_jump(self);
        self.emit(&[0x48, 0xFF, 0xC9]); // end--
        self.emit_jmp_to(right_loop);
        let right_done = self.code.len();
        self.patch_rel32(jbe_right_done, right_done);
        self.patch_rel32(not_ws_r, right_done);

        // Save ptr + s, trimmed_len = rcx - rdx
        self.emit(&[0x48, 0x01, 0xD6]); // rsi += rdx
        self.emit(&[0x48, 0x89, 0xB5]);
        self.emit_i32(-8);
        self.emit(&[0x48, 0x29, 0xD1]); // rcx -= rdx
        self.emit(&[0x48, 0x89, 0x8D]);
        self.emit_i32(-24);
        self.emit_mov_rdi_imm64(16);
        self.emit_call_to(alloc_addr);
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-8);
        self.emit(&[0x48, 0x89, 0x08]); // desc.ptr = slice_ptr (immutable!)
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-24);
        self.emit(&[0x48, 0x89, 0x48, 0x08]); // desc.len = trimmed_len
        self.emit_epilogue();
        start
    }

    /// `_rt_str_bytes(rdi = desc_ptr) -> rax = list<int>`
    fn emit_rt_str_bytes(&mut self, alloc_addr: usize) -> usize {
        let start = self.code.len();
        self.emit_prologue(32);
        // [rbp - 8]  = src_ptr
        // [rbp - 16] = len
        // [rbp - 24] = data_buf
        self.emit(&[0x48, 0x8B, 0x07]);
        self.emit_store_rbp(-8);
        self.emit(&[0x48, 0x8B, 0x47, 0x08]);
        self.emit_store_rbp(-16);
        self.emit(&[0x48, 0x83, 0xC0, 0x02]); // + 2 prefix words
        self.emit(&[0x48, 0xC1, 0xE0, 0x03]); // (len + 2) * 8
        self.emit(&[0x48, 0x89, 0xC7]);
        self.emit_call_to(alloc_addr);
        self.emit(&[0x48, 0x8B, 0x4D, 0xF0]); // len
        self.emit(&[0x48, 0x89, 0x08]); // cap
        self.emit(&[0x48, 0x89, 0x48, 0x08]); // filled
        self.emit(&[0x48, 0x83, 0xC0, 0x10]); // data_buf = buf + 16
        self.emit_store_rbp(-24);
        self.emit(&[0x48, 0x8B, 0xB5]);
        self.emit_i32(-8); // src_ptr
        self.emit(&[0x48, 0x8B, 0xBD]);
        self.emit_i32(-24); // data_buf
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-16); // len
        self.emit(&[0x48, 0x31, 0xD2]); // i = 0
        let loop_head = self.code.len();
        self.emit(&[0x48, 0x39, 0xCA]);
        let jae_done = self.emit_jcc_placeholder(0x83);
        self.emit(&[0x48, 0x0F, 0xB6, 0x04, 0x16]); // movzx rax, byte [rsi + rdx]
        self.emit(&[0x48, 0x89, 0x04, 0xD7]); // mov [rdi + rdx*8], rax
        self.emit(&[0x48, 0xFF, 0xC2]);
        self.emit_jmp_to(loop_head);

        let done = self.code.len();
        self.patch_rel32(jae_done, done);
        self.emit_mov_rdi_imm64(16);
        self.emit_call_to(alloc_addr);
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-24);
        self.emit(&[0x48, 0x89, 0x08]);
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-16);
        self.emit(&[0x48, 0x89, 0x48, 0x08]);
        self.emit_epilogue();
        start
    }

    /// `_rt_str_split(rdi = str_desc, rsi = delim_desc) -> rax = list<string>`
    fn emit_rt_str_split(&mut self, alloc_addr: usize, list_add: usize) -> usize {
        let start = self.code.len();
        self.emit_prologue(64);
        // [rbp - 8]  = s_ptr
        // [rbp - 16] = s_len
        // [rbp - 24] = d_ptr
        // [rbp - 32] = d_len
        // [rbp - 40] = list_ptr
        // [rbp - 48] = start_idx / pos
        // [rbp - 56] = cur_idx
        self.emit(&[0x48, 0x8B, 0x07]);
        self.emit_store_rbp(-8);
        self.emit(&[0x48, 0x8B, 0x47, 0x08]);
        self.emit_store_rbp(-16);
        self.emit(&[0x48, 0x8B, 0x06]);
        self.emit_store_rbp(-24);
        self.emit(&[0x48, 0x8B, 0x46, 0x08]);
        self.emit_store_rbp(-32);

        // Allocate empty list header
        self.emit_mov_rdi_imm64(16);
        self.emit_call_to(alloc_addr);
        self.emit(&[0x48, 0xC7, 0x00, 0, 0, 0, 0]);
        self.emit(&[0x48, 0xC7, 0x40, 0x08, 0, 0, 0, 0]);
        self.emit_store_rbp(-40);

        // Empty input string -> empty list
        self.emit_load_rbp(-16);
        self.emit(&[0x48, 0x85, 0xC0]);
        let jz_ret_empty = self.emit_jcc_placeholder(0x84);

        // Empty delimiter -> split into UTF-8 scalars
        self.emit_load_rbp(-32);
        self.emit(&[0x48, 0x85, 0xC0]);
        let jnz_nonempty_delim = self.emit_jcc_placeholder(0x85);

        self.emit(&[0x48, 0x31, 0xC0]);
        self.emit_store_rbp(-48); // pos = 0
        let char_loop = self.code.len();
        self.emit_load_rbp(-48); // pos
        self.emit(&[0x48, 0x3B, 0x85]);
        self.emit_i32(-16); // cmp pos, s_len
        let jae_char_done = self.emit_jcc_placeholder(0x83);
        self.emit(&[0x48, 0x8B, 0xB5]);
        self.emit_i32(-8); // s_ptr
        self.emit(&[0x0F, 0xB6, 0x0C, 0x06]); // movzx ecx, byte [rsi + rax]
        // UTF-8 scalar length -> rdx
        self.emit_mov_rdx_imm64(1);
        self.emit(&[0x80, 0xF9, 0xC0]);
        let jb_len_ok1 = self.emit_jcc_placeholder(0x82);
        self.emit_mov_rdx_imm64(2);
        self.emit(&[0x80, 0xF9, 0xE0]);
        let jb_len_ok2 = self.emit_jcc_placeholder(0x82);
        self.emit_mov_rdx_imm64(3);
        self.emit(&[0x80, 0xF9, 0xF0]);
        let jb_len_ok3 = self.emit_jcc_placeholder(0x82);
        self.emit_mov_rdx_imm64(4);
        let len_ok = self.code.len();
        self.patch_rel32(jb_len_ok1, len_ok);
        self.patch_rel32(jb_len_ok2, len_ok);
        self.patch_rel32(jb_len_ok3, len_ok);
        // Clamp len so pos + rdx <= s_len
        self.emit_load_rbp(-48);
        self.emit(&[0x48, 0x89, 0xC1]);
        self.emit(&[0x48, 0x01, 0xD1]); // pos + rdx
        self.emit(&[0x48, 0x3B, 0x8D]);
        self.emit_i32(-16);
        let jbe_clamp_ok = self.emit_jcc_placeholder(0x86);
        self.emit(&[0x48, 0x8B, 0x95]);
        self.emit_i32(-16);
        self.emit(&[0x48, 0x29, 0xC2]); // rdx = s_len - pos
        let clamp_ok = self.code.len();
        self.patch_rel32(jbe_clamp_ok, clamp_ok);
        self.emit(&[0x48, 0x89, 0x95]);
        self.emit_i32(-56); // save char_len
        // allocate desc { s_ptr + pos, char_len }
        self.emit_mov_rdi_imm64(16);
        self.emit_call_to(alloc_addr);
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-8);
        self.emit(&[0x48, 0x03, 0x8D]);
        self.emit_i32(-48);
        self.emit(&[0x48, 0x89, 0x08]);
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-56);
        self.emit(&[0x48, 0x89, 0x48, 0x08]);
        // list = list_add(list, desc)
        self.emit(&[0x48, 0x89, 0xC6]); // rsi = desc
        self.emit(&[0x48, 0x8B, 0xBD]);
        self.emit_i32(-40);
        self.emit_call_to(list_add);
        self.emit_store_rbp(-40);
        // pos += char_len
        self.emit_load_rbp(-48);
        self.emit(&[0x48, 0x03, 0x85]);
        self.emit_i32(-56);
        self.emit_store_rbp(-48);
        self.emit_jmp_to(char_loop);

        let char_done = self.code.len();
        self.patch_rel32(jae_char_done, char_done);
        self.emit_load_rbp(-40);
        self.emit_epilogue();

        // Non-empty delimiter split
        let nonempty_delim = self.code.len();
        self.patch_rel32(jnz_nonempty_delim, nonempty_delim);
        self.emit(&[0x48, 0x31, 0xC0]);
        self.emit_store_rbp(-48); // start = 0
        self.emit_store_rbp(-56); // cur = 0

        let scan_loop = self.code.len();
        // if cur + d_len > s_len => emit tail
        self.emit_load_rbp(-56); // cur
        self.emit(&[0x48, 0x03, 0x85]);
        self.emit_i32(-32); // + d_len
        self.emit(&[0x48, 0x3B, 0x85]);
        self.emit_i32(-16); // cmp with s_len
        let ja_tail = self.emit_jcc_placeholder(0x87);

        // compare s[cur..cur+d_len] vs d
        self.emit(&[0x48, 0x8B, 0xBD]);
        self.emit_i32(-8); // s_ptr
        self.emit(&[0x48, 0x03, 0xBD]);
        self.emit_i32(-56); // + cur
        self.emit(&[0x48, 0x8B, 0xB5]);
        self.emit_i32(-24); // d_ptr
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-32); // d_len
        self.emit(&[0xFC, 0xF3, 0xA6]); // cld; repe cmpsb
        let jz_match = self.emit_jcc_placeholder(0x84);
        self.emit_load_rbp(-56);
        self.emit(&[0x48, 0xFF, 0xC0]);
        self.emit_store_rbp(-56);
        self.emit_jmp_to(scan_loop);

        let on_match = self.code.len();
        self.patch_rel32(jz_match, on_match);
        // alloc desc for s[start..cur]
        self.emit_mov_rdi_imm64(16);
        self.emit_call_to(alloc_addr);
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-8); // s_ptr
        self.emit(&[0x48, 0x03, 0x8D]);
        self.emit_i32(-48); // + start
        self.emit(&[0x48, 0x89, 0x08]);
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-56); // cur
        self.emit(&[0x48, 0x2B, 0x8D]);
        self.emit_i32(-48); // - start
        self.emit(&[0x48, 0x89, 0x48, 0x08]);
        self.emit(&[0x48, 0x89, 0xC6]); // rsi = desc
        self.emit(&[0x48, 0x8B, 0xBD]);
        self.emit_i32(-40);
        self.emit_call_to(list_add);
        self.emit_store_rbp(-40);
        // cur += d_len; start = cur
        self.emit_load_rbp(-56);
        self.emit(&[0x48, 0x03, 0x85]);
        self.emit_i32(-32);
        self.emit_store_rbp(-56);
        self.emit_store_rbp(-48);
        self.emit_jmp_to(scan_loop);

        let tail = self.code.len();
        self.patch_rel32(ja_tail, tail);
        // alloc desc for s[start..s_len]
        self.emit_mov_rdi_imm64(16);
        self.emit_call_to(alloc_addr);
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-8);
        self.emit(&[0x48, 0x03, 0x8D]);
        self.emit_i32(-48);
        self.emit(&[0x48, 0x89, 0x08]);
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-16); // s_len
        self.emit(&[0x48, 0x2B, 0x8D]);
        self.emit_i32(-48); // - start
        self.emit(&[0x48, 0x89, 0x48, 0x08]);
        self.emit(&[0x48, 0x89, 0xC6]);
        self.emit(&[0x48, 0x8B, 0xBD]);
        self.emit_i32(-40);
        self.emit_call_to(list_add);
        self.emit_epilogue();

        let ret_empty = self.code.len();
        self.patch_rel32(jz_ret_empty, ret_empty);
        self.emit_load_rbp(-40);
        self.emit_epilogue();
        start
    }

    /// `_rt_str_replace(rdi = s_desc, rsi = target_desc, rdx = repl_desc) -> rax = new_desc`
    fn emit_rt_str_replace(&mut self, alloc_addr: usize) -> usize {
        let start = self.code.len();
        self.emit_prologue(64);
        // [rbp - 8]  = s_ptr
        // [rbp - 16] = s_len
        // [rbp - 24] = t_ptr
        // [rbp - 32] = t_len
        // [rbp - 40] = r_ptr
        // [rbp - 48] = r_len
        // [rbp - 56] = out_len
        // [rbp - 64] = out_buf
        self.emit(&[0x48, 0x8B, 0x07]);
        self.emit_store_rbp(-8);
        self.emit(&[0x48, 0x8B, 0x47, 0x08]);
        self.emit_store_rbp(-16);
        self.emit(&[0x48, 0x8B, 0x06]);
        self.emit_store_rbp(-24);
        self.emit(&[0x48, 0x8B, 0x46, 0x08]);
        self.emit_store_rbp(-32);
        self.emit(&[0x48, 0x8B, 0x02]);
        self.emit_store_rbp(-40);
        self.emit(&[0x48, 0x8B, 0x42, 0x08]);
        self.emit_store_rbp(-48);

        // If target is empty, return s_desc unchanged.
        self.emit_load_rbp(-32);
        self.emit(&[0x48, 0x85, 0xC0]);
        let jnz_nonempty = self.emit_jcc_placeholder(0x85);
        self.emit(&[0x48, 0x89, 0xF8]); // rax = rdi (s_desc)
        self.emit_epilogue();

        let nonempty = self.code.len();
        self.patch_rel32(jnz_nonempty, nonempty);
        // Pass 1: count output length using rdx = pos, r8 = out_len
        self.emit(&[0x48, 0x31, 0xD2]); // pos = 0
        self.emit(&[0x4D, 0x31, 0xC0]); // out_len = 0
        let p1_loop = self.code.len();
        self.emit(&[0x48, 0x89, 0xD0]);
        self.emit(&[0x48, 0x03, 0x85]);
        self.emit_i32(-32); // pos + t_len
        self.emit(&[0x48, 0x3B, 0x85]);
        self.emit_i32(-16); // vs s_len
        let ja_p1_done = self.emit_jcc_placeholder(0x87);
        self.emit(&[0x48, 0x8B, 0xBD]);
        self.emit_i32(-8);
        self.emit(&[0x48, 0x01, 0xD7]); // rdi = s_ptr + pos
        self.emit(&[0x48, 0x8B, 0xB5]);
        self.emit_i32(-24); // rsi = t_ptr
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-32); // rcx = t_len
        self.emit(&[0xFC, 0xF3, 0xA6]);
        let jz_p1_match = self.emit_jcc_placeholder(0x84);
        self.emit(&[0x48, 0xFF, 0xC2]); // pos += 1
        self.emit(&[0x49, 0xFF, 0xC0]); // out_len += 1
        self.emit_jmp_to(p1_loop);

        let p1_match = self.code.len();
        self.patch_rel32(jz_p1_match, p1_match);
        self.emit(&[0x48, 0x03, 0x95]);
        self.emit_i32(-32); // pos += t_len
        self.emit(&[0x4C, 0x03, 0x85]);
        self.emit_i32(-48); // out_len += r_len
        self.emit_jmp_to(p1_loop);

        let p1_done = self.code.len();
        self.patch_rel32(ja_p1_done, p1_done);
        // out_len += s_len - pos
        self.emit_load_rbp(-16);
        self.emit(&[0x48, 0x29, 0xD0]);
        self.emit(&[0x49, 0x01, 0xC0]);
        self.emit(&[0x4C, 0x89, 0x85]);
        self.emit_i32(-56); // out_len
        self.emit(&[0x4C, 0x89, 0xC7]); // rdi = out_len
        self.emit_call_to(alloc_addr);
        self.emit_store_rbp(-64); // out_buf

        // Pass 2: rdx = pos, r8 = write_ptr
        self.emit(&[0x48, 0x31, 0xD2]); // pos = 0
        self.emit(&[0x4C, 0x8B, 0x85]);
        self.emit_i32(-64); // r8 = out_buf
        let p2_loop = self.code.len();
        self.emit(&[0x48, 0x89, 0xD0]);
        self.emit(&[0x48, 0x03, 0x85]);
        self.emit_i32(-32);
        self.emit(&[0x48, 0x3B, 0x85]);
        self.emit_i32(-16);
        let ja_p2_done = self.emit_jcc_placeholder(0x87);
        self.emit(&[0x48, 0x8B, 0xBD]);
        self.emit_i32(-8);
        self.emit(&[0x48, 0x01, 0xD7]);
        self.emit(&[0x48, 0x8B, 0xB5]);
        self.emit_i32(-24);
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-32);
        self.emit(&[0xFC, 0xF3, 0xA6]);
        let jz_p2_match = self.emit_jcc_placeholder(0x84);
        // copy single byte
        self.emit(&[0x48, 0x8B, 0xB5]);
        self.emit_i32(-8);
        self.emit(&[0x8A, 0x04, 0x16]);
        self.emit(&[0x41, 0x88, 0x00]); // mov [r8], al
        self.emit(&[0x49, 0xFF, 0xC0]); // r8++
        self.emit(&[0x48, 0xFF, 0xC2]); // pos++
        self.emit_jmp_to(p2_loop);

        let p2_match = self.code.len();
        self.patch_rel32(jz_p2_match, p2_match);
        self.emit(&[0x48, 0x8B, 0xB5]);
        self.emit_i32(-40); // r_ptr
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-48); // r_len
        self.emit(&[0x4C, 0x89, 0xC7]); // rdi = r8
        self.emit(&[0xFC, 0xF3, 0xA4]); // rep movsb -> rdi updated
        self.emit(&[0x49, 0x89, 0xF8]); // r8 = rdi
        self.emit(&[0x48, 0x03, 0x95]);
        self.emit_i32(-32); // pos += t_len
        self.emit_jmp_to(p2_loop);

        let p2_done = self.code.len();
        self.patch_rel32(ja_p2_done, p2_done);
        // copy remaining s[pos..s_len]
        self.emit(&[0x48, 0x8B, 0xB5]);
        self.emit_i32(-8);
        self.emit(&[0x48, 0x01, 0xD6]);
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-16);
        self.emit(&[0x48, 0x29, 0xD1]); // rcx = s_len - pos
        self.emit(&[0x4C, 0x89, 0xC7]); // rdi = r8
        self.emit(&[0xFC, 0xF3, 0xA4]);
        // alloc descriptor
        self.emit_mov_rdi_imm64(16);
        self.emit_call_to(alloc_addr);
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-64);
        self.emit(&[0x48, 0x89, 0x08]);
        self.emit(&[0x48, 0x8B, 0x8D]);
        self.emit_i32(-56);
        self.emit(&[0x48, 0x89, 0x48, 0x08]);
        self.emit_epilogue();
        start
    }

    /// `_rt_str_remove_last(rdi = str_desc) -> rax = new_str_desc`
    fn emit_rt_str_remove_last(&mut self, alloc_addr: usize) -> usize {
        let start = self.code.len();
        self.emit(&[0x48, 0x8B, 0x4F, 0x08]); // mov rcx, [rdi + 8] (len)
        self.emit(&[0x48, 0x85, 0xC9]); // test rcx, rcx
        let jz_empty = self.emit_jcc_placeholder(0x84);
        self.emit(&[0x48, 0x8B, 0x37]); // mov rsi, [rdi] (ptr)
        self.emit(&[0x48, 0xFF, 0xC9]); // dec rcx
        let loop_head = self.code.len();
        self.emit(&[0x48, 0x85, 0xC9]); // test rcx, rcx
        let jz_done = self.emit_jcc_placeholder(0x84);
        self.emit(&[0x0F, 0xB6, 0x04, 0x0E]); // movzx eax, byte [rsi + rcx]
        self.emit(&[0x25, 0xC0, 0x00, 0x00, 0x00]); // and eax, 0xC0
        self.emit(&[0x3D, 0x80, 0x00, 0x00, 0x00]); // cmp eax, 0x80
        let jne_done = self.emit_jcc_placeholder(0x85);
        self.emit(&[0x48, 0xFF, 0xC9]); // dec rcx
        self.emit_jmp_to(loop_head);
        let done = self.code.len();
        self.patch_rel32(jz_done, done);
        self.patch_rel32(jne_done, done);
        self.emit_u8(0x56); // push rsi
        self.emit_u8(0x51); // push rcx
        self.emit_mov_rdi_imm64(16);
        self.emit_call_to(alloc_addr);
        self.emit_u8(0x59); // pop rcx
        self.emit_u8(0x5E); // pop rsi
        self.emit(&[0x48, 0x89, 0x30]); // mov [rax], rsi
        self.emit(&[0x48, 0x89, 0x48, 0x08]); // mov [rax + 8], rcx
        self.emit_ret();
        let empty = self.code.len();
        self.patch_rel32(jz_empty, empty);
        self.emit(&[0x48, 0x89, 0xF8]); // mov rax, rdi
        self.emit_ret();
        start
    }

    /// `_rt_str_remove(rdi = str_desc, rsi = scalar_idx) -> rax = Result<string, #BoundsError>`
    fn emit_rt_str_remove(&mut self, alloc_addr: usize) -> (usize, usize) {
        let start = self.code.len();
        self.emit_prologue(64);
        // -8: ptr, -16: len, -24: target_idx, -32: pos, -40: cur, -48: end, -56: new_len, -64: scratch
        self.emit(&[0x48, 0x8B, 0x07]); // mov rax, [rdi]
        self.emit_store_rbp(-8);
        self.emit(&[0x48, 0x8B, 0x47, 0x08]); // mov rax, [rdi + 8]
        self.emit_store_rbp(-16);
        self.emit(&[0x48, 0x89, 0x75, 0xE8]); // mov [rbp - 24], rsi
        self.emit(&[0x48, 0x85, 0xF6]); // test rsi, rsi
        let js_err = self.emit_jcc_placeholder(0x88);
        self.emit(&[0x48, 0x31, 0xC0]); // xor rax, rax
        self.emit_store_rbp(-32); // pos = 0
        self.emit_store_rbp(-40); // cur = 0

        let loop_head = self.code.len();
        self.emit_load_rbp(-32); // pos
        self.emit(&[0x48, 0x3B, 0x45, 0xF0]); // cmp rax, [rbp - 16] (len)
        let jae_err = self.emit_jcc_placeholder(0x83);
        self.emit(&[0x48, 0x8B, 0x75, 0xF8]); // mov rsi, [rbp - 8] (ptr)
        self.emit(&[0x0F, 0xB6, 0x0C, 0x06]); // movzx ecx, byte [rsi + rax]
        self.emit(&[0x81, 0xF9, 0x80, 0x00, 0x00, 0x00]); // cmp ecx, 0x80
        let jb_1 = self.emit_jcc_placeholder(0x82);
        self.emit(&[0x81, 0xF9, 0xE0, 0x00, 0x00, 0x00]); // cmp ecx, 0xE0
        let jb_2 = self.emit_jcc_placeholder(0x82);
        self.emit(&[0x81, 0xF9, 0xF0, 0x00, 0x00, 0x00]); // cmp ecx, 0xF0
        let jb_3 = self.emit_jcc_placeholder(0x82);
        self.emit_mov_rdx_imm64(4);
        let jmp_clen1 = self.emit_jmp_placeholder();
        let c1 = self.code.len();
        self.patch_rel32(jb_1, c1);
        self.emit_mov_rdx_imm64(1);
        let jmp_clen2 = self.emit_jmp_placeholder();
        let c2 = self.code.len();
        self.patch_rel32(jb_2, c2);
        self.emit_mov_rdx_imm64(2);
        let jmp_clen3 = self.emit_jmp_placeholder();
        let c3 = self.code.len();
        self.patch_rel32(jb_3, c3);
        self.emit_mov_rdx_imm64(3);

        let have_clen = self.code.len();
        self.patch_rel32(jmp_clen1, have_clen);
        self.patch_rel32(jmp_clen2, have_clen);
        self.patch_rel32(jmp_clen3, have_clen);

        self.emit(&[0x48, 0x8B, 0x4D, 0xD8]); // mov rcx, [rbp - 40] (cur)
        self.emit(&[0x48, 0x3B, 0x4D, 0xE8]); // cmp rcx, [rbp - 24] (target_idx)
        let je_found = self.emit_jcc_placeholder(0x84);
        // pos += clen; cur += 1
        self.emit(&[0x48, 0x01, 0x55, 0xE0]); // add [rbp - 32], rdx
        self.emit(&[0x48, 0xFF, 0x45, 0xD8]); // inc qword [rbp - 40]
        self.emit_jmp_to(loop_head);

        let found = self.code.len();
        self.patch_rel32(je_found, found);
        self.emit(&[0x48, 0x03, 0x55, 0xE0]); // add rdx, [rbp - 32] (end = pos + clen)
        self.emit(&[0x48, 0x3B, 0x55, 0xF0]); // cmp rdx, [rbp - 16] (len)
        let jbe_ok = self.emit_jcc_placeholder(0x86);
        self.emit(&[0x48, 0x8B, 0x55, 0xF0]); // mov rdx, [rbp - 16]
        let end_ok = self.code.len();
        self.patch_rel32(jbe_ok, end_ok);
        self.emit(&[0x48, 0x89, 0x55, 0xD0]); // mov [rbp - 48], rdx (end)
        // new_len = len - end + pos
        self.emit_load_rbp(-16); // len
        self.emit(&[0x48, 0x29, 0xD0]); // sub rax, rdx
        self.emit(&[0x48, 0x03, 0x45, 0xE0]); // add rax, [rbp - 32]
        self.emit_store_rbp(-56); // new_len
        self.emit(&[0x48, 0x89, 0xC7]); // rdi = new_len
        self.emit_call_to(alloc_addr);
        self.emit_store_rbp(-64); // dst

        // copy prefix ptr[0..pos] -> dst[0..pos]
        self.emit(&[0x48, 0x8B, 0x4D, 0xE0]); // rcx = pos
        self.emit(&[0x48, 0x85, 0xC9]);
        let jz_pre = self.emit_jcc_placeholder(0x84);
        self.emit(&[0x48, 0x8B, 0x75, 0xF8]); // rsi = ptr
        self.emit(&[0x48, 0x8B, 0x7D, 0xC0]); // rdi = dst
        self.emit(&[0xFC, 0xF3, 0xA4]);
        let skip_pre = self.code.len();
        self.patch_rel32(jz_pre, skip_pre);

        // copy suffix ptr[end..len] -> dst[pos..new_len]
        self.emit(&[0x48, 0x8B, 0x4D, 0xF0]); // rcx = len
        self.emit(&[0x48, 0x2B, 0x4D, 0xD0]); // sub rcx, [rbp - 48] (end)
        self.emit(&[0x48, 0x85, 0xC9]);
        let jz_suf = self.emit_jcc_placeholder(0x84);
        self.emit(&[0x48, 0x8B, 0x75, 0xF8]); // rsi = ptr
        self.emit(&[0x48, 0x03, 0x75, 0xD0]); // add rsi, end
        self.emit(&[0x48, 0x8B, 0x7D, 0xC0]); // rdi = dst
        self.emit(&[0x48, 0x03, 0x7D, 0xE0]); // add rdi, pos
        self.emit(&[0xFC, 0xF3, 0xA4]);
        let skip_suf = self.code.len();
        self.patch_rel32(jz_suf, skip_suf);

        // allocate string desc
        self.emit_mov_rdi_imm64(16);
        self.emit_call_to(alloc_addr);
        self.emit(&[0x48, 0x8B, 0x4D, 0xC0]); // dst
        self.emit(&[0x48, 0x89, 0x08]);
        self.emit(&[0x48, 0x8B, 0x4D, 0xC8]); // new_len
        self.emit(&[0x48, 0x89, 0x48, 0x08]);
        self.emit_store_rbp(-64); // str_desc
        // allocate Result::Ok(str_desc)
        self.emit_mov_rdi_imm64(16);
        self.emit_call_to(alloc_addr);
        self.emit(&[0x48, 0xC7, 0x00, 1, 0, 0, 0]);
        self.emit(&[0x48, 0x8B, 0x4D, 0xC0]);
        self.emit(&[0x48, 0x89, 0x48, 0x08]);
        self.emit_epilogue();

        // Err(#BoundsError { message: "text index out of bounds" })
        let err = self.code.len();
        self.patch_rel32(js_err, err);
        self.patch_rel32(jae_err, err);
        let bounds_err_fix = self.emit_mov_rdi_imm64_placeholder();
        self.emit(&[0x48, 0x89, 0x7D, 0xC0]); // [rbp - 64] = msg_desc
        self.emit_mov_rdi_imm64(8);
        self.emit_call_to(alloc_addr);
        self.emit(&[0x48, 0x8B, 0x4D, 0xC0]);
        self.emit(&[0x48, 0x89, 0x08]); // err_struct.message = msg_desc
        self.emit_store_rbp(-64);
        self.emit_mov_rdi_imm64(16);
        self.emit_call_to(alloc_addr);
        self.emit(&[0x48, 0xC7, 0x00, 0, 0, 0, 0]);
        self.emit(&[0x48, 0x8B, 0x4D, 0xC0]);
        self.emit(&[0x48, 0x89, 0x48, 0x08]);
        self.emit_epilogue();

        (start, bounds_err_fix)
    }

    /// `_rt_list_contains_word(rdi = list_hdr, rsi = target_val) -> rax = 0|1`
    fn emit_rt_list_contains_word(&mut self) -> usize {
        let start = self.code.len();
        self.emit(&[0x48, 0x8B, 0x17]); // mov rdx, [rdi] (data)
        self.emit(&[0x48, 0x8B, 0x4F, 0x08]); // mov rcx, [rdi + 8] (len)
        let loop_head = self.code.len();
        self.emit(&[0x48, 0x85, 0xC9]); // test rcx, rcx
        let jz_miss = self.emit_jcc_placeholder(0x84);
        self.emit(&[0x48, 0x39, 0x32]); // cmp [rdx], rsi
        let je_hit = self.emit_jcc_placeholder(0x84);
        self.emit(&[0x48, 0x83, 0xC2, 0x08]); // add rdx, 8
        self.emit(&[0x48, 0xFF, 0xC9]); // dec rcx
        self.emit_jmp_to(loop_head);
        let hit = self.code.len();
        self.patch_rel32(je_hit, hit);
        self.emit_mov_rax_imm64(1);
        self.emit_ret();
        let miss = self.code.len();
        self.patch_rel32(jz_miss, miss);
        self.emit(&[0x48, 0x31, 0xC0]); // xor rax, rax
        self.emit_ret();
        start
    }

    /// `_rt_list_contains_str(rdi = list_hdr, rsi = target_str_desc) -> rax = 0|1`
    fn emit_rt_list_contains_str(&mut self, str_eq: usize) -> usize {
        let start = self.code.len();
        self.emit_prologue(32);
        // -8: data, -16: len, -24: target, -32: idx
        self.emit(&[0x48, 0x8B, 0x07]); // data
        self.emit_store_rbp(-8);
        self.emit(&[0x48, 0x8B, 0x47, 0x08]); // len
        self.emit_store_rbp(-16);
        self.emit(&[0x48, 0x89, 0x75, 0xE8]); // target
        self.emit(&[0x48, 0x31, 0xC0]);
        self.emit_store_rbp(-32); // idx = 0
        let loop_head = self.code.len();
        self.emit(&[0x48, 0x8B, 0x4D, 0xE0]); // idx
        self.emit(&[0x48, 0x3B, 0x4D, 0xF0]); // cmp idx, len
        let jae_miss = self.emit_jcc_placeholder(0x83);
        self.emit_load_rbp(-8); // data
        self.emit(&[0x48, 0x8B, 0x3C, 0xC8]); // rdi = data[idx]
        self.emit(&[0x48, 0x8B, 0x75, 0xE8]); // rsi = target
        self.emit_call_to(str_eq);
        self.emit(&[0x48, 0x85, 0xC0]);
        let jnz_hit = self.emit_jcc_placeholder(0x85);
        self.emit(&[0x48, 0xFF, 0x45, 0xE0]); // inc idx
        self.emit_jmp_to(loop_head);
        let hit = self.code.len();
        self.patch_rel32(jnz_hit, hit);
        self.emit_mov_rax_imm64(1);
        self.emit_epilogue();
        let miss = self.code.len();
        self.patch_rel32(jae_miss, miss);
        self.emit(&[0x48, 0x31, 0xC0]); // xor rax, rax
        self.emit_epilogue();
        start
    }

    /// `_rt_list_flatten(rdi = outer_list_hdr) -> rax = flattened_list_hdr`
    fn emit_rt_list_flatten(&mut self, alloc_addr: usize) -> usize {
        let start = self.code.len();
        self.emit_prologue(48);
        // -8: outer_data, -16: outer_len, -24: total_len, -32: write_ptr, -40: idx, -48: orig_dst
        self.emit(&[0x48, 0x8B, 0x07]); // outer_data
        self.emit_store_rbp(-8);
        self.emit(&[0x48, 0x8B, 0x47, 0x08]); // outer_len
        self.emit_store_rbp(-16);
        self.emit(&[0x48, 0x31, 0xC0]);
        self.emit_store_rbp(-24); // total_len = 0
        self.emit_store_rbp(-40); // idx = 0

        // Pass 1: sum inner lengths
        let pass1 = self.code.len();
        self.emit(&[0x48, 0x8B, 0x4D, 0xD8]); // idx
        self.emit(&[0x48, 0x3B, 0x4D, 0xF0]); // cmp idx, outer_len
        let jae_alloc = self.emit_jcc_placeholder(0x83);
        self.emit_load_rbp(-8); // outer_data
        self.emit(&[0x48, 0x8B, 0x14, 0xC8]); // rdx = outer_data[idx] (inner_hdr)
        self.emit(&[0x48, 0x8B, 0x42, 0x08]); // inner_len
        self.emit(&[0x48, 0x01, 0x45, 0xE8]); // total_len += inner_len
        self.emit(&[0x48, 0xFF, 0x45, 0xD8]); // inc idx
        self.emit_jmp_to(pass1);

        // Allocate flat backing buffer
        let do_alloc = self.code.len();
        self.patch_rel32(jae_alloc, do_alloc);
        self.emit_load_rbp(-24); // total_len
        self.emit(&[0x48, 0x83, 0xC0, 0x02]); // + 2 prefix words
        self.emit(&[0x48, 0xC1, 0xE0, 0x03]); // * 8
        self.emit(&[0x48, 0x89, 0xC7]); // rdi = bytes
        self.emit_call_to(alloc_addr);
        self.emit(&[0x48, 0x8B, 0x4D, 0xE8]); // total_len
        self.emit(&[0x48, 0x89, 0x08]); // cap
        self.emit(&[0x48, 0x89, 0x48, 0x08]); // filled
        self.emit(&[0x48, 0x83, 0xC0, 0x10]); // orig_dst = buf + 16
        self.emit_store_rbp(-48); // orig_dst
        self.emit_store_rbp(-32); // write_ptr

        // Pass 2: copy inner slices
        self.emit(&[0x48, 0x31, 0xC0]);
        self.emit_store_rbp(-40); // idx = 0
        let pass2 = self.code.len();
        self.emit(&[0x48, 0x8B, 0x4D, 0xD8]); // idx
        self.emit(&[0x48, 0x3B, 0x4D, 0xF0]); // cmp idx, outer_len
        let jae_hdr = self.emit_jcc_placeholder(0x83);
        self.emit_load_rbp(-8); // outer_data
        self.emit(&[0x48, 0x8B, 0x14, 0xC8]); // rdx = outer_data[idx] (inner_hdr)
        self.emit(&[0x48, 0x8B, 0x4A, 0x08]); // rcx = inner_len
        self.emit(&[0x48, 0xC1, 0xE1, 0x03]); // * 8
        self.emit(&[0x48, 0x85, 0xC9]);
        let jz_next = self.emit_jcc_placeholder(0x84);
        self.emit(&[0x48, 0x8B, 0x32]); // rsi = inner_data
        self.emit(&[0x48, 0x8B, 0x7D, 0xE0]); // rdi = write_ptr
        self.emit(&[0xFC, 0xF3, 0xA4]); // cld; rep movsb
        self.emit(&[0x48, 0x89, 0x7D, 0xE0]); // write_ptr = rdi
        let next = self.code.len();
        self.patch_rel32(jz_next, next);
        self.emit(&[0x48, 0xFF, 0x45, 0xD8]); // inc idx
        self.emit_jmp_to(pass2);

        // Allocate header [orig_dst, total_len]
        let make_hdr = self.code.len();
        self.patch_rel32(jae_hdr, make_hdr);
        self.emit_mov_rdi_imm64(16);
        self.emit_call_to(alloc_addr);
        self.emit(&[0x48, 0x8B, 0x4D, 0xD0]); // orig_dst
        self.emit(&[0x48, 0x89, 0x08]);
        self.emit(&[0x48, 0x8B, 0x4D, 0xE8]); // total_len
        self.emit(&[0x48, 0x89, 0x48, 0x08]);
        self.emit_epilogue();
        start
    }

    /// `_rt_debug_fail(rdi = msg_desc)` -> writes `"runtime error: <msg>\n"` to stderr & exits 1
    fn emit_rt_debug_fail(&mut self) -> usize {
        let start = self.code.len();
        self.emit(&[0x57]); // push msg_desc
        // write "runtime error: " (15 bytes) to fd 2
        let prefix = b"runtime error: \0";
        self.emit(&[0x48, 0x83, 0xEC, 0x10]);
        self.emit_mov_rax_imm64(u64::from_le_bytes(prefix[0..8].try_into().unwrap()));
        self.emit(&[0x48, 0x89, 0x04, 0x24]);
        self.emit_mov_rax_imm64(u64::from_le_bytes(prefix[8..16].try_into().unwrap()));
        self.emit(&[0x48, 0x89, 0x44, 0x24, 0x08]);
        self.emit(&[0x48, 0x89, 0xE6]);
        self.emit_mov_rdx_imm64(15);
        self.emit_mov_rdi_imm64(2);
        self.emit_mov_rax_imm64(1);
        self.emit_syscall();
        self.emit(&[0x48, 0x83, 0xC4, 0x10]);
        self.emit(&[0x5F]); // pop msg_desc
        self.emit(&[0x48, 0x8B, 0x77, 0x00]); // rsi = ptr
        self.emit(&[0x48, 0x8B, 0x57, 0x08]); // rdx = len
        self.emit(&[0x48, 0x85, 0xD2]);
        let jz_nl = self.emit_jcc_placeholder(0x84);
        self.emit_mov_rdi_imm64(2);
        self.emit_mov_rax_imm64(1);
        self.emit_syscall();
        let nl = self.code.len();
        self.patch_rel32(jz_nl, nl);
        self.emit_mov_rax_imm64(u64::from_le_bytes(*b"\n\0\0\0\0\0\0\0"));
        self.emit_u8(0x50);
        self.emit(&[0x48, 0x89, 0xE6]);
        self.emit_mov_rdx_imm64(1);
        self.emit_mov_rdi_imm64(2);
        self.emit_mov_rax_imm64(1);
        self.emit_syscall();
        self.emit_mov_rdi_imm64(1);
        self.emit_mov_rax_imm64(60);
        self.emit_syscall();
        start
    }

    fn emit_rt_error(&mut self, msg: &str) -> usize {
        let start = self.code.len();
        let bytes = msg.as_bytes();
        let padded_len = bytes.len().div_ceil(8) * 8;
        self.emit(&[0x48, 0x81, 0xEC]);
        self.emit_i32(padded_len as i32);
        for chunk_idx in 0..(padded_len / 8) {
            let mut word = [0u8; 8];
            let s = chunk_idx * 8;
            let e = (s + 8).min(bytes.len());
            word[..e - s].copy_from_slice(&bytes[s..e]);
            self.emit_mov_rax_imm64(u64::from_le_bytes(word));
            self.emit(&[0x48, 0x89, 0x84, 0x24]);
            self.emit_i32(s as i32);
        }
        self.emit(&[0x48, 0x89, 0xE6]);
        self.emit_mov_rdx_imm64(bytes.len() as u64);
        self.emit_mov_rdi_imm64(2);
        self.emit_mov_rax_imm64(1);
        self.emit_syscall();
        self.emit_mov_rdi_imm64(1);
        self.emit_mov_rax_imm64(60);
        self.emit_syscall();
        start
    }
}

struct LoopCtx {
    break_jumps: Vec<usize>,
    continue_jumps: Vec<usize>,
}

struct FuncCompiler<'a> {
    emitter: &'a mut Emitter,
    rt: &'a mut RuntimeAddrs,
    slots: HashMap<SymbolId, usize>,
    local_types: HashMap<SymbolId, IrType>,
    next_slot: usize,
    loop_stack: Vec<LoopCtx>,
    call_fixups: &'a mut Vec<(usize, FunctionId)>,
    string_desc_fixups: &'a mut Vec<(usize, usize)>,
    strings: &'a mut Vec<Vec<u8>>,
    module: &'a IrModule,
}

impl<'a> FuncCompiler<'a> {
    fn ensure_supported_type(ty: &IrType) -> Result<(), NativeError> {
        match ty {
            IrType::Unit
            | IrType::Int
            | IrType::Bool
            | IrType::String
            | IrType::Uninhabited
            | IrType::Struct(_)
            | IrType::Enum(_) => Ok(()),
            IrType::List(inner) | IrType::Map(inner) | IrType::Option(inner) => {
                Self::ensure_supported_type(inner)
            }
            IrType::Result(ok, err) => {
                Self::ensure_supported_type(ok)?;
                Self::ensure_supported_type(err)
            }
            other => Err(NativeError::unsupported(format!("type {other:?}"))),
        }
    }

    fn alloc_slot(&mut self, sym: SymbolId) -> usize {
        if let Some(&slot) = self.slots.get(&sym) {
            return slot;
        }
        let slot = self.next_slot;
        self.next_slot += 1;
        self.slots.insert(sym, slot);
        slot
    }

    fn alloc_temp_slot(&mut self) -> usize {
        let slot = self.next_slot;
        self.next_slot += 1;
        slot
    }

    fn slot_disp(slot: usize) -> i32 {
        -(((slot + 1) * 8) as i32)
    }

    fn intern_string(&mut self, s: String) -> usize {
        let idx = self.strings.len();
        self.strings.push(s.into_bytes());
        idx
    }

    fn count_temp_slots(stmts: &[IrStmt]) -> usize {
        let mut count = 0;
        for st in stmts {
            match st {
                IrStmt::LoopCount { body, .. } => count += 1 + Self::count_temp_slots(body),
                IrStmt::LoopEach { body, .. } => count += 2 + Self::count_temp_slots(body),
                IrStmt::LoopWhile { body, .. } => count += Self::count_temp_slots(body),
                IrStmt::If { yes, no, .. } => {
                    count += Self::count_temp_slots(yes) + Self::count_temp_slots(no);
                }
                IrStmt::Match { arms, .. } => {
                    for arm in arms {
                        count += Self::count_temp_slots(&arm.body);
                    }
                }
                _ => {}
            }
        }
        count
    }

    fn compile_function(&mut self, function: &IrFunction) -> Result<(), NativeError> {
        Self::ensure_supported_type(&function.return_type)?;
        for local in &function.locals {
            Self::ensure_supported_type(&local.ty)?;
            self.local_types.insert(local.id, local.ty.clone());
            self.alloc_slot(local.id);
        }
        let extra_slots = Self::count_temp_slots(&function.body);
        let frame_bytes = (self.next_slot + extra_slots) * 8;

        self.emitter.emit_prologue(frame_bytes as i32);

        let param_count = function.parameters.len();
        for (i, param_sym) in function.parameters.iter().enumerate() {
            let slot = self.alloc_slot(*param_sym);
            let arg_disp = (16 + (param_count - 1 - i) * 8) as i32;
            self.emitter.emit_load_rbp(arg_disp);
            self.emitter.emit_store_rbp(Self::slot_disp(slot));
        }

        for stmt in &function.body {
            self.compile_stmt(stmt)?;
        }

        self.emitter.emit(&[0x48, 0x31, 0xC0]); // xor rax, rax
        self.emitter.emit_epilogue();
        Ok(())
    }

    fn compile_stmt(&mut self, stmt: &IrStmt) -> Result<(), NativeError> {
        match stmt {
            IrStmt::Expr(expr) => {
                self.compile_expr(expr)?;
                Ok(())
            }
            IrStmt::Bind { local, value, .. } | IrStmt::Assign { local, value, .. } => {
                Self::ensure_supported_type(&value.ty)?;
                self.compile_expr(value)?;
                let slot = self.alloc_slot(*local);
                self.emitter.emit_store_rbp(Self::slot_disp(slot));
                Ok(())
            }
            IrStmt::If {
                condition, yes, no, ..
            } => {
                self.compile_expr(condition)?;
                self.emitter.emit(&[0x48, 0x85, 0xC0]);
                let jz_else = self.emitter.emit_jcc_placeholder(0x84);
                for st in yes {
                    self.compile_stmt(st)?;
                }
                if no.is_empty() {
                    let end = self.emitter.code.len();
                    self.emitter.patch_rel32(jz_else, end);
                } else {
                    let jmp_end = self.emitter.emit_jmp_placeholder();
                    let else_start = self.emitter.code.len();
                    self.emitter.patch_rel32(jz_else, else_start);
                    for st in no {
                        self.compile_stmt(st)?;
                    }
                    let end = self.emitter.code.len();
                    self.emitter.patch_rel32(jmp_end, end);
                }
                Ok(())
            }
            IrStmt::LoopWhile {
                condition, body, ..
            } => {
                let head = self.emitter.code.len();
                self.compile_expr(condition)?;
                self.emitter.emit(&[0x48, 0x85, 0xC0]);
                let exit_jump = self.emitter.emit_jcc_placeholder(0x84);
                self.loop_stack.push(LoopCtx {
                    break_jumps: vec![exit_jump],
                    continue_jumps: Vec::new(),
                });
                for st in body {
                    self.compile_stmt(st)?;
                }
                let ctx = self.loop_stack.pop().expect("loop ctx");
                for cont in ctx.continue_jumps {
                    self.emitter.patch_rel32(cont, head);
                }
                self.emitter.emit_jmp_to(head);
                let end = self.emitter.code.len();
                for brk in ctx.break_jumps {
                    self.emitter.patch_rel32(brk, end);
                }
                Ok(())
            }
            IrStmt::LoopCount { count, body, .. } => {
                let counter_slot = self.alloc_temp_slot();
                let disp = Self::slot_disp(counter_slot);
                self.compile_expr(count)?;
                self.emitter.emit_store_rbp(disp);
                let head = self.emitter.code.len();
                self.emitter.emit_load_rbp(disp);
                self.emitter.emit(&[0x48, 0x85, 0xC0]);
                let exit_jump = self.emitter.emit_jcc_placeholder(0x8E);
                self.emitter.emit(&[0x48, 0xFF, 0xC8]);
                self.emitter.emit_store_rbp(disp);
                self.loop_stack.push(LoopCtx {
                    break_jumps: vec![exit_jump],
                    continue_jumps: Vec::new(),
                });
                for st in body {
                    self.compile_stmt(st)?;
                }
                let ctx = self.loop_stack.pop().expect("loop ctx");
                for cont in ctx.continue_jumps {
                    self.emitter.patch_rel32(cont, head);
                }
                self.emitter.emit_jmp_to(head);
                let end = self.emitter.code.len();
                for brk in ctx.break_jumps {
                    self.emitter.patch_rel32(brk, end);
                }
                Ok(())
            }
            IrStmt::LoopEach {
                collection,
                item,
                body,
                ..
            } => {
                if !matches!(collection.ty, IrType::List(_)) {
                    return Err(NativeError::unsupported(format!(
                        "loop each over {:?}",
                        collection.ty
                    )));
                }
                let list_slot = self.alloc_temp_slot();
                let idx_slot = self.alloc_temp_slot();
                let list_disp = Self::slot_disp(list_slot);
                let idx_disp = Self::slot_disp(idx_slot);
                let item_slot = self.alloc_slot(*item);
                self.compile_expr(collection)?;
                self.emitter.emit_store_rbp(list_disp);
                self.emitter.emit(&[0x48, 0x31, 0xC0]);
                self.emitter.emit_store_rbp(idx_disp);
                let head = self.emitter.code.len();
                self.emitter.emit_load_rbp(idx_disp); // rax = idx
                self.emitter.emit(&[0x48, 0x8B, 0x8D]);
                self.emitter.emit_i32(list_disp); // rcx = list_ptr
                self.emitter.emit(&[0x48, 0x3B, 0x41, 0x08]); // cmp rax, [rcx + 8]
                let exit_jump = self.emitter.emit_jcc_placeholder(0x83); // jae exit
                // load item = data_ptr[idx]
                self.emitter.emit(&[0x48, 0x8B, 0x11]); // mov rdx, [rcx] (data_ptr)
                self.emitter.emit(&[0x48, 0x8B, 0x14, 0xC2]); // mov rdx, [rdx + rax*8]
                self.emitter.emit(&[0x48, 0x89, 0x95]);
                self.emitter.emit_i32(Self::slot_disp(item_slot));
                // increment idx before body so `next` jumps straight to head
                self.emitter.emit(&[0x48, 0xFF, 0xC0]);
                self.emitter.emit_store_rbp(idx_disp);
                self.loop_stack.push(LoopCtx {
                    break_jumps: vec![exit_jump],
                    continue_jumps: Vec::new(),
                });
                for st in body {
                    self.compile_stmt(st)?;
                }
                let ctx = self.loop_stack.pop().expect("loop ctx");
                for cont in ctx.continue_jumps {
                    self.emitter.patch_rel32(cont, head);
                }
                self.emitter.emit_jmp_to(head);
                let end = self.emitter.code.len();
                for brk in ctx.break_jumps {
                    self.emitter.patch_rel32(brk, end);
                }
                Ok(())
            }
            IrStmt::Match {
                target,
                target_local,
                arms,
                ..
            } => {
                self.compile_expr(target)?;
                let target_slot = self.alloc_slot(*target_local);
                let target_disp = Self::slot_disp(target_slot);
                self.emitter.emit_store_rbp(target_disp);
                let mut end_jumps = Vec::new();
                for arm in arms {
                    match arm.variant_idx {
                        Some(vidx) => {
                            self.emitter.emit_load_rbp(target_disp);
                            self.emitter.emit(&[0x48, 0x8B, 0x00]); // tag
                            self.emitter.emit_mov_rcx_imm64(vidx as u64);
                            self.emitter.emit(&[0x48, 0x39, 0xC8]);
                            let skip = self.emitter.emit_jcc_placeholder(0x85);
                            for (fidx, bsym) in arm.bindings.iter().enumerate() {
                                let bslot = self.alloc_slot(*bsym);
                                self.emitter.emit_load_rbp(target_disp);
                                let field_off = ((fidx + 1) * 8) as i32;
                                self.emitter.emit(&[0x48, 0x8B, 0x80]);
                                self.emitter.emit_i32(field_off);
                                self.emitter.emit_store_rbp(Self::slot_disp(bslot));
                            }
                            for st in &arm.body {
                                self.compile_stmt(st)?;
                            }
                            end_jumps.push(self.emitter.emit_jmp_placeholder());
                            let next_arm = self.emitter.code.len();
                            self.emitter.patch_rel32(skip, next_arm);
                        }
                        None => {
                            for st in &arm.body {
                                self.compile_stmt(st)?;
                            }
                            end_jumps.push(self.emitter.emit_jmp_placeholder());
                        }
                    }
                }
                let end = self.emitter.code.len();
                for j in end_jumps {
                    self.emitter.patch_rel32(j, end);
                }
                Ok(())
            }
            IrStmt::Stop { .. } => {
                let jmp = self.emitter.emit_jmp_placeholder();
                let ctx = self
                    .loop_stack
                    .last_mut()
                    .ok_or_else(|| NativeError::unsupported("stop outside loop"))?;
                ctx.break_jumps.push(jmp);
                Ok(())
            }
            IrStmt::Next { .. } => {
                let jmp = self.emitter.emit_jmp_placeholder();
                let ctx = self
                    .loop_stack
                    .last_mut()
                    .ok_or_else(|| NativeError::unsupported("next outside loop"))?;
                ctx.continue_jumps.push(jmp);
                Ok(())
            }
            IrStmt::Return { value, .. } => {
                if let Some(expr) = value {
                    self.compile_expr(expr)?;
                } else {
                    self.emitter.emit(&[0x48, 0x31, 0xC0]);
                }
                self.emitter.emit_epilogue();
                Ok(())
            }
        }
    }

    fn compile_expr(&mut self, expr: &IrExpr) -> Result<(), NativeError> {
        match &expr.kind {
            IrExprKind::Unit => {
                self.emitter.emit(&[0x48, 0x31, 0xC0]);
                Ok(())
            }
            IrExprKind::Int(v) => {
                self.emitter.emit_mov_rax_imm64(*v as u64);
                Ok(())
            }
            IrExprKind::Bool(b) => {
                self.emitter.emit_mov_rax_imm64(u64::from(*b));
                Ok(())
            }
            IrExprKind::String(s) => {
                let idx = self.intern_string(s.clone());
                let patch = self.emitter.emit_mov_rax_imm64_placeholder();
                self.string_desc_fixups.push((patch, idx));
                Ok(())
            }
            IrExprKind::Local(sym) => {
                let slot = *self
                    .slots
                    .get(sym)
                    .ok_or_else(|| NativeError::unsupported("unbound local symbol"))?;
                self.emitter.emit_load_rbp(Self::slot_disp(slot));
                Ok(())
            }
            IrExprKind::FormatString(parts) => {
                if parts.is_empty() {
                    let idx = self.intern_string(String::new());
                    let patch = self.emitter.emit_mov_rax_imm64_placeholder();
                    self.string_desc_fixups.push((patch, idx));
                    return Ok(());
                }
                let mut first = true;
                for part in parts {
                    match part {
                        IrStringPart::Text(s) => {
                            let idx = self.intern_string(s.clone());
                            let patch = self.emitter.emit_mov_rax_imm64_placeholder();
                            self.string_desc_fixups.push((patch, idx));
                        }
                        IrStringPart::Local(sym) => {
                            let slot = *self
                                .slots
                                .get(sym)
                                .ok_or_else(|| NativeError::unsupported("unbound local symbol"))?;
                            let ty =
                                self.local_types.get(sym).cloned().ok_or_else(|| {
                                    NativeError::unsupported("unknown local type")
                                })?;
                            self.emitter.emit_load_rbp(Self::slot_disp(slot));
                            self.emit_value_to_str(&ty)?;
                        }
                    }
                    if first {
                        first = false;
                    } else {
                        self.emitter.emit(&[0x48, 0x89, 0xC6]); // rsi = right
                        self.emitter.emit_u8(0x5F); // pop rdi = left
                        self.emitter.emit_call_to(self.rt.str_concat);
                    }
                    self.emitter.emit_u8(0x50); // push accumulator
                }
                self.emitter.emit_u8(0x58); // pop final descriptor into rax
                Ok(())
            }
            IrExprKind::List(items) => {
                if items.is_empty() {
                    self.emitter.emit_mov_rdi_imm64(16);
                    self.emitter.emit_call_to(self.rt.alloc);
                    self.emitter.emit(&[0x48, 0xC7, 0x00, 0, 0, 0, 0]);
                    self.emitter.emit(&[0x48, 0xC7, 0x40, 0x08, 0, 0, 0, 0]);
                    return Ok(());
                }
                for item in items {
                    Self::ensure_supported_type(&item.ty)?;
                    self.compile_expr(item)?;
                    self.emitter.emit_u8(0x50); // push item
                }
                let data_bytes = ((items.len() + 2) * 8) as u64;
                self.emitter.emit_mov_rdi_imm64(data_bytes);
                self.emitter.emit_call_to(self.rt.alloc); // rax = raw_buf
                self.emitter.emit_mov_rcx_imm64(items.len() as u64);
                self.emitter.emit(&[0x48, 0x89, 0x08]); // cap = len
                self.emitter.emit(&[0x48, 0x89, 0x48, 0x08]); // filled = len
                self.emitter.emit(&[0x48, 0x83, 0xC0, 0x10]); // rax = data_ptr
                for i in (0..items.len()).rev() {
                    self.emitter.emit_u8(0x59); // pop rcx
                    self.emitter.emit(&[0x48, 0x89, 0x88]);
                    self.emitter.emit_i32((i * 8) as i32);
                }
                self.emitter.emit_u8(0x50); // push data_ptr
                self.emitter.emit_mov_rdi_imm64(16);
                self.emitter.emit_call_to(self.rt.alloc); // rax = list_hdr
                self.emitter.emit_u8(0x59); // pop rcx (data_ptr)
                self.emitter.emit(&[0x48, 0x89, 0x08]); // hdr.data_ptr
                self.emitter.emit_mov_rcx_imm64(items.len() as u64);
                self.emitter.emit(&[0x48, 0x89, 0x48, 0x08]); // hdr.len
                Ok(())
            }
            IrExprKind::Map(entries) => {
                let put_addr = self
                    .rt
                    .map_put
                    .ok_or_else(|| NativeError::unsupported("map_put helper missing"))?;
                // Start from empty map header { 0, 0 }
                self.emitter.emit_mov_rdi_imm64(16);
                self.emitter.emit_call_to(self.rt.alloc);
                self.emitter.emit(&[0x48, 0xC7, 0x00, 0, 0, 0, 0]);
                self.emitter.emit(&[0x48, 0xC7, 0x40, 0x08, 0, 0, 0, 0]);
                for (key, val) in entries {
                    Self::ensure_supported_type(&val.ty)?;
                    self.emitter.emit_u8(0x50); // push map
                    let kidx = self.intern_string(key.clone());
                    let kpatch = self.emitter.emit_mov_rax_imm64_placeholder();
                    self.string_desc_fixups.push((kpatch, kidx));
                    self.emitter.emit_u8(0x50); // push key_desc
                    self.compile_expr(val)?;
                    self.emitter.emit(&[0x48, 0x89, 0xC2]); // rdx = val
                    self.emitter.emit_u8(0x5E); // pop rsi = key_desc
                    self.emitter.emit_u8(0x5F); // pop rdi = map
                    self.emitter.emit_call_to(put_addr);
                }
                Ok(())
            }
            IrExprKind::Fallback { value, fallback } => {
                self.compile_expr(value)?;
                self.emitter.emit(&[0x48, 0x83, 0x38, 0x01]); // cmp qword [rax], 1 (Some/Ok)
                let jne_fb = self.emitter.emit_jcc_placeholder(0x85);
                self.emitter.emit(&[0x48, 0x8B, 0x40, 0x08]); // mov rax, [rax + 8]
                let jmp_end = self.emitter.emit_jmp_placeholder();
                let fb_start = self.emitter.code.len();
                self.emitter.patch_rel32(jne_fb, fb_start);
                self.compile_expr(fallback)?;
                let end = self.emitter.code.len();
                self.emitter.patch_rel32(jmp_end, end);
                Ok(())
            }
            IrExprKind::Field {
                target, field_id, ..
            } => {
                self.compile_expr(target)?;
                let byte_off = (field_id.0 * 8) as i32;
                self.emitter.emit(&[0x48, 0x8B, 0x80]);
                self.emitter.emit_i32(byte_off);
                Ok(())
            }
            IrExprKind::Unary { operator, operand } => {
                self.compile_expr(operand)?;
                match operator {
                    UnaryOperator::Negate => {
                        self.emitter.emit_mov_rcx_imm64(i64::MIN as u64);
                        self.emitter.emit(&[0x48, 0x39, 0xC8]);
                        self.emitter.emit_jcc_to(0x84, self.rt.overflow);
                        self.emitter.emit(&[0x48, 0xF7, 0xD8]);
                    }
                    UnaryOperator::Not => {
                        self.emitter.emit(&[0x48, 0x83, 0xF0, 0x01]);
                    }
                }
                Ok(())
            }
            IrExprKind::Binary {
                left,
                operator,
                right,
            } => {
                match operator {
                    BinaryOperator::And => {
                        self.compile_expr(left)?;
                        self.emitter.emit(&[0x48, 0x85, 0xC0]);
                        let jz = self.emitter.emit_jcc_placeholder(0x84);
                        self.compile_expr(right)?;
                        let end = self.emitter.code.len();
                        self.emitter.patch_rel32(jz, end);
                        return Ok(());
                    }
                    BinaryOperator::Or => {
                        self.compile_expr(left)?;
                        self.emitter.emit(&[0x48, 0x85, 0xC0]);
                        let jnz = self.emitter.emit_jcc_placeholder(0x85);
                        self.compile_expr(right)?;
                        let end = self.emitter.code.len();
                        self.emitter.patch_rel32(jnz, end);
                        return Ok(());
                    }
                    _ => {}
                }
                if matches!(operator, BinaryOperator::Equal | BinaryOperator::NotEqual) {
                    match (&left.ty, &right.ty) {
                        (IrType::String, IrType::String) => {
                            self.compile_expr(left)?;
                            self.emitter.emit_u8(0x50);
                            self.compile_expr(right)?;
                            self.emitter.emit(&[0x48, 0x89, 0xC6]);
                            self.emitter.emit_u8(0x5F);
                            self.emitter.emit_call_to(self.rt.str_eq);
                            if matches!(operator, BinaryOperator::NotEqual) {
                                self.emitter.emit(&[0x48, 0x83, 0xF0, 0x01]);
                            }
                            return Ok(());
                        }
                        (IrType::Int, IrType::Int)
                        | (IrType::Bool, IrType::Bool)
                        | (IrType::Unit, IrType::Unit) => {}
                        (lt, rt) => {
                            return Err(NativeError::unsupported(format!(
                                "equality between {lt:?} and {rt:?}"
                            )));
                        }
                    }
                }
                self.compile_expr(left)?;
                self.emitter.emit_u8(0x50);
                self.compile_expr(right)?;
                self.emitter.emit(&[0x48, 0x89, 0xC1]);
                self.emitter.emit_u8(0x58);
                match operator {
                    BinaryOperator::Add => {
                        self.emitter.emit(&[0x48, 0x01, 0xC8]);
                        self.emitter.emit_jcc_to(0x80, self.rt.overflow);
                    }
                    BinaryOperator::Subtract => {
                        self.emitter.emit(&[0x48, 0x29, 0xC8]);
                        self.emitter.emit_jcc_to(0x80, self.rt.overflow);
                    }
                    BinaryOperator::Multiply => {
                        self.emitter.emit(&[0x48, 0x0F, 0xAF, 0xC1]);
                        self.emitter.emit_jcc_to(0x80, self.rt.overflow);
                    }
                    BinaryOperator::Divide | BinaryOperator::Remainder => {
                        self.emitter.emit(&[0x48, 0x85, 0xC9]);
                        self.emitter.emit_jcc_to(0x84, self.rt.div_zero);
                        self.emitter.emit_mov_rdx_imm64(i64::MIN as u64);
                        self.emitter.emit(&[0x48, 0x39, 0xD0]);
                        let jne_ok = self.emitter.emit_jcc_placeholder(0x85);
                        self.emitter.emit(&[0x48, 0x83, 0xF9, 0xFF]);
                        self.emitter.emit_jcc_to(0x84, self.rt.overflow);
                        let div_ok = self.emitter.code.len();
                        self.emitter.patch_rel32(jne_ok, div_ok);
                        self.emitter.emit(&[0x48, 0x99]);
                        self.emitter.emit(&[0x48, 0xF7, 0xF9]);
                        if matches!(operator, BinaryOperator::Remainder) {
                            self.emitter.emit(&[0x48, 0x89, 0xD0]);
                        }
                    }
                    BinaryOperator::Equal
                    | BinaryOperator::NotEqual
                    | BinaryOperator::Less
                    | BinaryOperator::LessEqual
                    | BinaryOperator::Greater
                    | BinaryOperator::GreaterEqual => {
                        if matches!(
                            operator,
                            BinaryOperator::Less
                                | BinaryOperator::LessEqual
                                | BinaryOperator::Greater
                                | BinaryOperator::GreaterEqual
                        ) && left.ty != IrType::Int
                        {
                            return Err(NativeError::unsupported(format!(
                                "ordering comparison on {:?}",
                                left.ty
                            )));
                        }
                        self.emitter.emit(&[0x48, 0x39, 0xC8]);
                        let setcc = match operator {
                            BinaryOperator::Equal => 0x94,
                            BinaryOperator::NotEqual => 0x95,
                            BinaryOperator::Less => 0x9C,
                            BinaryOperator::LessEqual => 0x9E,
                            BinaryOperator::Greater => 0x9F,
                            BinaryOperator::GreaterEqual => 0x9D,
                            _ => unreachable!(),
                        };
                        self.emitter.emit(&[0x0F, setcc, 0xC0]);
                        self.emitter.emit(&[0x48, 0x0F, 0xB6, 0xC0]);
                    }
                    BinaryOperator::And | BinaryOperator::Or => unreachable!(),
                }
                Ok(())
            }
            IrExprKind::Call { target, arguments } => match target {
                IrCallTarget::User(fn_id) => {
                    let _ = self
                        .module
                        .functions
                        .iter()
                        .find(|f| f.id == *fn_id)
                        .ok_or_else(|| NativeError::unsupported("unknown callee"))?;
                    for arg in arguments {
                        self.compile_expr(arg)?;
                        self.emitter.emit_u8(0x50);
                    }
                    let fixup = self.emitter.emit_call_placeholder();
                    self.call_fixups.push((fixup, *fn_id));
                    if !arguments.is_empty() {
                        self.emitter.emit(&[0x48, 0x81, 0xC4]);
                        self.emitter.emit_i32((arguments.len() * 8) as i32);
                    }
                    Ok(())
                }
                IrCallTarget::StructCtor(struct_id) => {
                    let decl = self
                        .module
                        .structs
                        .get(struct_id.0)
                        .ok_or_else(|| NativeError::unsupported("unknown struct id"))?;
                    if arguments.len() != decl.fields.len() {
                        return Err(NativeError::unsupported("struct ctor arity mismatch"));
                    }
                    self.compile_heap_record(None, arguments)
                }
                IrCallTarget::EnumCtor {
                    enum_id,
                    variant_idx,
                } => {
                    let decl = self
                        .module
                        .enums
                        .get(enum_id.0)
                        .ok_or_else(|| NativeError::unsupported("unknown enum id"))?;
                    let variant = decl
                        .variants
                        .get(*variant_idx)
                        .ok_or_else(|| NativeError::unsupported("unknown enum variant"))?;
                    if arguments.len() != variant.fields.len() {
                        return Err(NativeError::unsupported("enum ctor arity mismatch"));
                    }
                    self.compile_heap_record(Some(*variant_idx as u64), arguments)
                }
                IrCallTarget::Std { module, member } => {
                    self.compile_std_call(module, member, arguments)
                }
            },
            other => Err(NativeError::unsupported(format!("expression {other:?}"))),
        }
    }

    fn compile_heap_record(
        &mut self,
        tag: Option<u64>,
        arguments: &[IrExpr],
    ) -> Result<(), NativeError> {
        let header_slots = usize::from(tag.is_some());
        let total_slots = header_slots + arguments.len();
        let alloc_bytes = (total_slots.max(1) * 8) as u64;

        for arg in arguments {
            Self::ensure_supported_type(&arg.ty)?;
            self.compile_expr(arg)?;
            self.emitter.emit_u8(0x50);
        }
        self.emitter.emit_mov_rdi_imm64(alloc_bytes);
        self.emitter.emit_call_to(self.rt.alloc);
        for i in (0..arguments.len()).rev() {
            self.emitter.emit_u8(0x59);
            let off = ((header_slots + i) * 8) as i32;
            self.emitter.emit(&[0x48, 0x89, 0x88]);
            self.emitter.emit_i32(off);
        }
        if let Some(tag_val) = tag {
            self.emitter.emit_mov_rcx_imm64(tag_val);
            self.emitter.emit(&[0x48, 0x89, 0x08]);
        }
        Ok(())
    }

    fn compile_std_call(
        &mut self,
        module: &str,
        member: &str,
        arguments: &[IrExpr],
    ) -> Result<(), NativeError> {
        match (module, member) {
            ("io", "show") if arguments.len() == 1 => {
                let arg = &arguments[0];
                match arg.ty {
                    IrType::String => {
                        self.compile_expr(arg)?;
                        self.emitter.emit(&[0x48, 0x89, 0xC7]);
                        self.emitter.emit_mov_rsi_imm64(1);
                        self.emitter.emit_mov_rdx_imm64(1);
                        self.emitter.emit_call_to(self.rt.write_str_desc);
                        self.emitter.emit(&[0x48, 0x31, 0xC0]);
                        Ok(())
                    }
                    IrType::Int => {
                        self.compile_expr(arg)?;
                        self.emitter.emit(&[0x48, 0x89, 0xC7]);
                        self.emitter.emit_call_to(self.rt.write_int);
                        self.emitter.emit(&[0x48, 0x31, 0xC0]);
                        Ok(())
                    }
                    IrType::Bool => {
                        self.compile_expr(arg)?;
                        self.emitter.emit(&[0x48, 0x89, 0xC7]);
                        self.emitter.emit_call_to(self.rt.write_bool);
                        self.emitter.emit(&[0x48, 0x31, 0xC0]);
                        Ok(())
                    }
                    ref other => Err(NativeError::unsupported(format!("io.show on {other:?}"))),
                }
            }
            ("io", "write") if arguments.len() == 1 && arguments[0].ty == IrType::String => {
                self.compile_expr(&arguments[0])?;
                self.emitter.emit(&[0x48, 0x89, 0xC7]);
                self.emitter.emit_mov_rsi_imm64(1);
                self.emitter.emit_mov_rdx_imm64(0);
                self.emitter.emit_call_to(self.rt.write_str_desc);
                self.emitter.emit(&[0x48, 0x31, 0xC0]);
                Ok(())
            }
            ("io", "show_error") if arguments.len() == 1 && arguments[0].ty == IrType::String => {
                self.compile_expr(&arguments[0])?;
                self.emitter.emit(&[0x48, 0x89, 0xC7]);
                self.emitter.emit_mov_rsi_imm64(2);
                self.emitter.emit_mov_rdx_imm64(1);
                self.emitter.emit_call_to(self.rt.write_str_desc);
                self.emitter.emit(&[0x48, 0x31, 0xC0]);
                Ok(())
            }
            ("text", "byte_length") if arguments.len() == 1 => {
                self.compile_expr(&arguments[0])?;
                self.emitter.emit(&[0x48, 0x8B, 0x40, 0x08]);
                Ok(())
            }
            ("text", "is_empty") if arguments.len() == 1 => {
                self.compile_expr(&arguments[0])?;
                self.emitter.emit(&[0x48, 0x8B, 0x40, 0x08]);
                self.emitter.emit(&[0x48, 0x85, 0xC0]);
                self.emitter.emit(&[0x0F, 0x94, 0xC0]);
                self.emitter.emit(&[0x48, 0x0F, 0xB6, 0xC0]);
                Ok(())
            }
            ("text", "append") if arguments.len() == 2 => {
                self.compile_expr(&arguments[0])?;
                self.emitter.emit_u8(0x50);
                self.compile_expr(&arguments[1])?;
                self.emitter.emit(&[0x48, 0x89, 0xC6]);
                self.emitter.emit_u8(0x5F);
                self.emitter.emit_call_to(self.rt.str_concat);
                Ok(())
            }
            ("text", "starts_with" | "ends_with" | "contains" | "find") if arguments.len() == 2 => {
                self.compile_expr(&arguments[0])?;
                self.emitter.emit_u8(0x50);
                self.compile_expr(&arguments[1])?;
                self.emitter.emit(&[0x48, 0x89, 0xC6]); // rsi = arg1
                self.emitter.emit_u8(0x5F); // rdi = arg0
                match member {
                    "starts_with" => {
                        let addr = self
                            .rt
                            .str_starts_with
                            .ok_or_else(|| NativeError::unsupported("starts_with missing"))?;
                        self.emitter.emit_call_to(addr);
                    }
                    "ends_with" => {
                        let addr = self
                            .rt
                            .str_ends_with
                            .ok_or_else(|| NativeError::unsupported("ends_with missing"))?;
                        self.emitter.emit_call_to(addr);
                    }
                    "contains" => {
                        let addr = self
                            .rt
                            .str_find
                            .ok_or_else(|| NativeError::unsupported("str_find missing"))?;
                        self.emitter.emit_call_to(addr);
                        self.emitter.emit(&[0x48, 0x85, 0xC0]);
                        self.emitter.emit(&[0x0F, 0x99, 0xC0]); // setns al (rax >= 0)
                        self.emitter.emit(&[0x48, 0x0F, 0xB6, 0xC0]);
                    }
                    "find" => {
                        let addr = self
                            .rt
                            .str_find
                            .ok_or_else(|| NativeError::unsupported("str_find missing"))?;
                        self.emitter.emit_call_to(addr);
                        self.emitter.emit_u8(0x50); // push idx
                        self.emitter.emit_mov_rdi_imm64(16);
                        self.emitter.emit_call_to(self.rt.alloc);
                        self.emitter.emit_u8(0x59); // pop rcx (idx)
                        self.emitter.emit(&[0x48, 0x85, 0xC9]);
                        let js_none = self.emitter.emit_jcc_placeholder(0x88);
                        self.emitter.emit(&[0x48, 0xC7, 0x00, 1, 0, 0, 0]); // Some
                        self.emitter.emit(&[0x48, 0x89, 0x48, 0x08]);
                        let jmp_end = self.emitter.emit_jmp_placeholder();
                        let none = self.emitter.code.len();
                        self.emitter.patch_rel32(js_none, none);
                        self.emitter.emit(&[0x48, 0xC7, 0x00, 0, 0, 0, 0]); // None
                        self.emitter.emit(&[0x48, 0xC7, 0x40, 0x08, 0, 0, 0, 0]);
                        let end = self.emitter.code.len();
                        self.emitter.patch_rel32(jmp_end, end);
                    }
                    _ => unreachable!(),
                }
                Ok(())
            }
            ("text", "trim") if arguments.len() == 1 => {
                let addr = self
                    .rt
                    .str_trim
                    .ok_or_else(|| NativeError::unsupported("trim missing"))?;
                self.compile_expr(&arguments[0])?;
                self.emitter.emit(&[0x48, 0x89, 0xC7]);
                self.emitter.emit_call_to(addr);
                Ok(())
            }
            ("text", "bytes") if arguments.len() == 1 => {
                let addr = self
                    .rt
                    .str_bytes
                    .ok_or_else(|| NativeError::unsupported("str_bytes missing"))?;
                self.compile_expr(&arguments[0])?;
                self.emitter.emit(&[0x48, 0x89, 0xC7]);
                self.emitter.emit_call_to(addr);
                Ok(())
            }
            ("text", "split") if arguments.len() == 2 => {
                let addr = self
                    .rt
                    .str_split
                    .ok_or_else(|| NativeError::unsupported("str_split missing"))?;
                self.compile_expr(&arguments[0])?;
                self.emitter.emit_u8(0x50);
                self.compile_expr(&arguments[1])?;
                self.emitter.emit(&[0x48, 0x89, 0xC6]);
                self.emitter.emit_u8(0x5F);
                self.emitter.emit_call_to(addr);
                Ok(())
            }
            ("text", "replace") if arguments.len() == 3 => {
                let addr = self
                    .rt
                    .str_replace
                    .ok_or_else(|| NativeError::unsupported("str_replace missing"))?;
                self.compile_expr(&arguments[0])?;
                self.emitter.emit_u8(0x50);
                self.compile_expr(&arguments[1])?;
                self.emitter.emit_u8(0x50);
                self.compile_expr(&arguments[2])?;
                self.emitter.emit(&[0x48, 0x89, 0xC2]); // rdx = repl
                self.emitter.emit_u8(0x5E); // rsi = target
                self.emitter.emit_u8(0x5F); // rdi = src
                self.emitter.emit_call_to(addr);
                Ok(())
            }
            ("text", "remove_last") if arguments.len() == 1 => {
                let addr = self
                    .rt
                    .str_remove_last
                    .ok_or_else(|| NativeError::unsupported("str_remove_last missing"))?;
                self.compile_expr(&arguments[0])?;
                self.emitter.emit(&[0x48, 0x89, 0xC7]);
                self.emitter.emit_call_to(addr);
                Ok(())
            }
            ("text", "remove") if arguments.len() == 2 => {
                let addr = self
                    .rt
                    .str_remove
                    .ok_or_else(|| NativeError::unsupported("str_remove missing"))?;
                self.compile_expr(&arguments[0])?;
                self.emitter.emit_u8(0x50);
                self.compile_expr(&arguments[1])?;
                self.emitter.emit(&[0x48, 0x89, 0xC6]); // rsi = idx
                self.emitter.emit_u8(0x5F); // rdi = str_desc
                self.emitter.emit_call_to(addr);
                Ok(())
            }
            ("convert", "to_str") if arguments.len() == 1 => {
                let arg = &arguments[0];
                self.compile_expr(arg)?;
                self.emit_value_to_str(&arg.ty)
            }
            ("convert", "to_int") if arguments.len() == 1 => {
                let addr = self
                    .rt
                    .str_to_int
                    .ok_or_else(|| NativeError::unsupported("str_to_int missing"))?;
                self.compile_expr(&arguments[0])?;
                self.emitter.emit(&[0x48, 0x89, 0xC7]);
                self.emitter.emit_call_to(addr);
                Ok(())
            }
            ("collections", "count")
                if arguments.len() == 1
                    && matches!(arguments[0].ty, IrType::List(_) | IrType::Map(_)) =>
            {
                self.compile_expr(&arguments[0])?;
                self.emitter.emit(&[0x48, 0x8B, 0x40, 0x08]);
                Ok(())
            }
            ("collections", "add")
                if arguments.len() == 2 && matches!(arguments[0].ty, IrType::List(_)) =>
            {
                self.compile_expr(&arguments[0])?;
                self.emitter.emit_u8(0x50);
                self.compile_expr(&arguments[1])?;
                self.emitter.emit(&[0x48, 0x89, 0xC6]);
                self.emitter.emit_u8(0x5F);
                self.emitter.emit_call_to(self.rt.list_add);
                Ok(())
            }
            ("collections", "at")
                if arguments.len() == 2 && matches!(arguments[0].ty, IrType::List(_)) =>
            {
                self.compile_expr(&arguments[0])?;
                self.emitter.emit_u8(0x50);
                self.compile_expr(&arguments[1])?;
                self.emitter.emit(&[0x48, 0x89, 0xC6]);
                self.emitter.emit_u8(0x5F);
                self.emitter.emit_call_to(self.rt.list_at);
                Ok(())
            }
            ("collections", "last")
                if arguments.len() == 1 && matches!(arguments[0].ty, IrType::List(_)) =>
            {
                self.compile_expr(&arguments[0])?;
                self.emitter.emit(&[0x48, 0x8B, 0x48, 0x08]); // len
                self.emitter.emit(&[0x48, 0x85, 0xC9]);
                let jz_none = self.emitter.emit_jcc_placeholder(0x84);
                self.emitter.emit(&[0x48, 0xFF, 0xC9]); // len - 1
                self.emitter.emit(&[0x48, 0x8B, 0x00]); // data_ptr
                self.emitter.emit(&[0x48, 0x8B, 0x04, 0xC8]); // data_ptr[len - 1]
                self.emitter.emit_u8(0x50); // push elem
                self.emitter.emit_mov_rdi_imm64(16);
                self.emitter.emit_call_to(self.rt.alloc);
                self.emitter.emit(&[0x48, 0xC7, 0x00, 1, 0, 0, 0]);
                self.emitter.emit_u8(0x59);
                self.emitter.emit(&[0x48, 0x89, 0x48, 0x08]);
                let jmp_end = self.emitter.emit_jmp_placeholder();
                let none = self.emitter.code.len();
                self.emitter.patch_rel32(jz_none, none);
                self.emitter.emit_mov_rdi_imm64(16);
                self.emitter.emit_call_to(self.rt.alloc);
                self.emitter.emit(&[0x48, 0xC7, 0x00, 0, 0, 0, 0]);
                self.emitter.emit(&[0x48, 0xC7, 0x40, 0x08, 0, 0, 0, 0]);
                let end = self.emitter.code.len();
                self.emitter.patch_rel32(jmp_end, end);
                Ok(())
            }
            ("collections", "remove_last")
                if arguments.len() == 1 && matches!(arguments[0].ty, IrType::List(_)) =>
            {
                self.compile_expr(&arguments[0])?;
                self.emitter.emit_u8(0x50); // push list_ptr
                self.emitter.emit_mov_rdi_imm64(16);
                self.emitter.emit_call_to(self.rt.alloc); // new_hdr
                self.emitter.emit_u8(0x59); // pop old_list
                self.emitter.emit(&[0x48, 0x8B, 0x11]); // data_ptr
                self.emitter.emit(&[0x48, 0x89, 0x10]); // new_hdr.data_ptr = data_ptr (immutable!)
                self.emitter.emit(&[0x48, 0x8B, 0x51, 0x08]); // old_len
                self.emitter.emit(&[0x48, 0x85, 0xD2]);
                let jz_zero = self.emitter.emit_jcc_placeholder(0x84);
                self.emitter.emit(&[0x48, 0xFF, 0xCA]);
                let zero = self.emitter.code.len();
                self.emitter.patch_rel32(jz_zero, zero);
                self.emitter.emit(&[0x48, 0x89, 0x50, 0x08]);
                Ok(())
            }
            ("collections", "clear")
                if arguments.len() == 1
                    && matches!(arguments[0].ty, IrType::List(_) | IrType::Map(_)) =>
            {
                self.compile_expr(&arguments[0])?;
                self.emitter.emit_mov_rdi_imm64(16);
                self.emitter.emit_call_to(self.rt.alloc);
                self.emitter.emit(&[0x48, 0xC7, 0x00, 0, 0, 0, 0]);
                self.emitter.emit(&[0x48, 0xC7, 0x40, 0x08, 0, 0, 0, 0]);
                Ok(())
            }
            ("collections", "extend")
                if arguments.len() == 2
                    && matches!(arguments[0].ty, IrType::List(_))
                    && matches!(arguments[1].ty, IrType::List(_)) =>
            {
                let addr = self
                    .rt
                    .list_extend
                    .ok_or_else(|| NativeError::unsupported("list_extend missing"))?;
                self.compile_expr(&arguments[0])?;
                self.emitter.emit_u8(0x50);
                self.compile_expr(&arguments[1])?;
                self.emitter.emit(&[0x48, 0x89, 0xC6]);
                self.emitter.emit_u8(0x5F);
                self.emitter.emit_call_to(addr);
                Ok(())
            }
            ("collections", "contains")
                if arguments.len() == 2 && matches!(arguments[0].ty, IrType::List(_)) =>
            {
                let IrType::List(inner) = &arguments[0].ty else {
                    unreachable!()
                };
                let helper = match inner.as_ref() {
                    IrType::Int | IrType::Bool | IrType::Unit => self
                        .rt
                        .list_contains_word
                        .ok_or_else(|| NativeError::unsupported("list_contains_word missing"))?,
                    IrType::String => self
                        .rt
                        .list_contains_str
                        .ok_or_else(|| NativeError::unsupported("list_contains_str missing"))?,
                    other => {
                        return Err(NativeError::unsupported(format!(
                            "collections.contains on list<{other:?}>"
                        )));
                    }
                };
                self.compile_expr(&arguments[0])?;
                self.emitter.emit_u8(0x50);
                self.compile_expr(&arguments[1])?;
                self.emitter.emit(&[0x48, 0x89, 0xC6]);
                self.emitter.emit_u8(0x5F);
                self.emitter.emit_call_to(helper);
                Ok(())
            }
            ("collections", "flatten")
                if arguments.len() == 1
                    && matches!(
                        &arguments[0].ty,
                        IrType::List(inner) if matches!(inner.as_ref(), IrType::List(_))
                    ) =>
            {
                let addr = self
                    .rt
                    .list_flatten
                    .ok_or_else(|| NativeError::unsupported("list_flatten missing"))?;
                self.compile_expr(&arguments[0])?;
                self.emitter.emit(&[0x48, 0x89, 0xC7]);
                self.emitter.emit_call_to(addr);
                Ok(())
            }
            ("collections", "map_new") if arguments.is_empty() => {
                self.emitter.emit_mov_rdi_imm64(16);
                self.emitter.emit_call_to(self.rt.alloc);
                self.emitter.emit(&[0x48, 0xC7, 0x00, 0, 0, 0, 0]);
                self.emitter.emit(&[0x48, 0xC7, 0x40, 0x08, 0, 0, 0, 0]);
                Ok(())
            }
            ("collections", "put")
                if arguments.len() == 3
                    && matches!(arguments[0].ty, IrType::Map(_))
                    && arguments[1].ty == IrType::String =>
            {
                let addr = self
                    .rt
                    .map_put
                    .ok_or_else(|| NativeError::unsupported("map_put missing"))?;
                self.compile_expr(&arguments[0])?;
                self.emitter.emit_u8(0x50);
                self.compile_expr(&arguments[1])?;
                self.emitter.emit_u8(0x50);
                self.compile_expr(&arguments[2])?;
                self.emitter.emit(&[0x48, 0x89, 0xC2]); // rdx = val
                self.emitter.emit_u8(0x5E); // rsi = key
                self.emitter.emit_u8(0x5F); // rdi = map
                self.emitter.emit_call_to(addr);
                Ok(())
            }
            ("collections", "contains_key")
                if arguments.len() == 2
                    && matches!(arguments[0].ty, IrType::Map(_))
                    && arguments[1].ty == IrType::String =>
            {
                let addr = self
                    .rt
                    .map_find
                    .ok_or_else(|| NativeError::unsupported("map_find missing"))?;
                self.compile_expr(&arguments[0])?;
                self.emitter.emit_u8(0x50);
                self.compile_expr(&arguments[1])?;
                self.emitter.emit(&[0x48, 0x89, 0xC6]);
                self.emitter.emit_u8(0x5F);
                self.emitter.emit_call_to(addr);
                self.emitter.emit(&[0x48, 0x85, 0xC0]);
                self.emitter.emit(&[0x0F, 0x99, 0xC0]); // setns al (rax >= 0)
                self.emitter.emit(&[0x48, 0x0F, 0xB6, 0xC0]);
                Ok(())
            }
            ("collections", "get_or")
                if arguments.len() == 3
                    && matches!(arguments[0].ty, IrType::Map(_))
                    && arguments[1].ty == IrType::String =>
            {
                let addr = self
                    .rt
                    .map_get_or
                    .ok_or_else(|| NativeError::unsupported("map_get_or missing"))?;
                self.compile_expr(&arguments[0])?;
                self.emitter.emit_u8(0x50);
                self.compile_expr(&arguments[1])?;
                self.emitter.emit_u8(0x50);
                self.compile_expr(&arguments[2])?;
                self.emitter.emit(&[0x48, 0x89, 0xC2]); // rdx = default
                self.emitter.emit_u8(0x5E); // rsi = key
                self.emitter.emit_u8(0x5F); // rdi = map
                self.emitter.emit_call_to(addr);
                Ok(())
            }
            ("collections", "get")
                if arguments.len() == 2
                    && matches!(arguments[0].ty, IrType::Map(_))
                    && arguments[1].ty == IrType::String =>
            {
                let addr = self
                    .rt
                    .map_find
                    .ok_or_else(|| NativeError::unsupported("map_find missing"))?;
                self.compile_expr(&arguments[0])?;
                self.emitter.emit_u8(0x50); // push map
                self.compile_expr(&arguments[1])?;
                self.emitter.emit(&[0x48, 0x89, 0xC6]); // rsi = key
                self.emitter.emit(&[0x48, 0x8B, 0x3C, 0x24]); // rdi = [rsp] (map)
                self.emitter.emit_call_to(addr);
                self.emitter.emit_u8(0x59); // pop rcx (map)
                self.emitter.emit(&[0x48, 0x85, 0xC0]);
                let js_none = self.emitter.emit_jcc_placeholder(0x88);
                self.emitter.emit(&[0x48, 0xC1, 0xE0, 0x04]); // idx * 16
                self.emitter.emit(&[0x48, 0x8B, 0x09]); // entries_ptr
                self.emitter.emit(&[0x48, 0x8B, 0x44, 0x01, 0x08]); // val
                self.emitter.emit_u8(0x50);
                self.emitter.emit_mov_rdi_imm64(16);
                self.emitter.emit_call_to(self.rt.alloc);
                self.emitter.emit(&[0x48, 0xC7, 0x00, 1, 0, 0, 0]);
                self.emitter.emit_u8(0x59);
                self.emitter.emit(&[0x48, 0x89, 0x48, 0x08]);
                let jmp_end = self.emitter.emit_jmp_placeholder();
                let none = self.emitter.code.len();
                self.emitter.patch_rel32(js_none, none);
                self.emitter.emit_mov_rdi_imm64(16);
                self.emitter.emit_call_to(self.rt.alloc);
                self.emitter.emit(&[0x48, 0xC7, 0x00, 0, 0, 0, 0]);
                self.emitter.emit(&[0x48, 0xC7, 0x40, 0x08, 0, 0, 0, 0]);
                let end = self.emitter.code.len();
                self.emitter.patch_rel32(jmp_end, end);
                Ok(())
            }
            ("option", "unwrap") if arguments.len() == 1 => {
                self.compile_expr(&arguments[0])?;
                self.emitter.emit(&[0x48, 0x83, 0x38, 0x01]);
                self.emitter.emit_jcc_to(0x85, self.rt.unwrap_none);
                self.emitter.emit(&[0x48, 0x8B, 0x40, 0x08]);
                Ok(())
            }
            ("option", "is_some") | ("result", "is_ok") if arguments.len() == 1 => {
                self.compile_expr(&arguments[0])?;
                self.emitter.emit(&[0x48, 0x83, 0x38, 0x01]);
                self.emitter.emit(&[0x0F, 0x94, 0xC0]);
                self.emitter.emit(&[0x48, 0x0F, 0xB6, 0xC0]);
                Ok(())
            }
            ("option", "is_none") | ("result", "is_err") if arguments.len() == 1 => {
                self.compile_expr(&arguments[0])?;
                self.emitter.emit(&[0x48, 0x83, 0x38, 0x00]);
                self.emitter.emit(&[0x0F, 0x94, 0xC0]);
                self.emitter.emit(&[0x48, 0x0F, 0xB6, 0xC0]);
                Ok(())
            }
            ("result", "unwrap") if arguments.len() == 1 => {
                self.compile_expr(&arguments[0])?;
                self.emitter.emit(&[0x48, 0x83, 0x38, 0x01]);
                self.emitter.emit_jcc_to(0x85, self.rt.unwrap_err);
                self.emitter.emit(&[0x48, 0x8B, 0x40, 0x08]);
                Ok(())
            }
            ("debug", "fail") if arguments.len() == 1 && arguments[0].ty == IrType::String => {
                let addr = self
                    .rt
                    .debug_fail
                    .ok_or_else(|| NativeError::unsupported("debug.fail missing"))?;
                self.compile_expr(&arguments[0])?;
                self.emitter.emit(&[0x48, 0x89, 0xC7]);
                self.emitter.emit_call_to(addr);
                Ok(())
            }
            ("sys", "args") if arguments.is_empty() => {
                let addr = self
                    .rt
                    .sys_args
                    .ok_or_else(|| NativeError::unsupported("sys.args helper missing"))?;
                self.emitter.emit_call_to(addr);
                Ok(())
            }
            ("fs", "read") if arguments.len() == 1 && arguments[0].ty == IrType::String => {
                let addr = self
                    .rt
                    .fs_read
                    .ok_or_else(|| NativeError::unsupported("fs.read helper missing"))?;
                self.compile_expr(&arguments[0])?;
                self.emitter.emit(&[0x48, 0x89, 0xC7]);
                self.emitter.emit_call_to(addr);
                Ok(())
            }
            ("fs", "read_bytes") if arguments.len() == 1 && arguments[0].ty == IrType::String => {
                let read_addr = self
                    .rt
                    .fs_read
                    .ok_or_else(|| NativeError::unsupported("fs.read helper missing"))?;
                let bytes_addr = self
                    .rt
                    .str_bytes
                    .ok_or_else(|| NativeError::unsupported("str_bytes helper missing"))?;
                self.compile_expr(&arguments[0])?;
                self.emitter.emit(&[0x48, 0x89, 0xC7]);
                self.emitter.emit_call_to(read_addr);
                // If Result is Err (tag == 0), return it unchanged.
                self.emitter.emit(&[0x48, 0x83, 0x38, 0x01]); // cmp qword [rax], 1
                let jne_err = self.emitter.emit_jcc_placeholder(0x85);
                // Ok(str_desc) -> Ok(list<int>)
                self.emitter.emit(&[0x48, 0x8B, 0x78, 0x08]); // mov rdi, [rax + 8]
                self.emitter.emit_call_to(bytes_addr);
                self.emitter.emit_u8(0x50); // push list_hdr
                self.emitter.emit_mov_rdi_imm64(16);
                self.emitter.emit_call_to(self.rt.alloc);
                self.emitter.emit(&[0x48, 0xC7, 0x00, 1, 0, 0, 0]); // tag = Ok
                self.emitter.emit_u8(0x59); // pop list_hdr
                self.emitter.emit(&[0x48, 0x89, 0x48, 0x08]); // payload = list_hdr
                let done = self.emitter.code.len();
                self.emitter.patch_rel32(jne_err, done);
                Ok(())
            }
            ("fs", "write")
                if arguments.len() == 2
                    && arguments[0].ty == IrType::String
                    && arguments[1].ty == IrType::String =>
            {
                let addr = self
                    .rt
                    .fs_write_raw
                    .ok_or_else(|| NativeError::unsupported("fs.write helper missing"))?;
                self.compile_expr(&arguments[0])?;
                self.emitter.emit_u8(0x50); // content_desc
                self.compile_expr(&arguments[1])?; // path_desc
                self.emitter.emit(&[0x48, 0x89, 0xC7]); // mov rdi, rax (path_desc)
                self.emitter.emit_u8(0x58); // pop rax (content_desc)
                self.emitter.emit(&[0x48, 0x8B, 0x30]); // mov rsi, [rax] (ptr)
                self.emitter.emit(&[0x48, 0x8B, 0x50, 0x08]); // mov rdx, [rax + 8] (len)
                self.emitter.emit_call_to(addr);
                Ok(())
            }
            ("fs", "write_bytes")
                if arguments.len() == 2
                    && matches!(arguments[0].ty, IrType::List(_))
                    && arguments[1].ty == IrType::String =>
            {
                let addr = self
                    .rt
                    .fs_write_bytes
                    .ok_or_else(|| NativeError::unsupported("fs.write_bytes helper missing"))?;
                self.compile_expr(&arguments[0])?;
                self.emitter.emit_u8(0x50); // list_int
                self.compile_expr(&arguments[1])?;
                self.emitter.emit(&[0x48, 0x89, 0xC7]); // rdi = path_desc
                self.emitter.emit_u8(0x5E); // pop rsi (list_int)
                self.emitter.emit_call_to(addr);
                Ok(())
            }
            ("math", "wrapping_mul" | "bit_xor" | "bit_and" | "shr_u") if arguments.len() == 2 => {
                self.compile_expr(&arguments[0])?;
                self.emitter.emit_u8(0x50);
                self.compile_expr(&arguments[1])?;
                self.emitter.emit(&[0x48, 0x89, 0xC1]);
                self.emitter.emit_u8(0x58);
                match member {
                    "wrapping_mul" => self.emitter.emit(&[0x48, 0x0F, 0xAF, 0xC1]),
                    "bit_xor" => self.emitter.emit(&[0x48, 0x31, 0xC8]),
                    "bit_and" => self.emitter.emit(&[0x48, 0x21, 0xC8]),
                    "shr_u" => {
                        self.emitter.emit(&[0x48, 0x85, 0xC9]);
                        let jns_nonneg = self.emitter.emit_jcc_placeholder(0x89);
                        self.emitter.emit(&[0x48, 0x31, 0xC9]);
                        let nonneg = self.emitter.code.len();
                        self.emitter.patch_rel32(jns_nonneg, nonneg);
                        self.emitter.emit(&[0x48, 0x83, 0xF9, 0x3F]);
                        let jle_ok = self.emitter.emit_jcc_placeholder(0x8E);
                        self.emitter.emit_mov_rcx_imm64(63);
                        let ok = self.emitter.code.len();
                        self.emitter.patch_rel32(jle_ok, ok);
                        self.emitter.emit(&[0x48, 0xD3, 0xE8]);
                    }
                    _ => unreachable!(),
                }
                Ok(())
            }
            _ => Err(NativeError::unsupported(format!(
                "call target Std {{ module: \"{module}\", member: \"{member}\" }}"
            ))),
        }
    }

    fn emit_value_to_str(&mut self, ty: &IrType) -> Result<(), NativeError> {
        match ty {
            IrType::String => Ok(()),
            IrType::Int => {
                let addr = self
                    .rt
                    .int_to_str
                    .ok_or_else(|| NativeError::unsupported("int_to_str missing"))?;
                self.emitter.emit(&[0x48, 0x89, 0xC7]);
                self.emitter.emit_call_to(addr);
                Ok(())
            }
            IrType::Bool => {
                let true_idx = self
                    .rt
                    .bool_true_idx
                    .ok_or_else(|| NativeError::unsupported("bool true desc missing"))?;
                let false_idx = self
                    .rt
                    .bool_false_idx
                    .ok_or_else(|| NativeError::unsupported("bool false desc missing"))?;
                self.emitter.emit(&[0x48, 0x85, 0xC0]);
                let jz_false = self.emitter.emit_jcc_placeholder(0x84);
                let t_fix = self.emitter.emit_mov_rax_imm64_placeholder();
                self.string_desc_fixups.push((t_fix, true_idx));
                let jmp_end = self.emitter.emit_jmp_placeholder();
                let false_pos = self.emitter.code.len();
                self.emitter.patch_rel32(jz_false, false_pos);
                let f_fix = self.emitter.emit_mov_rax_imm64_placeholder();
                self.string_desc_fixups.push((f_fix, false_idx));
                let end = self.emitter.code.len();
                self.emitter.patch_rel32(jmp_end, end);
                Ok(())
            }
            other => Err(NativeError::unsupported(format!(
                "convert.to_str on {other:?}"
            ))),
        }
    }
}
