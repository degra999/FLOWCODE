use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flowcode::compiler::{self, Backend};
use flowcode::embed::{
    AppManifest, CancelHandle, EMBED_API_VERSION, EmbedError, EmbedValue, FlowEngine,
    HostCapabilities,
};

fn unique_temp_dir(label: &str) -> PathBuf {
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("flowcode_embed_{label}_{nanos}_{seq}"));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn manifest_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/phase4/task_counter")
}

#[test]
fn api_version_matches_contract_constant() {
    assert_eq!(FlowEngine::api_version(), EMBED_API_VERSION);
    assert_eq!(EMBED_API_VERSION, 1);
}

#[test]
fn task_counter_manifest_runs_gui_logic_end_to_end_via_dtos() {
    let path = manifest_dir().join("flowapp.toml");
    let (manifest, engine) = FlowEngine::from_manifest(&path, HostCapabilities::allow_safe_io())
        .expect("load task_counter manifest");

    assert_eq!(manifest.name, "task_counter");
    assert_eq!(manifest.version, "0.1.0");
    assert!(manifest.entry.ends_with("main.flow"));
    let ui_path = manifest.ui.expect("ui schema path");
    assert!(ui_path.ends_with("ui/app.slint"));
    assert!(ui_path.is_file(), "Slint UI schema file must exist");

    assert_eq!(engine.required_capabilities(), vec!["stdout"]);
    let exports = engine.exported_functions();
    for expected in [
        "initial_state",
        "add_task",
        "complete_task",
        "summary_text",
        "main",
    ] {
        assert!(
            exports.iter().any(|name| name == expected),
            "missing exported function `{expected}` in {exports:?}"
        );
    }

    let (s0, out0) = engine
        .call("initial_state", vec![], None)
        .expect("initial_state");
    assert_eq!(out0.stdout, "");
    assert_eq!(out0.stderr, "");
    assert_eq!(
        s0,
        EmbedValue::Struct {
            name: "CounterState".to_owned(),
            fields: vec![
                ("total".to_owned(), EmbedValue::Int(0)),
                ("done".to_owned(), EmbedValue::Int(0)),
            ],
        }
    );

    let (s1, _) = engine.call("add_task", vec![s0], None).expect("add_task 1");
    let (s2, _) = engine.call("add_task", vec![s1], None).expect("add_task 2");
    let (s3, _) = engine
        .call("complete_task", vec![s2], None)
        .expect("complete_task");
    let (summary, _) = engine
        .call("summary_text", vec![s3], None)
        .expect("summary_text");
    assert_eq!(
        summary,
        EmbedValue::String("total=2 done=1 remaining=1".to_owned())
    );

    let main_out = engine
        .call_main(vec![], None)
        .expect("call_main captures stdout");
    assert_eq!(main_out.stdout.trim(), "total=2 done=1 remaining=1");
    assert_eq!(main_out.stderr, "");
}

#[test]
fn loads_precompiled_flowc_artifact_bytes() {
    let entry = manifest_dir().join("main.flow");
    let project = compiler::check_project(&entry).expect("check task_counter");
    let built = compiler::compile(&project, Backend::BytecodeV1).expect("compile BytecodeV1");
    let bytes = built.as_bytes().expect("artifact bytes");

    let engine = FlowEngine::from_artifact_bytes(
        bytes,
        manifest_dir(),
        HostCapabilities::deny_all().allow_stdout(true),
    )
    .expect("load artifact bytes");

    let out = engine.call_main(vec![], None).expect("run artifact");
    assert_eq!(out.stdout.trim(), "total=2 done=1 remaining=1");
}

#[test]
fn default_deny_capabilities_block_io_fs_and_process() {
    let dir = unique_temp_dir("caps");

    let stdout_src = dir.join("stdout.flow");
    fs::write(&stdout_src, "use io\n\n@main\n    \"hi\" -> io.show\n").unwrap();
    let err = FlowEngine::from_source_file(&stdout_src, HostCapabilities::deny_all())
        .err()
        .expect("stdout must be denied by default");
    assert!(matches!(
        err,
        EmbedError::CapabilityDenied {
            capability: "stdout",
            ..
        }
    ));

    let fs_src = dir.join("fs.flow");
    fs::write(
        &fs_src,
        "use fs\nuse io\n\n@main\n    \"a.txt\" -> fs.exists | false -> ok\n    \"$ok\" -> io.show\n",
    )
    .unwrap();
    let err = FlowEngine::from_source_file(&fs_src, HostCapabilities::allow_safe_io())
        .err()
        .expect("filesystem must be denied unless granted");
    assert!(matches!(
        err,
        EmbedError::CapabilityDenied {
            capability: "filesystem",
            ..
        }
    ));

    let proc_src = dir.join("proc.flow");
    fs::write(
        &proc_src,
        "use sys\nuse io\n\n@empty_output\n    ProcessOutput 0 \"\" \"\" -> back\n\n@main\n    [\"echo\", \"hi\"] -> sys.run | fail problem\n        problem.message -> io.show\n        empty_output -> back\n    -> output\n    output.stdout -> io.show\n",
    )
    .unwrap();
    let err = FlowEngine::from_source_file(&proc_src, HostCapabilities::allow_safe_io())
        .err()
        .expect("process must be denied unless granted");
    assert!(matches!(
        err,
        EmbedError::CapabilityDenied {
            capability: "process",
            ..
        }
    ));

    // Manifest acts as an upper bound even when host grants allow_safe_io().
    let restricted_manifest = dir.join("flowapp.toml");
    fs::write(
        &restricted_manifest,
        "name = \"no_stdout\"\nversion = \"0.1.0\"\nentry = \"stdout.flow\"\ncapabilities = []\n",
    )
    .unwrap();
    let err = FlowEngine::from_manifest(&restricted_manifest, HostCapabilities::allow_safe_io())
        .err()
        .expect("manifest intersection must deny undeclared stdout capability");
    assert!(matches!(
        err,
        EmbedError::CapabilityDenied {
            capability: "stdout",
            ..
        }
    ));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn manifest_rejects_traversal_absolute_paths_and_unknown_capabilities() {
    let base = Path::new("/tmp/flowapp_test");

    let traversal =
        "name = \"bad\"\nversion = \"0.1.0\"\nentry = \"../escape.flow\"\ncapabilities = []\n";
    assert!(matches!(
        AppManifest::parse(traversal, base),
        Err(EmbedError::ManifestError(_))
    ));

    let ui_traversal = "name = \"bad\"\nversion = \"0.1.0\"\nentry = \"main.flow\"\nui = \"../../ui.slint\"\ncapabilities = []\n";
    assert!(matches!(
        AppManifest::parse(ui_traversal, base),
        Err(EmbedError::ManifestError(_))
    ));

    let absolute =
        "name = \"bad\"\nversion = \"0.1.0\"\nentry = \"/etc/passwd\"\ncapabilities = []\n";
    assert!(matches!(
        AppManifest::parse(absolute, base),
        Err(EmbedError::ManifestError(_))
    ));

    let unknown_cap = "name = \"bad\"\nversion = \"0.1.0\"\nentry = \"main.flow\"\ncapabilities = [\"network\"]\n";
    assert!(matches!(
        AppManifest::parse(unknown_cap, base),
        Err(EmbedError::ManifestError(_))
    ));
}

#[test]
fn step_budget_stops_runaway_loop_cleanly() {
    let dir = unique_temp_dir("budget");
    let src = dir.join("loop.flow");
    fs::write(
        &src,
        "@spin\n    0 -> set n\n    loop n < 1000000\n        n + 1 -> n\n    n -> back\n\n@main\n    spin -> _\n",
    )
    .unwrap();

    let engine =
        FlowEngine::from_source_file(&src, HostCapabilities::deny_all().with_step_budget(25))
            .expect("compile loop");
    let err = engine
        .call("spin", vec![], None)
        .expect_err("step budget should abort runaway loop");
    assert_eq!(err, EmbedError::BudgetExceeded { limit: 25 });

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cooperative_cancel_stops_engine_running_on_another_thread() {
    let dir = unique_temp_dir("cancel");
    let src = dir.join("spin.flow");
    fs::write(
        &src,
        "@spin\n    0 -> set n\n    loop n < 50000000\n        n + 1 -> n\n    n -> back\n\n@main\n    spin -> _\n",
    )
    .unwrap();

    let engine = FlowEngine::from_source_file(
        &src,
        HostCapabilities::deny_all().with_step_budget(500_000_000),
    )
    .expect("compile spin");
    let cancel = CancelHandle::new();
    let trigger = cancel.clone();

    // Proves FlowEngine is Send and can run off the GUI thread.
    let worker = thread::spawn(move || engine.call("spin", vec![], Some(&cancel)));
    thread::sleep(Duration::from_millis(15));
    trigger.cancel();

    let res = worker.join().expect("worker must not panic");
    assert_eq!(res, Err(EmbedError::Cancelled));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn runtime_error_returns_structured_stack_trace_and_rejects_bad_calls() {
    let dir = unique_temp_dir("runtime");
    let src = dir.join("err.flow");
    fs::write(
        &src,
        "@_secret\n    42 -> back\n\n@inner a:int b:int\n    a / b -> back\n\n@outer x:int\n    inner x 0 -> back\n\n@main\n    outer 10 -> _\n",
    )
    .unwrap();

    let engine = FlowEngine::from_source_file(&src, HostCapabilities::deny_all())
        .expect("compile error sample");

    assert!(matches!(
        engine.call("_secret", vec![], None),
        Err(EmbedError::FunctionNotFound(_))
    ));
    assert!(matches!(
        engine.call("outer", vec![], None),
        Err(EmbedError::InvalidArguments(_))
    ));

    let err = engine
        .call("outer", vec![EmbedValue::Int(10)], None)
        .expect_err("division by zero must fail cleanly");
    match err {
        EmbedError::Runtime { stack_trace, .. } => {
            assert!(
                !stack_trace.is_empty(),
                "expected non-empty stack trace in EmbedError::Runtime"
            );
            assert!(
                stack_trace.iter().any(|f| f.function == "inner"),
                "expected @inner in stack trace: {stack_trace:?}"
            );
            assert!(
                stack_trace.iter().any(|f| f.function == "outer"),
                "expected @outer in stack trace: {stack_trace:?}"
            );
        }
        other => panic!("expected EmbedError::Runtime, got {other:?}"),
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn strip_debug_produces_smaller_deterministic_artifact_with_identical_behavior() {
    let entry = manifest_dir().join("main.flow");
    let engine = FlowEngine::from_source_file(&entry, HostCapabilities::allow_safe_io())
        .expect("compile task_counter");

    let debug_bytes = engine.artifact_bytes(false);
    let release_a = engine.artifact_bytes(true);
    let release_b = engine.artifact_bytes(true);

    assert_eq!(
        release_a, release_b,
        "stripped artifact must be deterministic"
    );
    assert!(
        release_a.len() < debug_bytes.len(),
        "stripped artifact ({} B) must be smaller than debug artifact ({} B)",
        release_a.len(),
        debug_bytes.len()
    );

    let stripped_engine = FlowEngine::from_artifact_bytes(
        &release_a,
        manifest_dir(),
        HostCapabilities::allow_safe_io(),
    )
    .expect("load stripped artifact");
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    stripped_engine
        .run_main_with_io(
            std::io::Cursor::new(Vec::<u8>::new()),
            &mut stdout,
            &mut stderr,
            vec![],
            None,
        )
        .expect("run stripped artifact");
    assert_eq!(
        String::from_utf8_lossy(&stdout).trim(),
        "total=2 done=1 remaining=1"
    );
    assert!(stderr.is_empty());

    // Ensure debugger still inspects locals gracefully via `_localN` fallback when stripped.
    let mut dbg_out = Vec::new();
    let mut session = flowcode::debugger::DebugSession::new(
        std::io::Cursor::new("break add_task\ncontinue\nlocals\ncontinue\ncontinue\n"),
        &mut dbg_out,
        Vec::new(),
        true,
    );
    stripped_engine
        .debug_main_with_io(
            &mut session,
            std::io::Cursor::new(Vec::<u8>::new()),
            Vec::new(),
            Vec::new(),
            vec![],
        )
        .expect("debug stripped artifact without panic");
    let dbg_text = String::from_utf8_lossy(&dbg_out);
    assert!(
        dbg_text.contains("_local0"),
        "expected `_local0` fallback in stripped debug locals output: {dbg_text}"
    );
}

#[test]
fn cli_build_release_exec_and_app_workflow_work_end_to_end() {
    let bin = env!("CARGO_BIN_EXE_flowcode");
    let dir = unique_temp_dir("app_cli");
    let manifest_path = manifest_dir().join("flowapp.toml");
    let debug_out = dir.join("counter.debug.flowc");
    let release_out = dir.join("counter.release.flowc");

    let check = std::process::Command::new(bin)
        .args(["app", "check", manifest_path.to_str().unwrap()])
        .output()
        .expect("run flow app check");
    assert!(
        check.status.success(),
        "{}",
        String::from_utf8_lossy(&check.stderr)
    );
    assert!(String::from_utf8_lossy(&check.stdout).contains("app task_counter v0.1.0: ok"));

    let run = std::process::Command::new(bin)
        .args(["app", "run", manifest_path.to_str().unwrap()])
        .output()
        .expect("run flow app run");
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "total=2 done=1 remaining=1"
    );

    let build_dbg = std::process::Command::new(bin)
        .args([
            "app",
            "build",
            manifest_path.to_str().unwrap(),
            "-o",
            debug_out.to_str().unwrap(),
            "--debug",
        ])
        .output()
        .expect("run flow app build --debug");
    assert!(
        build_dbg.status.success(),
        "{}",
        String::from_utf8_lossy(&build_dbg.stderr)
    );

    let build_rel = std::process::Command::new(bin)
        .args([
            "build",
            manifest_dir().join("main.flow").to_str().unwrap(),
            "-o",
            release_out.to_str().unwrap(),
            "--release",
        ])
        .output()
        .expect("run flow build --release");
    assert!(
        build_rel.status.success(),
        "{}",
        String::from_utf8_lossy(&build_rel.stderr)
    );

    let dbg_len = fs::metadata(&debug_out).unwrap().len();
    let rel_len = fs::metadata(&release_out).unwrap().len();
    assert!(
        rel_len < dbg_len,
        "expected release ({rel_len}) < debug ({dbg_len})"
    );

    let exec_rel = std::process::Command::new(bin)
        .args(["exec", release_out.to_str().unwrap()])
        .output()
        .expect("run flow exec on release artifact");
    assert!(
        exec_rel.status.success(),
        "{}",
        String::from_utf8_lossy(&exec_rel.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&exec_rel.stdout).trim(),
        "total=2 done=1 remaining=1"
    );

    // Verify manifest enforces strict upper bound even when --allow-process is passed to CLI.
    let proc_src = dir.join("proc.flow");
    fs::write(
        &proc_src,
        "use sys\nuse io\n\n@empty_output\n    ProcessOutput 0 \"\" \"\" -> back\n\n@main\n    [\"echo\", \"hi\"] -> sys.run | fail problem\n        problem.message -> io.show\n        empty_output -> back\n    -> output\n    output.stdout -> io.show\n",
    )
    .unwrap();
    let proc_manifest = dir.join("flowapp.toml");
    fs::write(
        &proc_manifest,
        "name = \"denied_proc\"\nversion = \"0.1.0\"\nentry = \"proc.flow\"\ncapabilities = [\"stdout\"]\n",
    )
    .unwrap();
    let denied = std::process::Command::new(bin)
        .args([
            "app",
            "run",
            proc_manifest.to_str().unwrap(),
            "--allow-process",
        ])
        .output()
        .expect("run flow app run --allow-process");
    assert!(!denied.status.success());
    assert!(
        String::from_utf8_lossy(&denied.stderr).contains("capability denied"),
        "expected capability denied, got: {}",
        String::from_utf8_lossy(&denied.stderr)
    );

    let _ = fs::remove_dir_all(&dir);
}
