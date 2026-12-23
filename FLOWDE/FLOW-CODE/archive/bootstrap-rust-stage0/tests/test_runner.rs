use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use flowcode::test_runner::{self, ExpectedOutcome, TestBackend, TestOptions, TestStatus};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn temp_dir(name: &str) -> PathBuf {
    let id = COUNTER.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "flowcode_tr_suite_{}_{}_{}",
        std::process::id(),
        id,
        name
    ));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).unwrap();
    path
}

#[test]
fn cli_flow_test_discovers_filters_isolates_and_emits_json() {
    let bin = env!("CARGO_BIN_EXE_flowcode");
    let dir = temp_dir("discover");

    fs::write(
        dir.join("math_test.flow"),
        r#"
use debug
use fs

@test_addition
    2 + 2 == 4 -> debug.assert

@test_writes_file
    "secret" -> fs.write "leak.txt" | fail err
        err.message -> debug.fail -> back

@test_no_file_leak
    "leak.txt" -> fs.exists | false -> exists
    exists == false -> debug.assert
"#,
    )
    .unwrap();

    // Non-test file should be ignored by discovery
    fs::write(
        dir.join("helper.flow"),
        "@test_ignored\n    false -> debug.assert\n",
    )
    .unwrap();

    for backend in ["vm", "interp"] {
        let out = Command::new(bin)
            .args(["test", dir.to_str().unwrap(), "--backend", backend])
            .output()
            .expect("flow test should execute");
        assert!(
            out.status.success(),
            "backend={backend} failed:\nstdout={}\nstderr={}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            stdout.contains("summary: 3 passed, 0 failed, 0 skipped"),
            "{stdout}"
        );
    }

    // Filter + JSON output
    let out_json = Command::new(bin)
        .args([
            "test",
            dir.to_str().unwrap(),
            "--filter",
            "addition",
            "--json",
        ])
        .output()
        .expect("flow test --json should execute");
    assert!(out_json.status.success());
    let json = String::from_utf8_lossy(&out_json.stdout);
    assert!(json.contains("\"passed\":1"), "{json}");
    assert!(json.contains("\"failed\":0"), "{json}");
    assert!(json.contains("\"skipped\":2"), "{json}");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cli_flow_test_reports_failures_and_compile_errors_with_nonzero_exit() {
    let bin = env!("CARGO_BIN_EXE_flowcode");
    let dir = temp_dir("failures");

    fs::write(
        dir.join("fail_test.flow"),
        r#"
use debug

@test_passes
    true -> debug.assert

@test_fails_assert
    false -> debug.assert

@test_fails_explicit
    "boom" -> debug.fail
"#,
    )
    .unwrap();

    let out = Command::new(bin)
        .args(["test", dir.to_str().unwrap()])
        .output()
        .expect("flow test should execute");
    assert!(!out.status.success(), "failing suite must exit non-zero");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("summary: 1 passed, 2 failed, 0 skipped"),
        "{stdout}"
    );
    assert!(
        stdout.contains("[FAIL]") && stdout.contains("boom"),
        "{stdout}"
    );

    // Compile error test file
    let bad_file = dir.join("broken_test.flow");
    fs::write(&bad_file, "@test_bad\n    1 + \"oops\" -> _x\n").unwrap();
    let opts = TestOptions::default();
    let report = test_runner::run_suite(&bad_file, &opts).unwrap();
    assert_eq!(report.failed, 1);
    assert!(!report.is_ok());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn runner_supports_expected_compile_and_runtime_errors() {
    let compile_res = test_runner::run_source_with_expectation(
        "@main\n    1 + \"nope\" -> _x\n",
        "expect_type_err",
        TestBackend::BytecodeV1,
        false,
        ExpectedOutcome::CompileError(Some("int".to_owned())),
    );
    assert_eq!(compile_res.status, TestStatus::Passed, "{compile_res:?}");

    let runtime_res = test_runner::run_source_with_expectation(
        "use debug\n@main\n    \"expected boom\" -> debug.fail\n",
        "expect_runtime_err",
        TestBackend::BytecodeV1,
        false,
        ExpectedOutcome::RuntimeError(Some("expected boom".to_owned())),
    );
    assert_eq!(runtime_res.status, TestStatus::Passed, "{runtime_res:?}");

    let unexpected_pass = test_runner::run_source_with_expectation(
        "use debug\n@main\n    true -> debug.assert\n",
        "expect_runtime_but_passed",
        TestBackend::BytecodeV1,
        false,
        ExpectedOutcome::RuntimeError(None),
    );
    assert_eq!(unexpected_pass.status, TestStatus::Failed);
}

#[test]
fn test_runner_denies_process_execution_by_default() {
    let source = r#"
use sys
use debug

@main
    ["echo", "hi"] -> sys.run | fail err
        err.message -> debug.fail
        ProcessOutput 0 "" "" -> back
    -> _out
"#;
    let res = test_runner::run_source_with_expectation(
        source,
        "process_denied",
        TestBackend::BytecodeV1,
        false,
        ExpectedOutcome::RuntimeError(None),
    );
    assert_eq!(res.status, TestStatus::Passed, "{res:?}");
}
