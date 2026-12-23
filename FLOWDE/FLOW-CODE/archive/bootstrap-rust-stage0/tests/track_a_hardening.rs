use std::fs;
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use flowcode::artifact;
use flowcode::compiler::{self, Backend};
use flowcode::modules;
use flowcode::parser;
use flowcode::runtime;
use flowcode::test_runner::{self, TestBackend, TestOptions, TestStatus};
use flowcode::vm;

fn unique_temp_dir(label: &str) -> PathBuf {
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("flowcode_track_a_{label}_{nanos}_{seq}"));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn memory_cap_rejects_exponential_string_growth() {
    let src = r#"
use io
use text

@main
    "aaaaaaaaaaaaaaaa" -> set buf
    loop 25
        buf -> text.append buf -> buf
    buf -> text.byte_length -> io.show
"#;
    let module = parser::parse(src).expect("parse");
    let checked = compiler::check_module(module.clone(), Vec::new()).expect("check");

    let mut out = Vec::new();
    let interp_err = runtime::run(&module, Cursor::new(Vec::<u8>::new()), &mut out)
        .expect_err("interpreter must enforce MAX_VALUE_MEMORY_BYTES");
    assert!(
        interp_err.message.contains("memory limit"),
        "unexpected error: {}",
        interp_err.message
    );

    let compiled = compiler::compile(&checked, Backend::BytecodeV1).expect("compile");
    let decoded = artifact::decode(compiled.as_bytes().expect("bytes")).expect("decode");
    let mut vm_out = Vec::new();
    let mut vm_err = Vec::new();
    let vm_res = vm::run(
        &decoded,
        Cursor::new(Vec::<u8>::new()),
        &mut vm_out,
        &mut vm_err,
        ".",
        false,
        Vec::new(),
        Vec::new(),
    )
    .expect_err("VM must enforce MAX_VALUE_MEMORY_BYTES");
    assert!(
        vm_res.message.contains("memory limit"),
        "unexpected vm error: {}",
        vm_res.message
    );
}

#[cfg(unix)]
#[test]
fn fs_write_and_write_bytes_refuse_symlink_targets() {
    use std::os::unix::fs::symlink;

    let dir = unique_temp_dir("symlink_write");
    let real_file = dir.join("real.txt");
    let link_file = dir.join("link.txt");
    fs::write(&real_file, "original").expect("write real");
    symlink(&real_file, &link_file).expect("create symlink");

    let src = r#"
use io
use fs

@main
    "tampered" -> fs.write "link.txt" | fail err
        err.message -> io.show
        io.flush -> back
    [65, 66] -> fs.write_bytes "link.txt" | fail err
        err.message -> io.show
        io.flush -> back
"#;
    let module = parser::parse(src).expect("parse");
    let mut out = Vec::new();
    runtime::run_in(&module, Cursor::new(Vec::<u8>::new()), &mut out, &dir)
        .expect("run handles symlink errors cleanly via fail");
    let stdout = String::from_utf8(out).expect("utf8");
    assert_eq!(
        stdout.lines().filter(|l| l.contains("symlink")).count(),
        2,
        "expected both fs.write and fs.write_bytes to refuse symlink, got: {stdout}"
    );
    assert_eq!(fs::read_to_string(&real_file).expect("read"), "original");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cross_module_dotted_struct_and_enum_type_annotations_work() {
    let dir = unique_temp_dir("dotted_types");
    fs::write(
        dir.join("types.flow"),
        r#"
#Point
    x:int
    y:int

#Status
    Ok value:int
    Err

#_Secret
    code:int

@make_point x:int y:int
    Point x y -> back

@make_ok v:int
    Status.Ok v -> back
"#,
    )
    .expect("write types.flow");
    fs::write(
        dir.join("main.flow"),
        r#"
use io
use types as t

@sum_point p:#t.Point
    p.x + p.y -> back

@inspect_status s:#t.Status
    s -> match
        Ok v ->
            v -> back
        Err ->
            0 - 1 -> back

@main
    t.make_point 10 32 -> p
    p -> sum_point -> io.show
    t.make_ok 7 -> s
    s -> inspect_status -> io.show
"#,
    )
    .expect("write main.flow");

    let loaded = modules::load_project(dir.join("main.flow")).expect("load dotted module types");
    let checked = compiler::check_project(dir.join("main.flow")).expect("check dotted types");
    let mut interp_out = Vec::new();
    runtime::run_in(
        &loaded.module,
        Cursor::new(Vec::<u8>::new()),
        &mut interp_out,
        &dir,
    )
    .expect("run interp");
    let compiled = compiler::compile(&checked, Backend::BytecodeV1).expect("compile");
    let decoded = artifact::decode(compiled.as_bytes().expect("bytes")).expect("decode");
    let mut vm_out = Vec::new();
    let mut vm_err = Vec::new();
    vm::run(
        &decoded,
        Cursor::new(Vec::<u8>::new()),
        &mut vm_out,
        &mut vm_err,
        &dir,
        false,
        Vec::new(),
        Vec::new(),
    )
    .expect("run vm");
    assert_eq!(String::from_utf8_lossy(&interp_out), "42\n7\n");
    assert_eq!(String::from_utf8_lossy(&vm_out), "42\n7\n");

    // Private cross-module type must be rejected
    fs::write(
        dir.join("bad_priv.flow"),
        "use types as t\n@f s:#t._Secret\n    s.code -> back\n@main\n    1 -> back\n",
    )
    .expect("write bad_priv.flow");
    assert!(modules::load_project(dir.join("bad_priv.flow")).is_err());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_attribute_201_discovers_non_prefixed_functions_and_rejects_invalid_attrs() {
    let dir = unique_temp_dir("attr_201");
    fs::write(
        dir.join("math_test.flow"),
        r#"
use io

#[test]
@checks_addition
    2 + 3 -> sum
    sum == 5
        yes ->
            "ok" -> io.show
        no ->
            0 -> z
            1 / z -> io.show

@test_legacy_prefix
    "legacy" -> io.show
"#,
    )
    .expect("write math_test.flow");

    let report = test_runner::run_suite(
        &dir,
        &TestOptions {
            filter: None,
            backend: TestBackend::BytecodeV1,
            allow_process: false,
            json: false,
        },
    )
    .expect("run suite");
    assert_eq!(report.passed, 2);
    assert_eq!(report.failed, 0);
    assert!(
        report
            .results
            .iter()
            .any(|r| r.name == "checks_addition" && r.status == TestStatus::Passed)
    );
    assert!(
        report
            .results
            .iter()
            .any(|r| r.name == "test_legacy_prefix" && r.status == TestStatus::Passed)
    );

    assert!(parser::parse("#[bogus]\n@f\n    1 -> back\n").is_err());
    assert!(parser::parse("#[test]\n#Point\n    x:int\n").is_err());
    assert!(parser::parse("#[test]\n").is_err());

    let _ = fs::remove_dir_all(&dir);
}
