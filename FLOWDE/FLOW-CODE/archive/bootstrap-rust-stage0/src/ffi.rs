//! Stable versioned C ABI (`FLOW_FFI_ABI_VERSION = 1`) exposing FlowCode strictly through
//! opaque handles and caller-freed buffers. No internal AST, `Value`, or VM layouts cross
//! the ABI boundary.

use std::ffi::{CString, c_char};
use std::path::PathBuf;
use std::ptr;
use std::slice;

use crate::embed::{FlowEngine, HostCapabilities};

/// Public C FFI ABI version. Breaking changes to structs, status codes, or signatures
/// must increment this constant.
pub const FLOW_FFI_ABI_VERSION: u32 = 1;

/// Status codes returned across the C ABI boundary.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlowCStatus {
    Ok = 0,
    NullPointer = 1,
    InvalidUtf8 = 2,
    DecodeError = 3,
    CapabilityDenied = 4,
    RuntimeError = 5,
    Cancelled = 6,
    BudgetExceeded = 7,
}

/// Owned byte buffer allocated by FlowCode and released with `flow_buffer_free`.
#[repr(C)]
pub struct FlowCBuffer {
    pub ptr: *mut u8,
    pub len: usize,
    pub cap: usize,
}

impl FlowCBuffer {
    pub fn empty() -> Self {
        Self {
            ptr: ptr::null_mut(),
            len: 0,
            cap: 0,
        }
    }

    fn from_vec(mut vec: Vec<u8>) -> Self {
        let out = Self {
            ptr: vec.as_mut_ptr(),
            len: vec.len(),
            cap: vec.capacity(),
        };
        std::mem::forget(vec);
        out
    }
}

/// Opaque runtime handle. Hosts never inspect its internal fields.
pub struct FlowEngineHandle {
    engine: FlowEngine,
    last_error: Option<CString>,
}

impl FlowEngineHandle {
    fn set_error(&mut self, message: &str) {
        let sanitized = message.replace('\0', " ");
        self.last_error = CString::new(sanitized).ok();
    }
}

/// Returns the compiled C FFI ABI version (`FLOW_FFI_ABI_VERSION`).
#[unsafe(no_mangle)]
pub extern "C" fn flow_ffi_abi_version() -> u32 {
    FLOW_FFI_ABI_VERSION
}

/// Creates a new opaque `FlowEngineHandle` from a verified `.flowc` artifact buffer.
///
/// # Safety
/// - `artifact_ptr` must be valid for `artifact_len` readable bytes (or null to receive `NullPointer`).
/// - `out_handle` must be a valid, aligned writable pointer (or null to receive `NullPointer`).
/// - `project_root` (when non-null) must be a valid NUL-terminated UTF-8 C string.
/// - Returned handles must be freed exactly once with `flow_engine_free`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flow_engine_new_from_artifact(
    artifact_ptr: *const u8,
    artifact_len: usize,
    project_root: *const c_char,
    allow_stdout: bool,
    allow_stderr: bool,
    allow_clock: bool,
    allow_filesystem: bool,
    step_budget: usize,
    out_handle: *mut *mut FlowEngineHandle,
) -> FlowCStatus {
    if out_handle.is_null() {
        return FlowCStatus::NullPointer;
    }
    unsafe {
        *out_handle = ptr::null_mut();
    }
    if artifact_ptr.is_null() && artifact_len > 0 {
        return FlowCStatus::NullPointer;
    }
    let root = if project_root.is_null() {
        PathBuf::from(".")
    } else {
        let cstr = unsafe { std::ffi::CStr::from_ptr(project_root) };
        match cstr.to_str() {
            Ok(s) => PathBuf::from(s),
            Err(_) => return FlowCStatus::InvalidUtf8,
        }
    };
    let bytes = if artifact_len == 0 {
        &[]
    } else {
        unsafe { slice::from_raw_parts(artifact_ptr, artifact_len) }
    };
    let caps = HostCapabilities::deny_all()
        .allow_stdout(allow_stdout)
        .allow_stderr(allow_stderr)
        .allow_clock(allow_clock)
        .allow_filesystem(allow_filesystem)
        .with_step_budget(if step_budget == 0 {
            1_000_000
        } else {
            step_budget
        });
    match FlowEngine::from_artifact_bytes(bytes, root, caps) {
        Ok(engine) => {
            let boxed = Box::new(FlowEngineHandle {
                engine,
                last_error: None,
            });
            unsafe {
                *out_handle = Box::into_raw(boxed);
            }
            FlowCStatus::Ok
        }
        Err(crate::embed::EmbedError::CapabilityDenied { .. }) => FlowCStatus::CapabilityDenied,
        Err(_) => FlowCStatus::DecodeError,
    }
}

/// Calls `@main` on an opaque engine handle and writes captured stdout/stderr into caller buffers.
///
/// # Safety
/// - `handle` must be a valid pointer returned by `flow_engine_new_from_artifact`.
/// - `out_stdout` and `out_stderr`, if non-null, must be valid writable pointers; returned buffers
///   must be released with `flow_buffer_free`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flow_engine_call_main(
    handle: *mut FlowEngineHandle,
    out_stdout: *mut FlowCBuffer,
    out_stderr: *mut FlowCBuffer,
) -> FlowCStatus {
    if handle.is_null() {
        return FlowCStatus::NullPointer;
    }
    if !out_stdout.is_null() {
        unsafe {
            *out_stdout = FlowCBuffer::empty();
        }
    }
    if !out_stderr.is_null() {
        unsafe {
            *out_stderr = FlowCBuffer::empty();
        }
    }
    let state = unsafe { &mut *handle };
    state.last_error = None;
    match state.engine.call_main(Vec::new(), None) {
        Ok(host_out) => {
            if !out_stdout.is_null() {
                unsafe {
                    *out_stdout = FlowCBuffer::from_vec(host_out.stdout.into_bytes());
                }
            }
            if !out_stderr.is_null() {
                unsafe {
                    *out_stderr = FlowCBuffer::from_vec(host_out.stderr.into_bytes());
                }
            }
            FlowCStatus::Ok
        }
        Err(crate::embed::EmbedError::Cancelled) => {
            state.set_error("execution cancelled by host");
            FlowCStatus::Cancelled
        }
        Err(crate::embed::EmbedError::BudgetExceeded { limit }) => {
            state.set_error(&format!("step budget exceeded ({limit})"));
            FlowCStatus::BudgetExceeded
        }
        Err(crate::embed::EmbedError::CapabilityDenied { message, .. }) => {
            state.set_error(&message);
            FlowCStatus::CapabilityDenied
        }
        Err(err) => {
            state.set_error(&err.to_string());
            FlowCStatus::RuntimeError
        }
    }
}

/// Returns a borrowed NUL-terminated UTF-8 pointer to the most recent error on `handle`,
/// or NULL if the last call succeeded. Valid until the next call on `handle` or `flow_engine_free`.
///
/// # Safety
/// - `handle` must be null or a valid pointer returned by `flow_engine_new_from_artifact`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flow_engine_last_error(handle: *const FlowEngineHandle) -> *const c_char {
    if handle.is_null() {
        return ptr::null();
    }
    let state = unsafe { &*handle };
    state
        .last_error
        .as_ref()
        .map_or(ptr::null(), |s| s.as_ptr())
}

/// Frees a `FlowCBuffer` returned by `flow_engine_call_main`. Safe to call on empty buffers.
///
/// # Safety
/// - `buffer` must have been returned by this library and must not be freed twice.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flow_buffer_free(buffer: FlowCBuffer) {
    if !buffer.ptr.is_null() && buffer.cap > 0 {
        unsafe {
            let _ = Vec::from_raw_parts(buffer.ptr, buffer.len, buffer.cap);
        }
    }
}

/// Releases an opaque `FlowEngineHandle`. Safe to call with NULL.
///
/// # Safety
/// - Non-null `handle` must have been allocated by `flow_engine_new_from_artifact` and freed once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flow_engine_free(handle: *mut FlowEngineHandle) {
    if !handle.is_null() {
        unsafe {
            drop(Box::from_raw(handle));
        }
    }
}
