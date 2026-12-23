use std::fs;
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT_FILE: AtomicUsize = AtomicUsize::new(0);

#[test]
fn check_command_reports_warnings_without_failing() {
    let id = NEXT_FILE.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "flowcode-cli-warning-{}-{id}.flow",
        std::process::id()
    ));
    fs::write(&path, "@main\n    1 -> value\n    2 -> valu\n").unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_flowcode"))
        .arg("check")
        .arg(&path)
        .output()
        .unwrap();

    assert!(output.status.success());
    assert!(
        String::from_utf8(output.stdout)
            .unwrap()
            .contains("type check passed")
    );
    let diagnostics = String::from_utf8(output.stderr).unwrap();
    assert!(diagnostics.contains("warning: new variable `valu` is similar to `value`"));
    assert!(diagnostics.contains("warning: variable `value` is never read"));
    assert!(diagnostics.contains("warning: variable `valu` is never read"));

    let output = Command::new(env!("CARGO_BIN_EXE_flowcode"))
        .arg("run")
        .arg(&path)
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(output.stdout.is_empty());
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .contains("warning: new variable `valu` is similar to `value`")
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn no_warnings_suppresses_diagnostics_for_check_and_run_only() {
    let id = NEXT_FILE.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "flowcode-cli-no-warnings-{}-{id}.flow",
        std::process::id()
    ));
    fs::write(&path, "@main\n    1 -> value\n").unwrap();

    for command in ["check", "run"] {
        let output = Command::new(env!("CARGO_BIN_EXE_flowcode"))
            .arg(command)
            .arg(&path)
            .arg("--no-warnings")
            .output()
            .unwrap();

        assert!(output.status.success());
        assert!(String::from_utf8(output.stderr).unwrap().is_empty());
        if command == "check" {
            assert!(
                String::from_utf8(output.stdout)
                    .unwrap()
                    .contains("type check passed")
            );
        }
    }

    let output = Command::new(env!("CARGO_BIN_EXE_flowcode"))
        .arg("parse")
        .arg(&path)
        .arg("--no-warnings")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));

    fs::write(&path, "@main\n    true + 1 -> invalid\n").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_flowcode"))
        .arg("check")
        .arg(&path)
        .arg("--no-warnings")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8(output.stderr).unwrap().contains("error:"));
    fs::remove_file(path).unwrap();
}

#[test]
fn debug_print_reports_project_relative_source_location_to_stderr() {
    let dir = std::env::temp_dir().join(format!("flowcode-cli-debug-print-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("main.flow");
    fs::write(
        &path,
        "use debug\nuse helpers\n@main\n    [1, 2] -> debug.print\n    7 -> helpers.trace\n",
    )
    .unwrap();
    fs::write(
        dir.join("helpers.flow"),
        "use debug\n@trace value:int\n    value -> debug.print\n",
    )
    .unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_flowcode"))
        .arg("run")
        .arg(&path)
        .output()
        .unwrap();

    assert!(output.status.success());
    assert!(output.stdout.is_empty());
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        "main.flow:4:5: [1, 2]\nhelpers.flow:3:5: 7\n"
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn check_command_reports_discarded_function_return_values() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("examples/phase2/30-ignored-return-warning.flow");
    let output = Command::new(env!("CARGO_BIN_EXE_flowcode"))
        .arg("check")
        .arg(path)
        .output()
        .unwrap();

    assert!(output.status.success());
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .contains("warning: return value of function `compute` is ignored")
    );
}

#[test]
fn run_command_routes_flowcode_error_output_to_stderr() {
    let id = NEXT_FILE.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "flowcode-cli-stderr-{}-{id}.flow",
        std::process::id()
    ));
    fs::write(
        &path,
        "use io\n@main\n    \"normal\" -> io.show\n    \"problem\" -> io.show_error\n",
    )
    .unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_flowcode"))
        .arg("run")
        .arg(&path)
        .output()
        .unwrap();

    assert!(output.status.success());
    assert_eq!(output.stdout, b"normal\n");
    assert_eq!(output.stderr, b"problem\n");
    fs::remove_file(path).unwrap();
}

#[test]
fn run_command_stops_with_explicit_flowcode_failure_message() {
    let id = NEXT_FILE.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "flowcode-cli-explicit-failure-{}-{id}.flow",
        std::process::id()
    ));
    fs::write(
        &path,
        "use debug\nuse io\n@main\n    \"stop here\" -> debug.fail\n    \"unreachable\" -> io.show\n",
    )
    .unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_flowcode"))
        .arg("run")
        .arg(&path)
        .output()
        .unwrap();

    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("error: stop here"), "{stderr}");
    assert!(
        stderr.contains("4 |     \"stop here\" -> debug.fail"),
        "{stderr}"
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn run_command_renders_debug_runtime_marker_errors() {
    for (name, message) in [
        ("todo", "not yet implemented"),
        ("unimplemented", "unimplemented code executed"),
        ("unreachable", "unreachable code executed"),
    ] {
        let id = NEXT_FILE.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "flowcode-cli-debug-{name}-{}-{id}.flow",
            std::process::id()
        ));
        fs::write(&path, format!("use debug\n@main\n    debug.{name}\n")).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_flowcode"))
            .arg("run")
            .arg(&path)
            .output()
            .unwrap();

        assert!(!output.status.success(), "{name}");
        assert!(output.stdout.is_empty(), "{name}");
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(stderr.contains(&format!("error: {message}")), "{stderr}");
        assert!(
            stderr.contains(&format!("3 |     debug.{name}")),
            "{stderr}"
        );
        fs::remove_file(path).unwrap();
    }
}

#[test]
fn check_command_renders_source_excerpt_and_caret() {
    let id = NEXT_FILE.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "flowcode-cli-diagnostic-{}-{id}.flow",
        std::process::id()
    ));
    fs::write(&path, "@main\n    1 + true -> value\n").unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_flowcode"))
        .arg("check")
        .arg(&path)
        .output()
        .unwrap();

    assert!(!output.status.success());
    let diagnostics = String::from_utf8(output.stderr).unwrap();
    assert!(
        diagnostics.contains("error: type mismatch"),
        "{diagnostics}"
    );
    assert!(
        diagnostics.contains("2 |     1 + true -> value"),
        "{diagnostics}"
    );
    assert!(diagnostics.contains("  |     ^"), "{diagnostics}");
    fs::remove_file(path).unwrap();
}

#[test]
fn run_command_loads_the_character_standard_module() {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/phase2/02-character.flow");
    let output = Command::new(env!("CARGO_BIN_EXE_flowcode"))
        .arg("run")
        .arg(&path)
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "true\ntrue\ntrue\ntrue\ntrue\n8\n"
    );
}

#[test]
fn run_command_loads_the_collections_standard_module() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("examples/phase2/05-collections.flow");
    let output = Command::new(env!("CARGO_BIN_EXE_flowcode"))
        .arg("run")
        .arg(&path)
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "[0, 1, 2, 3]\n3\ntrue\n[3, 2, 1, 0]\n4\n[]\n[5]\n"
    );
}

#[test]
fn run_command_loads_the_maps_example() {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/phase2/06-maps.flow");
    let output = Command::new(env!("CARGO_BIN_EXE_flowcode"))
        .arg("run")
        .arg(&path)
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "true\nfalse\n3\n5\n1\n0\ncount\nother\n3\n4\n"
    );
}

#[test]
fn run_command_passes_arguments_after_separator_to_flowcode() {
    let id = NEXT_FILE.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "flowcode-cli-args-{}-{id}.flow",
        std::process::id()
    ));
    fs::write(&path, "use io\nuse sys\n@main\n    sys.args -> io.show\n").unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_flowcode"))
        .arg("run")
        .arg(&path)
        .arg("--")
        .arg("first")
        .arg("two words")
        .arg("--literal")
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "[first, two words, --literal]\n"
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn run_command_prints_the_compiled_target_os() {
    let id = NEXT_FILE.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "flowcode-cli-target-os-{}-{id}.flow",
        std::process::id()
    ));
    fs::write(
        &path,
        "use io\nuse sys\n@main\n    sys.target_os -> io.show\n",
    )
    .unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_flowcode"))
        .arg("run")
        .arg(&path)
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!("{}\n", std::env::consts::OS)
    );
    fs::remove_file(path).unwrap();
}

#[cfg(unix)]
#[test]
fn cli_rejects_non_utf8_arguments_without_panicking() {
    use std::os::unix::ffi::OsStrExt;

    let id = NEXT_FILE.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "flowcode-cli-non-utf8-{}-{id}.flow",
        std::process::id()
    ));
    fs::write(&path, "use sys\n@main\n    sys.args\n").unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_flowcode"))
        .arg("run")
        .arg(&path)
        .arg("--")
        .arg(std::ffi::OsStr::from_bytes(b"\xff"))
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("command-line arguments must be valid UTF-8")
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn formatter_writes_normalized_source_and_supports_check_mode() {
    let id = NEXT_FILE.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "flowcode-cli-format-{}-{id}.flow",
        std::process::id()
    ));
    fs::write(&path, "@main  \n    1 -> value  \n").unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_flowcode"))
        .arg("fmt")
        .arg("--check")
        .arg(&path)
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .contains("is not formatted")
    );

    let output = Command::new(env!("CARGO_BIN_EXE_flowcode"))
        .arg("fmt")
        .arg(&path)
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "@main\n    1 -> value\n"
    );

    let output = Command::new(env!("CARGO_BIN_EXE_flowcode"))
        .arg("fmt")
        .arg("--check")
        .arg(&path)
        .output()
        .unwrap();
    assert!(output.status.success());
    fs::remove_file(path).unwrap();
}

#[test]
fn repl_command_accepts_cells_from_standard_input() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_flowcode"))
        .arg("repl")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"4 -> io.show\n\n:quit\n")
        .unwrap();
    let output = child.wait_with_output().unwrap();

    assert!(output.status.success());
    assert!(String::from_utf8(output.stdout).unwrap().contains("4\n"));
    assert!(output.stderr.is_empty());
}
