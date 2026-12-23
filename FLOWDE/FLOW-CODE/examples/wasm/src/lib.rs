use std::cell::RefCell;
use std::io::Cursor;
use std::slice;

use flowcode::artifact;
use flowcode::compiler::{self, Backend};
use flowcode::parser;
use flowcode::vm;

pub const WASM_BRIDGE_ABI_VERSION: u32 = 1;

thread_local! {
    static RESULT_BUF: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

fn set_result(text: &str) {
    RESULT_BUF.with(|buf| {
        let mut guard = buf.borrow_mut();
        guard.clear();
        guard.extend_from_slice(text.as_bytes());
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn flow_wasm_abi_version() -> u32 {
    WASM_BRIDGE_ABI_VERSION
}

#[unsafe(no_mangle)]
pub extern "C" fn flow_wasm_alloc(len: usize) -> *mut u8 {
    let mut vec = Vec::<u8>::with_capacity(len.max(1));
    let ptr = vec.as_mut_ptr();
    std::mem::forget(vec);
    ptr
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn flow_wasm_free(ptr: *mut u8, len: usize) {
    if !ptr.is_null() {
        unsafe {
            let _ = Vec::from_raw_parts(ptr, 0, len.max(1));
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn flow_wasm_result_ptr() -> *const u8 {
    RESULT_BUF.with(|buf| buf.borrow().as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn flow_wasm_result_len() -> usize {
    RESULT_BUF.with(|buf| buf.borrow().len())
}

/// Parses, type-checks, lowers to verified Typed IR, compiles to `.flowc` bytecode,
/// and executes a single-module FlowCode program inside WebAssembly with OS capabilities disabled.
///
/// Return codes:
/// - `0`: success (stdout stored in result buffer)
/// - `1`: invalid UTF-8 input
/// - `2`: parse error
/// - `3`: type check error
/// - `4`: compile / IR verify error
/// - `5`: capability denied (program requires OS/host capability unavailable in WASM sandbox)
/// - `6`: runtime error
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flow_wasm_run(src_ptr: *const u8, src_len: usize) -> u32 {
    if src_ptr.is_null() && src_len > 0 {
        set_result("null source pointer");
        return 1;
    }
    let slice = if src_len == 0 {
        &[]
    } else {
        unsafe { slice::from_raw_parts(src_ptr, src_len) }
    };
    let Ok(source) = std::str::from_utf8(slice) else {
        set_result("source must be valid UTF-8");
        return 1;
    };
    let module = match parser::parse(source) {
        Ok(m) => m,
        Err(e) => {
            set_result(&format!("parse error: {e}"));
            return 2;
        }
    };
    let checked = match compiler::check_module(module, Vec::new()) {
        Ok(c) => c,
        Err(e) => {
            set_result(&format!("type error: {e}"));
            return 3;
        }
    };
    let compiled = match compiler::compile(&checked, Backend::BytecodeV1) {
        Ok(c) => c,
        Err(e) => {
            set_result(&format!("compile error: {e}"));
            return 4;
        }
    };
    let Some(bytes) = compiled.as_bytes() else {
        set_result("missing bytecode artifact");
        return 4;
    };
    let program = match artifact::decode(bytes) {
        Ok(p) => p,
        Err(e) => {
            set_result(&format!("decode error: {e}"));
            return 4;
        }
    };

    // Enforce sandbox policy: allow stdout/stderr capture buffers only; deny fs/process/stdin/clock/cli_args.
    let caps = &program.capabilities;
    if caps.filesystem || caps.process || caps.stdin || caps.clock || caps.cli_args {
        set_result("CapabilityDenied: OS/host capabilities are disabled in WebAssembly sandbox");
        return 5;
    }

    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    match vm::run(
        &program,
        Cursor::new(Vec::<u8>::new()),
        &mut stdout,
        &mut stderr,
        ".",
        false,
        Vec::new(),
        Vec::new(),
    ) {
        Ok(()) => {
            set_result(&String::from_utf8_lossy(&stdout));
            0
        }
        Err(e) => {
            set_result(&format!("runtime error: {e}"));
            6
        }
    }
}
