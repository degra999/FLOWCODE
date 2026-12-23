use std::ffi::CStr;
use std::ptr;
use std::slice;

use flowcode::compiler::{self, Backend};
use flowcode::ffi::{
    FLOW_FFI_ABI_VERSION, FlowCBuffer, FlowCStatus, FlowEngineHandle, flow_buffer_free,
    flow_engine_call_main, flow_engine_free, flow_engine_last_error, flow_engine_new_from_artifact,
    flow_ffi_abi_version,
};
use flowcode::parser;

fn compile_bytes(src: &str) -> Vec<u8> {
    let module = parser::parse(src).expect("parse");
    let checked = compiler::check_module(module, Vec::new()).expect("check");
    compiler::compile(&checked, Backend::BytecodeV1)
        .expect("compile")
        .as_bytes()
        .expect("bytes")
        .to_vec()
}

#[test]
fn ffi_opaque_handle_executes_artifact_and_cleans_up_safely() {
    assert_eq!(flow_ffi_abi_version(), FLOW_FFI_ABI_VERSION);

    let bytes = compile_bytes("use io\n\n@main\n    \"hello ffi\" -> io.show\n");
    let mut handle: *mut FlowEngineHandle = ptr::null_mut();

    let status = unsafe {
        flow_engine_new_from_artifact(
            bytes.as_ptr(),
            bytes.len(),
            ptr::null(),
            true,
            false,
            false,
            false,
            0,
            &mut handle,
        )
    };
    assert_eq!(status, FlowCStatus::Ok);
    assert!(!handle.is_null());

    let mut out_buf = FlowCBuffer::empty();
    let mut err_buf = FlowCBuffer::empty();
    let run_status = unsafe { flow_engine_call_main(handle, &mut out_buf, &mut err_buf) };
    assert_eq!(run_status, FlowCStatus::Ok);

    let stdout = unsafe {
        let s = slice::from_raw_parts(out_buf.ptr, out_buf.len);
        String::from_utf8(s.to_vec()).expect("utf8 stdout")
    };
    assert_eq!(stdout, "hello ffi\n");
    assert!(unsafe { flow_engine_last_error(handle) }.is_null());

    unsafe {
        flow_buffer_free(out_buf);
        flow_buffer_free(err_buf);
        flow_engine_free(handle);
        // Freeing null must be a safe no-op.
        flow_engine_free(ptr::null_mut());
    }
}

#[test]
fn ffi_rejects_nulls_bad_artifacts_and_denied_capabilities() {
    let mut handle: *mut FlowEngineHandle = ptr::null_mut();
    assert_eq!(
        unsafe {
            flow_engine_new_from_artifact(
                ptr::null(),
                0,
                ptr::null(),
                false,
                false,
                false,
                false,
                0,
                ptr::null_mut(),
            )
        },
        FlowCStatus::NullPointer
    );
    assert_eq!(
        unsafe {
            flow_engine_new_from_artifact(
                ptr::null(),
                8,
                ptr::null(),
                false,
                false,
                false,
                false,
                0,
                &mut handle,
            )
        },
        FlowCStatus::NullPointer
    );
    assert_eq!(
        unsafe { flow_engine_call_main(ptr::null_mut(), ptr::null_mut(), ptr::null_mut()) },
        FlowCStatus::NullPointer
    );

    let bad = b"NOT_FLWC";
    assert_eq!(
        unsafe {
            flow_engine_new_from_artifact(
                bad.as_ptr(),
                bad.len(),
                ptr::null(),
                true,
                true,
                false,
                false,
                0,
                &mut handle,
            )
        },
        FlowCStatus::DecodeError
    );

    let fs_bytes =
        compile_bytes("use fs\nuse io\n\n@main\n    fs.exists \"a\" | false -> io.show\n");
    assert_eq!(
        unsafe {
            flow_engine_new_from_artifact(
                fs_bytes.as_ptr(),
                fs_bytes.len(),
                ptr::null(),
                true,
                false,
                false,
                false,
                0,
                &mut handle,
            )
        },
        FlowCStatus::CapabilityDenied
    );

    let fail_bytes = compile_bytes("use debug\n\n@main\n    debug.fail \"boom\"\n");
    assert_eq!(
        unsafe {
            flow_engine_new_from_artifact(
                fail_bytes.as_ptr(),
                fail_bytes.len(),
                ptr::null(),
                false,
                false,
                false,
                false,
                0,
                &mut handle,
            )
        },
        FlowCStatus::Ok
    );
    assert_eq!(
        unsafe { flow_engine_call_main(handle, ptr::null_mut(), ptr::null_mut()) },
        FlowCStatus::RuntimeError
    );
    let err_ptr = unsafe { flow_engine_last_error(handle) };
    assert!(!err_ptr.is_null());
    let err_msg = unsafe { CStr::from_ptr(err_ptr) }
        .to_str()
        .expect("utf8 error");
    assert!(err_msg.contains("boom"), "unexpected error: {err_msg}");
    unsafe { flow_engine_free(handle) };
}
