use std::fs;
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use flowcode::artifact;
use flowcode::compiler::{self, Backend};
use flowcode::modules::{MAX_IMPORT_DEPTH, MAX_MODULES, load_project};
use flowcode::parser::{MAX_PARSE_DEPTH, MAX_SOURCE_BYTES, parse};
use flowcode::runtime::run_loaded_project_with_process_and_args_and_stderr;
use flowcode::vm;

fn unique_temp_dir(label: &str) -> PathBuf {
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("flowcode_sec_{label}_{nanos}_{seq}"));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn fs_write_bytes_roundtrips_binary_data_across_interpreter_and_vm() {
    let dir = unique_temp_dir("write_bytes");
    let entry = dir.join("main.flow");
    fs::write(
        &entry,
        "use fs\nuse io\nuse collections\n\n@empty_bytes\n    collections.list_new -> collections.add 0 -> collections.remove_last -> back\n\n@main\n    [0, 65, 128, 255] -> data\n    data -> fs.write_bytes \"out.bin\" | fail err\n        err.message -> io.show\n        io.flush -> back\n    \"out.bin\" -> fs.read_bytes | fail err\n        err.message -> io.show\n        empty_bytes -> back\n    -> roundtrip\n    roundtrip -> collections.count -> io.show\n    roundtrip -> collections.at 3 | 0 -> io.show\n",
    )
    .unwrap();

    let project = compiler::check_project(&entry).expect("check fs.write_bytes program");

    let mut interp_out = Vec::new();
    let mut interp_err = Vec::new();
    run_loaded_project_with_process_and_args_and_stderr(
        project.loaded_project(),
        Cursor::new(Vec::<u8>::new()),
        &mut interp_out,
        &mut interp_err,
        &dir,
        false,
        vec![],
    )
    .expect("interpreter run");
    let raw_interp = fs::read(dir.join("out.bin")).expect("out.bin created by interpreter");
    assert_eq!(raw_interp, vec![0_u8, 65, 128, 255]);
    assert_eq!(String::from_utf8_lossy(&interp_out), "4\n255\n");
    assert!(interp_err.is_empty());

    fs::remove_file(dir.join("out.bin")).unwrap();

    let built = compiler::compile(&project, Backend::BytecodeV1).expect("compile BytecodeV1");
    let decoded = artifact::decode(built.as_bytes().unwrap()).expect("decode artifact");
    let mut vm_out = Vec::new();
    let mut vm_err = Vec::new();
    vm::run(
        &decoded,
        Cursor::new(Vec::<u8>::new()),
        &mut vm_out,
        &mut vm_err,
        &dir,
        false,
        vec![],
        Vec::new(),
    )
    .expect("vm run");
    let raw_vm = fs::read(dir.join("out.bin")).expect("out.bin created by vm");
    assert_eq!(raw_vm, vec![0_u8, 65, 128, 255]);
    assert_eq!(vm_out, interp_out);
    assert!(vm_err.is_empty());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn fs_write_bytes_rejects_out_of_range_bytes_and_path_traversal() {
    let dir = unique_temp_dir("write_bytes_err");
    let entry = dir.join("main.flow");
    fs::write(
        &entry,
        "use fs\nuse io\n\n@main\n    [256] -> fs.write_bytes \"bad.bin\" | fail err\n        err.message -> io.show\n        io.flush -> back\n    [1, 2] -> fs.write_bytes \"../escape.bin\" | fail err\n        err.message -> io.show\n        io.flush -> back\n",
    )
    .unwrap();

    let project = compiler::check_project(&entry).expect("check");
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    run_loaded_project_with_process_and_args_and_stderr(
        project.loaded_project(),
        Cursor::new(Vec::<u8>::new()),
        &mut stdout,
        &mut stderr,
        &dir,
        false,
        vec![],
    )
    .expect("errors handled via | fail");

    let text = String::from_utf8_lossy(&stdout);
    assert!(text.contains("outside range 0..=255"), "got: {text}");
    assert!(
        text.contains("escapes") || text.contains("parent") || text.contains("project root"),
        "got: {text}"
    );
    assert!(!dir.join("bad.bin").exists());
    assert!(!dir.parent().unwrap().join("escape.bin").exists());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn parser_rejects_oversized_source_and_deep_nesting() {
    let oversized = format!("@main\n    \"{}\"\n", "a".repeat(MAX_SOURCE_BYTES + 1));
    let err = parse(&oversized).expect_err("oversized source must be rejected");
    assert!(
        err.message.contains("maximum size limit"),
        "unexpected error: {}",
        err.message
    );

    let mut deep_type = String::from("int");
    for _ in 0..=MAX_PARSE_DEPTH {
        deep_type = format!("list<{deep_type}>");
    }
    let src = format!("@f x:{deep_type}\n    0 -> back\n@main\n    0 -> _\n");
    let err = parse(&src).expect_err("deeply nested type must be rejected");
    assert!(
        err.message.contains("maximum parser nesting depth"),
        "unexpected error: {}",
        err.message
    );
}

#[test]
fn module_loader_rejects_excessive_import_depth_and_module_count() {
    let depth_dir = unique_temp_dir("mod_depth");
    for i in 0..=(MAX_IMPORT_DEPTH + 1) {
        let content = if i <= MAX_IMPORT_DEPTH {
            format!("use m{}\n@f{i}\n    {i} -> back\n", i + 1)
        } else {
            format!("@f{i}\n    {i} -> back\n")
        };
        let filename = if i == 0 {
            "main.flow".to_owned()
        } else {
            format!("m{i}.flow")
        };
        fs::write(depth_dir.join(filename), content).unwrap();
    }
    let err = load_project(depth_dir.join("main.flow")).expect_err("deep import chain rejected");
    assert!(
        err.contains("maximum module import depth"),
        "unexpected error: {err}"
    );
    let _ = fs::remove_dir_all(&depth_dir);

    let count_dir = unique_temp_dir("mod_count");
    let mut main_src = String::new();
    for i in 1..=MAX_MODULES {
        main_src.push_str(&format!("use mod_{i}\n"));
        fs::write(
            count_dir.join(format!("mod_{i}.flow")),
            "@v\n    1 -> back\n",
        )
        .unwrap();
    }
    main_src.push_str("@main\n    0 -> _\n");
    fs::write(count_dir.join("main.flow"), main_src).unwrap();
    let err =
        load_project(count_dir.join("main.flow")).expect_err("excessive module count rejected");
    assert!(
        err.contains("maximum module count"),
        "unexpected error: {err}"
    );
    let _ = fs::remove_dir_all(&count_dir);
}

#[test]
fn sys_run_enforces_capture_size_limit_without_oom() {
    let dir = unique_temp_dir("sys_cap");
    let entry = dir.join("main.flow");
    // Emit slightly over 1 MiB using dd or yes+head without a shell.
    fs::write(
        &entry,
        "use sys\nuse io\n\n@empty_out\n    ProcessOutput 0 \"\" \"\" -> back\n\n@main\n    [\"/usr/bin/dd\", \"if=/dev/zero\", \"bs=1024\", \"count=1100\", \"status=none\"] -> sys.run | fail err\n        err.message -> io.show\n        empty_out -> back\n    -> out\n    out.status -> io.show\n",
    )
    .unwrap();
    if !std::path::Path::new("/usr/bin/dd").exists() {
        let _ = fs::remove_dir_all(&dir);
        return;
    }
    let project = compiler::check_project(&entry).expect("check");
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    run_loaded_project_with_process_and_args_and_stderr(
        project.loaded_project(),
        Cursor::new(Vec::<u8>::new()),
        &mut stdout,
        &mut stderr,
        &dir,
        true,
        vec![],
    )
    .expect("overflow returns ProcessError instead of panic/OOM");
    let text = String::from_utf8_lossy(&stdout);
    assert!(
        text.contains("exceeded capture limit"),
        "expected capture limit error, got: {text}"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn sys_run_kills_slow_child_after_timeout() {
    let sleep_bin = if std::path::Path::new("/bin/sleep").exists() {
        "/bin/sleep"
    } else if std::path::Path::new("/usr/bin/sleep").exists() {
        "/usr/bin/sleep"
    } else {
        return;
    };
    let dir = unique_temp_dir("sys_timeout");
    let start = std::time::Instant::now();
    let err = flowcode::runtime::run_subprocess_with_limits(sleep_bin, &["10"], &dir, 150)
        .expect_err("slow child must be terminated after timeout");
    assert!(
        err.contains("exceeded timeout limit (150 ms)"),
        "unexpected error: {err}"
    );
    assert!(
        start.elapsed() < std::time::Duration::from_secs(3),
        "timeout kill took too long: {:?}",
        start.elapsed()
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn sys_run_does_not_leak_parent_secrets_via_env() {
    let env_bin = if std::path::Path::new("/usr/bin/env").exists() {
        "/usr/bin/env"
    } else if std::path::Path::new("/bin/env").exists() {
        "/bin/env"
    } else {
        return;
    };
    let dir = unique_temp_dir("sys_env");
    let entry = dir.join("main.flow");
    fs::write(
        &entry,
        format!(
            "use sys\nuse io\n\n@empty_out\n    ProcessOutput 0 \"\" \"\" -> back\n\n@main\n    [\"{env_bin}\"] -> sys.run | fail err\n        err.message -> io.show\n        empty_out -> back\n    -> out\n    out.stdout -> io.show\n"
        ),
    )
    .unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_flowcode"))
        .args(["run", entry.to_str().unwrap(), "--allow-process"])
        .env("FLOWCODE_TEST_SECRET_TOKEN", "top-secret-value-123")
        .output()
        .expect("run flowcode cli");
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        !stdout.contains("FLOWCODE_TEST_SECRET_TOKEN"),
        "secret key leaked to child process: {stdout:?}"
    );
    assert!(
        !stdout.contains("top-secret-value-123"),
        "secret value leaked to child process: {stdout:?}"
    );
    let _ = fs::remove_dir_all(&dir);
}
