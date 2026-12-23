use std::fs;
use std::io::Cursor;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use flowcode::artifact;
use flowcode::compiler::{self, Backend};
use flowcode::embed::{CancelHandle, EmbedError, FlowEngine, HostCapabilities};
use flowcode::ir::CapabilitySet;
use flowcode::parser;
use flowcode::runtime;
use flowcode::vm;

fn unique_temp_dir(label: &str) -> PathBuf {
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("flowcode_roadmap_{label}_{nanos}_{seq}"));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn portable_stdlib_classification_separates_os_capabilities() {
    assert!(CapabilitySet::is_portable_std_call("math", "abs"));
    assert!(CapabilitySet::is_portable_std_call("text", "replace"));
    assert!(CapabilitySet::is_portable_std_call("collections", "sort"));
    assert!(CapabilitySet::is_portable_std_call("char", "is_digit"));
    assert!(CapabilitySet::is_portable_std_call("convert", "to_int"));
    assert!(CapabilitySet::is_portable_std_call("option", "unwrap"));
    assert!(CapabilitySet::is_portable_std_call("result", "unwrap"));
    assert!(CapabilitySet::is_portable_std_call("debug", "assert"));
    assert!(CapabilitySet::is_portable_std_call("sys", "target_os"));

    assert!(!CapabilitySet::is_portable_std_call("fs", "read"));
    assert!(!CapabilitySet::is_portable_std_call("sys", "run"));
    assert!(!CapabilitySet::is_portable_std_call("sys", "args"));
    assert!(!CapabilitySet::is_portable_std_call("sys", "now"));
    assert!(!CapabilitySet::is_portable_std_call("sys", "wait"));
    assert!(!CapabilitySet::is_portable_std_call("io", "ask"));
    assert!(!CapabilitySet::is_portable_std_call("io", "show"));
    assert!(!CapabilitySet::is_portable_std_call("io", "show_error"));
    assert!(!CapabilitySet::is_portable_std_call("debug", "print"));
}

#[cfg(unix)]
#[test]
fn cancel_handle_kills_running_subprocess_promptly() {
    let dir = unique_temp_dir("cancel_proc");
    let src_path = dir.join("slow.flow");
    fs::write(
        &src_path,
        "use sys\nuse result\nuse io\n\n@main\n    sys.run [\"sleep\", \"10\"] -> result.unwrap -> out\n    out.stdout -> io.show\n",
    )
    .expect("write slow.flow");

    let caps = HostCapabilities::allow_safe_io().allow_process(true);
    let engine = FlowEngine::from_source_file(&src_path, caps).expect("build engine");
    let cancel = CancelHandle::new();
    let trigger = cancel.clone();

    let handle = thread::spawn(move || {
        thread::sleep(Duration::from_millis(120));
        trigger.cancel();
    });

    let start = Instant::now();
    let res = engine.call_main(Vec::new(), Some(&cancel));
    let elapsed = start.elapsed();
    handle.join().expect("join cancel thread");

    assert_eq!(res.expect_err("must cancel"), EmbedError::Cancelled);
    assert!(
        elapsed < Duration::from_secs(2),
        "subprocess cancellation took too long: {elapsed:?}"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cancel_handle_interrupts_sys_wait_promptly() {
    let dir = unique_temp_dir("cancel_wait");
    let src_path = dir.join("wait.flow");
    fs::write(&src_path, "use sys\n\n@main\n    sys.wait 5000\n").expect("write wait.flow");

    let engine = FlowEngine::from_source_file(&src_path, HostCapabilities::allow_safe_io())
        .expect("build engine");
    let cancel = CancelHandle::new();
    let trigger = cancel.clone();
    let handle = thread::spawn(move || {
        thread::sleep(Duration::from_millis(80));
        trigger.cancel();
    });

    let start = Instant::now();
    let res = engine.call_main(Vec::new(), Some(&cancel));
    let elapsed = start.elapsed();
    handle.join().expect("join cancel thread");

    assert_eq!(res.expect_err("must cancel wait"), EmbedError::Cancelled);
    assert!(
        elapsed < Duration::from_secs(1),
        "wait cancellation took too long: {elapsed:?}"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn deterministic_malformed_source_and_artifact_inputs_never_panic() {
    let malformed_sources = [
        "",
        "@@@",
        "#\n    a:int",
        "@main\n    (((",
        "use ",
        "@main\n    \"unterminated",
        "@main\n    x -> match\n        ",
        "@main\n    [1, 2, [3, [4, [5",
        "\t\t\t@main\n\t\t\t1",
        "#[unknown_attr]\n@foo\n    1 -> back",
    ];
    for src in malformed_sources {
        let _ = parser::parse(src);
    }

    let mut seed: u64 = 0x1234_5678_9abc_def0;
    for len in [0usize, 1, 4, 8, 16, 24, 64, 128] {
        let mut buf = vec![0u8; len];
        for b in &mut buf {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            *b = (seed >> 32) as u8;
        }
        let _ = artifact::decode(&buf);
    }
}

#[test]
fn stage1_compiled_artifact_debugs_and_runs_without_rustc_on_path() {
    let bin = env!("CARGO_BIN_EXE_flowcode");
    let dir = unique_temp_dir("clean_env_stage1");

    let stage1_src = fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/compiler_fc/main.flow"
    ))
    .expect("read compiler_fc/main.flow");
    let module = parser::parse(&stage1_src).expect("parse compiler_fc");
    let checked = compiler::check_module(module, Vec::new()).expect("check compiler_fc");
    let stage1_bytes = compiler::compile(&checked, Backend::BytecodeV1)
        .expect("compile stage1")
        .as_bytes()
        .expect("stage1 bytes")
        .to_vec();
    let stage1_path = dir.join("stage1.flowc");
    fs::write(&stage1_path, &stage1_bytes).expect("write stage1.flowc");

    let sample_src =
        "use io\n\n@double n:int\n    n + n -> back\n\n@main\n    21 -> double -> io.show\n";
    fs::write(dir.join("sample.flow"), sample_src).expect("write sample.flow");

    // Compile sample.flow -> sample.flowc using Stage 1 on VM with clean PATH (no rustc/cargo)
    let compile_out = Command::new(bin)
        .env("PATH", "/usr/bin:/bin")
        .args(["exec"])
        .arg(&stage1_path)
        .args(["--", "sample.flow", "sample.flowc"])
        .current_dir(&dir)
        .output()
        .expect("run stage1 without rustc");
    assert!(
        compile_out.status.success(),
        "stage1 exec failed: {}",
        String::from_utf8_lossy(&compile_out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&compile_out.stdout),
        "compiled sample.flow -> sample.flowc\n"
    );

    // Run compiled artifact via VM without rustc
    let sample_bytes = fs::read(dir.join("sample.flowc")).expect("read sample.flowc");
    let decoded = artifact::decode(&sample_bytes).expect("decode sample.flowc");
    let mut out = Vec::new();
    let mut err = Vec::new();
    vm::run(
        &decoded,
        Cursor::new(Vec::<u8>::new()),
        &mut out,
        &mut err,
        &dir,
        false,
        Vec::new(),
        Vec::new(),
    )
    .expect("run sample.flowc");
    assert_eq!(String::from_utf8_lossy(&out), "42\n");

    // Debug compiled artifact via `flow debug --json` without rustc
    use std::io::Write;
    let mut child = Command::new(bin)
        .env("PATH", "/usr/bin:/bin")
        .args(["debug", "--json"])
        .arg(dir.join("sample.flowc"))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("spawn flow debug");
    {
        let stdin = child.stdin.as_mut().expect("stdin");
        stdin
            .write_all(b"break double\ncontinue\nbacktrace\ncontinue\n")
            .expect("write debugger commands");
    }
    let dbg_out = child.wait_with_output().expect("wait flow debug");
    assert!(
        dbg_out.status.success(),
        "flow debug failed: {}",
        String::from_utf8_lossy(&dbg_out.stderr)
    );
    let dbg_stdout = String::from_utf8_lossy(&dbg_out.stdout);
    assert!(
        dbg_stdout.contains("\"double\""),
        "expected double frame in: {dbg_stdout}"
    );
    assert!(
        dbg_stdout.contains("42"),
        "expected program output 42 in: {dbg_stdout}"
    );

    // Also run `flow test` without rustc
    fs::write(
        dir.join("test_clean.flow"),
        "use debug\n\n#[test]\n@passes\n    2 + 2 == 4 -> debug.assert\n",
    )
    .expect("write test_clean.flow");
    let test_out = Command::new(bin)
        .env("PATH", "/usr/bin:/bin")
        .args(["test"])
        .arg(&dir)
        .output()
        .expect("run flow test without rustc");
    assert!(
        test_out.status.success(),
        "flow test failed: {}",
        String::from_utf8_lossy(&test_out.stderr)
    );

    // Ensure interpreter matches Stage 1 output
    let parsed_sample = parser::parse(sample_src).expect("parse sample");
    let mut interp_out = Vec::new();
    runtime::run(
        &parsed_sample,
        Cursor::new(Vec::<u8>::new()),
        &mut interp_out,
    )
    .expect("interp sample");
    assert_eq!(out, interp_out);

    let _ = fs::remove_dir_all(&dir);
}
