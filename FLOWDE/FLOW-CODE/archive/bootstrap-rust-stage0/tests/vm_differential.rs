use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::process::Command;

use flowcode::artifact;
use flowcode::compiler::{Backend, check_module, check_project, compile};
use flowcode::diagnostics::SourceFile;
use flowcode::runtime;
use flowcode::vm;

type RunOutcome = Result<(String, String), (String, usize, usize)>;

fn run_both(
    source: &str,
    root: &Path,
    allow_process: bool,
    args: Vec<String>,
) -> (RunOutcome, RunOutcome) {
    let module = flowcode::parser::parse(source).expect("source should parse");
    let checked = check_module(
        module.clone(),
        vec![SourceFile {
            path: root.join("main.flow"),
            text: source.to_owned(),
        }],
    )
    .expect("source should type check");

    let mut interp_out = Vec::new();
    let mut interp_err = Vec::new();
    let interp_res = runtime::run_in_with_process_and_args_and_stderr(
        &module,
        Cursor::new(Vec::<u8>::new()),
        &mut interp_out,
        &mut interp_err,
        root,
        allow_process,
        args.clone(),
    )
    .map(|()| {
        (
            String::from_utf8(interp_out).expect("utf8 stdout"),
            String::from_utf8(interp_err).expect("utf8 stderr"),
        )
    })
    .map_err(|e| (e.message, e.position.line, e.position.column));

    let artifact_obj = compile(&checked, Backend::BytecodeV1).expect("BytecodeV1 should compile");
    let bytes = artifact_obj.as_bytes().expect("bytes");
    let program = artifact::decode(bytes).expect("decoded artifact");

    let mut vm_out = Vec::new();
    let mut vm_err = Vec::new();
    let vm_res = vm::run(
        &program,
        Cursor::new(Vec::<u8>::new()),
        &mut vm_out,
        &mut vm_err,
        root,
        allow_process,
        args,
        Vec::new(),
    )
    .map(|()| {
        (
            String::from_utf8(vm_out).expect("utf8 stdout"),
            String::from_utf8(vm_err).expect("utf8 stderr"),
        )
    })
    .map_err(|e| (e.message, e.position.line, e.position.column));

    (interp_res, vm_res)
}

#[test]
fn differential_matches_interpreter_for_phase1_and_phase2_programs() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let root = manifest.join("target/tmp_diff_root");
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();

    let mut checked_files = Vec::new();
    for dir in ["examples/phase1", "examples/phase2"] {
        let mut files: Vec<_> = fs::read_dir(manifest.join(dir))
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|e| e == "flow"))
            .collect();
        files.sort();
        checked_files.extend(files);
    }

    let mut matched = 0usize;
    for path in checked_files {
        let source = fs::read_to_string(&path).unwrap();
        let file_name = path.file_name().unwrap().to_string_lossy().into_owned();
        if file_name == "22-read-bytes.flow" {
            fs::write(root.join("22-read-bytes.flow"), &source).unwrap();
        }
        if file_name == "07-read-fallback.flow" {
            let _ = fs::remove_file(root.join("notes.txt"));
            let (interp_missing, vm_missing) = run_both(&source, &root, false, Vec::new());
            assert_eq!(interp_missing, vm_missing, "07-read-fallback (missing)");
            fs::write(root.join("notes.txt"), "hello fixture\n").unwrap();
            let (interp_present, vm_present) = run_both(&source, &root, false, Vec::new());
            assert_eq!(interp_present, vm_present, "07-read-fallback (present)");
            let _ = fs::remove_file(root.join("notes.txt"));
            matched += 1;
            continue;
        }
        let (interp, vm_res) = run_both(&source, &root, false, vec!["alpha".to_owned()]);
        assert_eq!(
            interp,
            vm_res,
            "interpreter vs BytecodeV1 VM mismatch for {}",
            path.display()
        );
        matched += 1;
    }
    let _ = fs::remove_dir_all(&root);
    assert_eq!(
        matched, 59,
        "expected full 59/59 Phase 1 & Phase 2 differential conformance without skips"
    );
}

#[test]
fn differential_covers_fail_handlers_propagate_recursion_and_errors() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let cases = [
        // Fail handler returning a value
        r#"
use io
use convert

@main
    "not-a-number" -> convert.to_int | fail err
        0 -> back
    -> n
    n -> io.show
"#,
        // Early propagate in non-main function
        r#"
use io
use convert

@parse_second a:string b:string
    a -> convert.to_int | propagate -> _first
    b -> convert.to_int -> back

@main
    0 - 1 -> sentinel
    parse_second "10" "20" | 0 -> io.show
    parse_second "10" "bad" | sentinel -> io.show
    parse_second "bad" "20" | sentinel -> io.show
"#,
        // Nested loops with stop and next
        r#"
use io

@main
    0 -> set total
    [1, 2, 3, 4, 5] -> loop item
        total + item -> total
        item == 2
            yes ->
                next
        item == 4
            yes ->
                stop
        total -> io.show
"#,
        // Short-circuit boolean operators (division by zero avoided)
        r#"
use io

@main
    0 -> denom
    denom != 0 and 10 / denom > 1 -> io.show
    denom == 0 or 10 / denom > 1 -> io.show
"#,
        // Recursion
        r#"
use io

@fact n:int
    n <= 1
        yes ->
            1 -> back
    n - 1 -> fact -> prev
    n * prev -> back

@main
    6 -> fact -> io.show
"#,
        // Runtime error parity (message + line/col)
        r#"
use io

@main
    0 -> z
    10 / z -> io.show
"#,
        // Higher-order named callbacks (map/filter/filter_map/for_each/fold)
        r#"
use io
use collections

@double x:int
    x * 2 -> back

@is_big x:int
    x > 4 -> back

@keep_even x:int
    [2, 4] -> collections.find x -> back

@add_acc acc:int x:int
    acc + x -> back

@main
    [1, 2, 3, 4] | map call double -> doubled
    doubled | filter call is_big -> big
    big | fold call add_acc 0 -> sum
    [1, 2, 3, 4] | filter_map call keep_even -> evens
    "sum=$sum evens=$evens" -> io.show
"#,
    ];

    for (idx, source) in cases.iter().enumerate() {
        let (interp, vm_res) = run_both(source, &root, false, Vec::new());
        assert_eq!(
            interp, vm_res,
            "differential case #{idx} diverged between interpreter and BytecodeV1 VM"
        );
    }
}

#[test]
fn cli_build_and_exec_runs_multimodule_artifact_without_source() {
    let bin = env!("CARGO_BIN_EXE_flowcode");
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let entry = manifest.join("examples/phase2/50-module-import-alias/main.flow");
    let tmp = manifest.join("target/tmp_cli_build_exec");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();
    let artifact_path = tmp.join("app.flowc");

    let build = Command::new(bin)
        .args([
            "build",
            entry.to_str().unwrap(),
            "-o",
            artifact_path.to_str().unwrap(),
        ])
        .output()
        .expect("flow build should run");
    assert!(
        build.status.success(),
        "flow build failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    assert!(artifact_path.exists(), ".flowc artifact must be written");

    let run_src = Command::new(bin)
        .args(["run", entry.to_str().unwrap()])
        .output()
        .expect("flow run should run");
    let exec_art = Command::new(bin)
        .args(["exec", artifact_path.to_str().unwrap()])
        .output()
        .expect("flow exec should run");

    assert!(run_src.status.success());
    assert!(exec_art.status.success());
    assert_eq!(run_src.stdout, exec_art.stdout);
    assert_eq!(run_src.stderr, exec_art.stderr);

    // Deterministic rebuild produces byte-identical artifacts
    let artifact_path_2 = tmp.join("app2.flowc");
    let build2 = Command::new(bin)
        .args([
            "build",
            entry.to_str().unwrap(),
            "-o",
            artifact_path_2.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(build2.status.success());
    assert_eq!(
        fs::read(&artifact_path).unwrap(),
        fs::read(&artifact_path_2).unwrap()
    );

    let checked = check_project(&entry).unwrap();
    let built_mem = compile(&checked, Backend::BytecodeV1).unwrap();
    assert_eq!(
        built_mem.as_bytes().unwrap(),
        fs::read(&artifact_path).unwrap().as_slice()
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn backend_rejects_deferred_and_unverified_inputs() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let deferred_cases = [
        "use fs\n@main\n    \"a.txt\" -> fs.open -> _h\n",
        "use sys\n@main\n    \"HOME\" -> sys.env -> _v\n",
        "use net\n@main\n    8080 -> net.tcp_listen -> _s\n",
        "use thread\n@main\n    thread.spawn -> _t\n",
    ];
    for source in deferred_cases {
        let module = flowcode::parser::parse(source).expect("parses as call syntax");
        let checked = check_module(
            module,
            vec![SourceFile {
                path: manifest.join("deferred.flow"),
                text: source.to_owned(),
            }],
        );
        assert!(
            checked.is_err(),
            "deferred stdlib API must be rejected before BytecodeV1 backend: {source}"
        );
    }

    // Even if a caller crafts an invalid IrModule directly, BytecodeV1 compiler refuses it.
    let valid = flowcode::parser::parse("@main\n    1 -> _x\n").unwrap();
    let mut bad_ir = flowcode::ir::lower_module(&valid).unwrap();
    bad_ir.entry = flowcode::ir::FunctionId(42);
    assert!(
        vm::compile_ir(&bad_ir).is_err(),
        "vm::compile_ir must reject unverified IR"
    );
}
