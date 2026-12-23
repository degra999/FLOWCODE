use std::fs;
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use flowcode::artifact::{self, ABI_VERSION, FORMAT_VERSION};
use flowcode::compiler::{self, Backend};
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
    let dir = std::env::temp_dir().join(format!("flowcode_stage1_{label}_{nanos}_{seq}"));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn compile_stage1_bytes() -> Vec<u8> {
    let source = fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/compiler_fc/main.flow"
    ))
    .expect("read compiler_fc/main.flow");
    let module = parser::parse(&source).expect("parse compiler_fc/main.flow");
    let checked = compiler::check_module(module, Vec::new()).expect("check compiler_fc/main.flow");
    let compiled =
        compiler::compile(&checked, Backend::BytecodeV1).expect("compile compiler_fc to bytecode");
    compiled.as_bytes().expect("artifact bytes").to_vec()
}

fn run_vm_capture_both(
    bytes: &[u8],
    root: &std::path::Path,
    args: Vec<String>,
) -> Result<(String, String), String> {
    let decoded = artifact::decode(bytes).map_err(|e| format!("decode: {e}"))?;
    let mut out = Vec::new();
    let mut err_out = Vec::new();
    vm::run(
        &decoded,
        Cursor::new(Vec::<u8>::new()),
        &mut out,
        &mut err_out,
        root,
        false,
        args,
        Vec::new(),
    )
    .map_err(|e| e.to_string())?;
    Ok((
        String::from_utf8(out).expect("utf8 stdout"),
        String::from_utf8(err_out).expect("utf8 stderr"),
    ))
}

fn run_vm_capture(bytes: &[u8], root: &std::path::Path, args: Vec<String>) -> String {
    run_vm_capture_both(bytes, root, args).expect("vm run").0
}

fn run_interp_capture(source: &str) -> String {
    let module = parser::parse(source).expect("parse source");
    let mut interp_out = Vec::new();
    runtime::run(&module, Cursor::new(Vec::<u8>::new()), &mut interp_out).expect("interp run");
    String::from_utf8(interp_out).expect("utf8 interp stdout")
}

fn compile_with_stage1(
    dir: &std::path::Path,
    stage1_bytes: &[u8],
    src_name: &str,
    out_name: &str,
    source: &str,
) -> Vec<u8> {
    fs::write(dir.join(src_name), source).expect("write input source");
    let stdout = run_vm_capture(stage1_bytes, dir, vec![src_name.into(), out_name.into()]);
    assert_eq!(stdout, format!("compiled {src_name} -> {out_name}\n"));
    fs::read(dir.join(out_name)).expect("read emitted artifact")
}

#[test]
fn bitwise_math_helpers_work_across_interpreter_and_vm() {
    let src = r#"
use io
use math

@main
    10 -> math.bit_xor 12 -> io.show
    255 -> math.bit_and 15 -> io.show
    0 - 1 -> neg_one
    0 - 5 -> neg_five
    neg_one -> math.shr_u 60 -> io.show
    neg_one -> math.shr_u 63 -> io.show
    neg_one -> math.shr_u 100 -> io.show
    neg_one -> math.shr_u neg_five -> io.show
"#;
    let module = parser::parse(src).expect("parse");
    let checked = compiler::check_module(module.clone(), Vec::new()).expect("check");

    let mut interp_out = Vec::new();
    runtime::run(&module, Cursor::new(Vec::<u8>::new()), &mut interp_out).expect("interp run");

    let compiled = compiler::compile(&checked, Backend::BytecodeV1).expect("compile");
    let vm_out = run_vm_capture(
        compiled.as_bytes().expect("bytes"),
        std::path::Path::new("."),
        Vec::new(),
    );

    let expected = "6\n15\n15\n1\n1\n-1\n";
    assert_eq!(String::from_utf8(interp_out).expect("utf8"), expected);
    assert_eq!(vm_out, expected);
}

#[test]
fn stage1_flowcode_compiler_emits_valid_v1_artifact_for_hello() {
    let dir = unique_temp_dir("hello");
    let hello_src = fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/examples/phase1/01-hello.flow"
    ))
    .expect("read 01-hello.flow");
    fs::write(dir.join("hello.flow"), &hello_src).expect("write hello.flow");

    // Stage 0 (host Rust) compiles compiler_fc/main.flow -> stage1.flowc (v1, self-hosting core)
    let stage1_bytes = compile_stage1_bytes();
    assert_eq!(
        u16::from_le_bytes([stage1_bytes[4], stage1_bytes[5]]),
        FORMAT_VERSION,
        "stage1.flowc should emit v1 (self-hosting core has no enum)"
    );

    // Stage 1 (pure FlowCode on VM, no rustc) compiles hello.flow -> out.flowc
    let stage1_stdout = run_vm_capture(
        &stage1_bytes,
        &dir,
        vec!["hello.flow".into(), "out.flowc".into()],
    );
    assert_eq!(stage1_stdout, "compiled hello.flow -> out.flowc\n");

    let out_bytes = fs::read(dir.join("out.flowc")).expect("read emitted out.flowc");
    assert_eq!(&out_bytes[..4], b"FLWC");
    assert_eq!(
        u16::from_le_bytes([out_bytes[4], out_bytes[5]]),
        FORMAT_VERSION
    );
    assert_eq!(
        u16::from_le_bytes([out_bytes[6], out_bytes[7]]),
        ABI_VERSION
    );

    // Rust decoder validates FNV-1a checksum, opcodes, bounds, and spans
    let decoded = artifact::decode(&out_bytes).expect("decode stage1-emitted v1 artifact");
    assert_eq!(decoded.functions.len(), 1);
    assert_eq!(decoded.functions[0].name, "main");
    assert!(decoded.enums.is_empty());

    // Output from stage1-emitted artifact matches host interpreter output
    let module = parser::parse(&hello_src).expect("parse hello");
    let mut interp_out = Vec::new();
    runtime::run(&module, Cursor::new(Vec::<u8>::new()), &mut interp_out).expect("interp hello");
    let vm_out = run_vm_capture(&out_bytes, &dir, Vec::new());

    assert_eq!(vm_out, String::from_utf8(interp_out).expect("utf8"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn stage1_flowcode_compiler_handles_variables_and_multiple_shows() {
    let dir = unique_temp_dir("multi");
    let program = r#"
use io

@main
    "Halo" -> greeting
    42 -> answer
    greeting -> io.show
    answer -> io.show
    "selesai" -> io.show
    7 -> io.show
"#;
    fs::write(dir.join("multi.flow"), program).expect("write multi.flow");

    let stage1_bytes = compile_stage1_bytes();
    let stage1_stdout = run_vm_capture(
        &stage1_bytes,
        &dir,
        vec!["multi.flow".into(), "multi.flowc".into()],
    );
    assert_eq!(stage1_stdout, "compiled multi.flow -> multi.flowc\n");

    let out_bytes = fs::read(dir.join("multi.flowc")).expect("read multi.flowc");
    let module = parser::parse(program).expect("parse multi");
    let mut interp_out = Vec::new();
    runtime::run(&module, Cursor::new(Vec::<u8>::new()), &mut interp_out).expect("interp multi");

    let vm_out = run_vm_capture(&out_bytes, &dir, Vec::new());
    assert_eq!(vm_out, "Halo\n42\nselesai\n7\n");
    assert_eq!(vm_out, String::from_utf8(interp_out).expect("utf8"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn stage1_lexer_tokenizes_flowcode_source() {
    let dir = unique_temp_dir("lexer");
    let lexer_src = fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/compiler_fc/lexer.flow"
    ))
    .expect("read compiler_fc/lexer.flow");
    fs::write(dir.join("lexer.flow"), lexer_src).expect("write lexer.flow");
    fs::write(
        dir.join("main.flow"),
        r#"
use io
use lexer as lx

@main
    "use io\n// skip\n@main\n    42 -> io.show" -> lx.tokenize -> toks
    toks -> loop tok
        tok.kind -> io.show
"#,
    )
    .expect("write main.flow");

    let checked = compiler::check_project(dir.join("main.flow")).expect("check lexer project");
    let compiled = compiler::compile(&checked, Backend::BytecodeV1).expect("compile lexer project");
    let out = run_vm_capture(compiled.as_bytes().expect("bytes"), &dir, Vec::new());
    assert_eq!(
        out,
        "kw_use\nident\nnewline\nnewline\nfn_decl\nnewline\nint_lit\narrow\nident\nnewline\neof\n"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn stage1_compiles_escapes_booleans_negatives_and_local_debug_names() {
    let dir = unique_temp_dir("literals");
    let program = r#"
use io

@main
    "a\nb\tc\"d\\e" -> msg
    true -> flag
    false -> off
    -42 -> neg
    msg -> io.show
    flag -> io.show
    off -> io.show
    neg -> io.show
"#;
    let stage1_bytes = compile_stage1_bytes();
    let out_bytes = compile_with_stage1(&dir, &stage1_bytes, "lit.flow", "lit.flowc", program);
    let decoded = artifact::decode(&out_bytes).expect("decode lit.flowc");

    assert_eq!(decoded.functions[0].local_count, 4);
    assert_eq!(
        decoded.functions[0].local_names,
        vec!["msg", "flag", "off", "neg"]
    );
    assert_eq!(
        decoded.functions[0].spans.len(),
        decoded.functions[0].instructions.len()
    );
    // Must emit real LoadLocal / StoreLocal ops, not constant-fold away variables
    assert!(
        decoded.functions[0]
            .instructions
            .iter()
            .any(|op| matches!(op, artifact::Opcode::StoreLocal(_)))
    );
    assert!(
        decoded.functions[0]
            .instructions
            .iter()
            .any(|op| matches!(op, artifact::Opcode::LoadLocal(_)))
    );
    assert!(decoded.capabilities.stdout, "BIT_STDOUT must be set");
    assert!(!decoded.capabilities.stderr, "BIT_STDERR must not be set");

    let vm_out = run_vm_capture(&out_bytes, &dir, Vec::new());
    let interp_out = run_interp_capture(program);
    assert_eq!(vm_out, "a\nb\tc\"d\\e\ntrue\nfalse\n-42\n");
    assert_eq!(vm_out, interp_out);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn stage1_compiles_binary_ops_and_mutable_reassignment() {
    let dir = unique_temp_dir("binops");
    let program = r#"
use io

@main
    10 -> set x
    x + 5 -> x
    x -> io.show
    x - 3 -> io.show
    x * 2 -> io.show
    x / 5 -> io.show
    x % 4 -> io.show
    x == 15 -> io.show
    x != 15 -> io.show
    x < 20 -> io.show
    x <= 15 -> io.show
    x > 10 -> io.show
    x >= 15 -> io.show
    true and false -> io.show
    true or false -> io.show
"#;
    let stage1_bytes = compile_stage1_bytes();
    let out_bytes = compile_with_stage1(&dir, &stage1_bytes, "ops.flow", "ops.flowc", program);
    let vm_out = run_vm_capture(&out_bytes, &dir, Vec::new());
    let interp_out = run_interp_capture(program);
    assert_eq!(
        vm_out,
        "15\n12\n30\n3\n3\ntrue\nfalse\ntrue\ntrue\ntrue\ntrue\nfalse\ntrue\n"
    );
    assert_eq!(vm_out, interp_out);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn stage1_compiles_branches_and_fixed_count_loops() {
    let dir = unique_temp_dir("control");
    let program = r#"
use io

@main
    0 -> set total
    4 -> rounds
    loop rounds
        total + 1 -> total
        total % 2 -> rem
        rem == 0
            yes ->
                "even" -> io.show
            no ->
                "odd" -> io.show
    loop 2
        total + 10 -> total
    total -> io.show
    total >= 24
        yes ->
            "ok" -> io.show
        no ->
            "bad" -> io.show
"#;
    let stage1_bytes = compile_stage1_bytes();
    let out_bytes = compile_with_stage1(&dir, &stage1_bytes, "ctl.flow", "ctl.flowc", program);
    let vm_out = run_vm_capture(&out_bytes, &dir, Vec::new());
    let interp_out = run_interp_capture(program);
    assert_eq!(vm_out, "odd\neven\nodd\neven\n24\nok\n");
    assert_eq!(vm_out, interp_out);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn stage1_compiles_io_write_stderr_flush_and_sys_target_os() {
    let dir = unique_temp_dir("io");
    let program = r#"
use io
use sys

@main
    "hi-" -> io.write
    io.flush
    sys.target_os -> os
    os -> io.show
    "warn" -> io.show_error
"#;
    let stage1_bytes = compile_stage1_bytes();
    let out_bytes = compile_with_stage1(&dir, &stage1_bytes, "io.flow", "io.flowc", program);
    let decoded = artifact::decode(&out_bytes).expect("decode io.flowc");
    assert!(decoded.capabilities.stdout, "BIT_STDOUT must be set");
    assert!(decoded.capabilities.stderr, "BIT_STDERR must be set");

    let (stdout, stderr) = run_vm_capture_both(&out_bytes, &dir, Vec::new()).expect("vm run");
    let expected_os = std::env::consts::OS;
    assert_eq!(stdout, format!("hi-{expected_os}\n"));
    assert_eq!(stderr, "warn\n");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn stage1_builds_are_byte_for_byte_deterministic() {
    let dir = unique_temp_dir("det");
    let program = r#"
use io

@main
    1 -> set n
    loop 3
        n * 2 -> n
        n -> io.show
    n == 8
        yes ->
            "done" -> io.show
        no ->
            "fail" -> io.show
"#;
    let stage1_bytes = compile_stage1_bytes();
    let first = compile_with_stage1(&dir, &stage1_bytes, "det.flow", "a.flowc", program);
    let second = compile_with_stage1(&dir, &stage1_bytes, "det.flow", "b.flowc", program);
    assert_eq!(
        first, second,
        "stage1 output must be byte-identical across rebuilds"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn stage1_reports_clear_diagnostics_on_invalid_input() {
    let dir = unique_temp_dir("diag");
    let stage1_bytes = compile_stage1_bytes();

    let cases = [
        (
            "undef.flow",
            "use io\n@main\n    missing_var -> io.show\n",
            "undefined symbol",
        ),
        (
            "tab.flow",
            "use io\n@main\n\t\"x\" -> io.show\n",
            "tabs are not allowed",
        ),
        (
            "unmatched_no.flow",
            "use io\n@main\n    no ->\n        \"x\" -> io.show\n",
            "unmatched 'no ->'",
        ),
        (
            "missing_yes.flow",
            "use io\n@main\n    true\n    \"x\" -> io.show\n",
            "expected 'yes ->'",
        ),
        (
            "no_main.flow",
            "use io\n@helper\n    \"x\" -> io.show\n",
            "missing @main",
        ),
    ];

    for (name, src, expected_msg) in cases {
        fs::write(dir.join(name), src).expect("write bad source");
        let err = run_vm_capture_both(&stage1_bytes, &dir, vec![name.into(), "bad.flowc".into()])
            .expect_err(&format!("{name} should fail"));
        assert!(
            err.contains(expected_msg),
            "{name}: expected {expected_msg:?} in error {err:?}"
        );
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn stage1_executes_in_clean_env_without_rustc_or_cargo() {
    let dir = unique_temp_dir("clean_env");
    let stage1_bytes = compile_stage1_bytes();
    let stage1_path = dir.join("stage1.flowc");
    fs::write(&stage1_path, &stage1_bytes).expect("write stage1.flowc");
    let program = "use io\n@main\n    \"clean\" -> io.show\n";
    fs::write(dir.join("app.flow"), program).expect("write app.flow");

    let flow_bin = env!("CARGO_BIN_EXE_flowcode");
    let compile_out = std::process::Command::new(flow_bin)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .args([
            "exec",
            stage1_path.to_str().unwrap(),
            "--",
            "app.flow",
            "app.flowc",
        ])
        .output()
        .expect("run flow exec stage1.flowc");
    assert!(
        compile_out.status.success(),
        "clean-env stage1 compile failed: stderr={}",
        String::from_utf8_lossy(&compile_out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&compile_out.stdout),
        "compiled app.flow -> app.flowc\n"
    );

    let app_path = dir.join("app.flowc");
    let run_out = std::process::Command::new(flow_bin)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .args(["exec", app_path.to_str().unwrap()])
        .output()
        .expect("run flow exec app.flowc");
    assert!(
        run_out.status.success(),
        "clean-env app exec failed: stderr={}",
        String::from_utf8_lossy(&run_out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&run_out.stdout), "clean\n");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn stage1_compiles_multi_function_and_list_pipeline() {
    let dir = unique_temp_dir("multifn");
    let stage1_bytes = compile_stage1_bytes();
    let sample = r#"
use io

@double n:int
    n * 2 -> back

@main
    [1, 2, 3] -> nums
    nums -> loop x
        x -> double -> io.show
"#;
    let out_bytes = compile_with_stage1(&dir, &stage1_bytes, "sample.flow", "sample.flowc", sample);
    let decoded = artifact::decode(&out_bytes).expect("decode sample.flowc");
    assert_eq!(decoded.functions.len(), 2);
    let vm_out = run_vm_capture(&out_bytes, &dir, Vec::new());
    let interp_out = run_interp_capture(sample);
    assert_eq!(vm_out, "2\n4\n6\n");
    assert_eq!(vm_out, interp_out);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn stage1_compiles_all_phase1_examples_with_parity() {
    let dir = unique_temp_dir("phase1_all");
    let stage1_bytes = compile_stage1_bytes();
    let examples_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/phase1");
    let mut entries: Vec<PathBuf> = fs::read_dir(&examples_dir)
        .expect("read examples/phase1")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("flow"))
        .collect();
    entries.sort();
    assert_eq!(entries.len(), 11, "expected 11 phase1 examples");

    for path in entries {
        let name = path.file_name().unwrap().to_str().unwrap();
        let out_name = format!("{name}.flowc");
        let source = fs::read_to_string(&path).expect("read example");
        let out_bytes = compile_with_stage1(&dir, &stage1_bytes, name, &out_name, &source);
        artifact::decode(&out_bytes)
            .unwrap_or_else(|e| panic!("{name}: invalid stage1 artifact: {e}"));
        let vm_out = run_vm_capture(&out_bytes, &dir, Vec::new());
        let interp_out = run_interp_capture(&source);
        assert_eq!(vm_out, interp_out, "{name}: stage1 VM output mismatch");
    }
    let _ = fs::remove_dir_all(&dir);
}

fn normalize_col(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        out.push(ch);
        if ch == ':' || ch == ' ' {
            let mut line_digits = String::new();
            while let Some(&d) = chars.peek() {
                if d.is_ascii_digit() {
                    line_digits.push(d);
                    chars.next();
                } else {
                    break;
                }
            }
            out.push_str(&line_digits);
            if !line_digits.is_empty() && chars.peek() == Some(&':') {
                chars.next();
                out.push(':');
                let mut col_digits = String::new();
                while let Some(&d) = chars.peek() {
                    if d.is_ascii_digit() {
                        col_digits.push(d);
                        chars.next();
                    } else {
                        break;
                    }
                }
                if !col_digits.is_empty() {
                    out.push('C');
                }
            }
        }
    }
    out
}

#[test]
fn stage1_compiles_all_phase2_examples_with_parity() {
    let dir = unique_temp_dir("phase2_all");
    let stage1_bytes = compile_stage1_bytes();
    let examples_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/phase2");
    let mut entries: Vec<PathBuf> = fs::read_dir(&examples_dir)
        .expect("read examples/phase2")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("flow"))
        .collect();
    entries.sort();
    assert_eq!(entries.len(), 48, "expected 48 phase2 examples");

    let span_only = [
        "41-debug-fail.flow",
        "42-debug-todo.flow",
        "43-debug-unimplemented.flow",
        "44-debug-unreachable.flow",
        "48-debug-print.flow",
    ];

    for path in entries {
        let name = path.file_name().unwrap().to_str().unwrap();
        let out_name = format!("{name}.flowc");
        let source = fs::read_to_string(&path).expect("read example");
        let out_bytes = compile_with_stage1(&dir, &stage1_bytes, name, &out_name, &source);
        artifact::decode(&out_bytes)
            .unwrap_or_else(|e| panic!("{name}: invalid stage1 artifact: {e}"));

        let module = parser::parse(&source).expect("parse example");
        let checked = compiler::check_module(module, Vec::new()).expect("check example");
        let host_compiled =
            compiler::compile(&checked, Backend::BytecodeV1).expect("host compile example");
        let host_bytes = host_compiled.as_bytes().expect("host bytes");

        let host_res = run_vm_capture_both(host_bytes, &dir, Vec::new());
        let s1_res = run_vm_capture_both(&out_bytes, &dir, Vec::new());

        match (host_res, s1_res) {
            (Ok((h_out, h_err)), Ok((s_out, s_err))) => {
                assert_eq!(s_out, h_out, "{name}: stdout mismatch");
                if span_only.contains(&name) {
                    assert_eq!(
                        normalize_col(&s_err),
                        normalize_col(&h_err),
                        "{name}: stderr mismatch"
                    );
                } else {
                    assert_eq!(s_err, h_err, "{name}: stderr mismatch");
                }
            }
            (Err(h_err), Err(s_err)) => {
                assert!(
                    span_only.contains(&name),
                    "{name}: unexpected runtime error: {s_err}"
                );
                assert_eq!(
                    normalize_col(&s_err),
                    normalize_col(&h_err),
                    "{name}: runtime error mismatch"
                );
            }
            (h, s) => panic!("{name}: outcome mismatch: host={h:?} stage1={s:?}"),
        }
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "full Stage 1->2->3 self-hosting fixed-point acceptance test; run with: cargo test --release --test stage1_compiler self_hosting -- --ignored"]
fn self_hosting_stage1_to_stage2_to_stage3_fixed_point() {
    let dir = unique_temp_dir("selfhost");
    let compiler_src = fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/compiler_fc/main.flow"
    ))
    .expect("read compiler_fc/main.flow");
    fs::write(dir.join("main.flow"), &compiler_src).expect("write main.flow");

    // Stage 0 (Rust bootstrap) compiles compiler_fc/main.flow -> stage1.flowc
    let stage1_bytes = compile_stage1_bytes();
    fs::write(dir.join("stage1.flowc"), &stage1_bytes).expect("write stage1.flowc");

    let run_compiler = |bytes: &[u8], args: Vec<String>| -> String {
        let caps = flowcode::embed::HostCapabilities::deny_all()
            .allow_filesystem(true)
            .allow_stdout(true)
            .allow_stderr(true)
            .allow_cli_args(true)
            .with_step_budget(25_000_000);
        let engine = flowcode::embed::FlowEngine::from_artifact_bytes(bytes, dir.clone(), caps)
            .expect("load compiler artifact");
        let mut out = Vec::new();
        let mut err = Vec::new();
        engine
            .run_main_with_io(
                Cursor::new(Vec::<u8>::new()),
                &mut out,
                &mut err,
                args,
                None,
            )
            .unwrap_or_else(|e| {
                panic!(
                    "compiler run failed: {e}\nstderr={}",
                    String::from_utf8_lossy(&err)
                )
            });
        String::from_utf8(out).expect("utf8 stdout")
    };

    // Stage 1 (pure FlowCode on VM, NO rustc) compiles compiler_fc/main.flow -> stage2.flowc
    let s1_out = run_compiler(
        &stage1_bytes,
        vec!["main.flow".into(), "stage2.flowc".into()],
    );
    assert_eq!(s1_out, "compiled main.flow -> stage2.flowc\n");
    let stage2_bytes = fs::read(dir.join("stage2.flowc")).expect("read stage2.flowc");
    artifact::decode(&stage2_bytes).expect("stage2.flowc must decode and validate");

    // Stage 2 (pure FlowCode self-compiled compiler, NO rustc) compiles compiler_fc/main.flow -> stage3.flowc
    let s2_out = run_compiler(
        &stage2_bytes,
        vec!["main.flow".into(), "stage3.flowc".into()],
    );
    assert_eq!(s2_out, "compiled main.flow -> stage3.flowc\n");
    let stage3_bytes = fs::read(dir.join("stage3.flowc")).expect("read stage3.flowc");
    artifact::decode(&stage3_bytes).expect("stage3.flowc must decode and validate");

    // Fixed-point determinism: stage2.flowc MUST be byte-for-byte identical to stage3.flowc!
    assert_eq!(
        stage2_bytes, stage3_bytes,
        "self-hosting fixed point violated: stage2.flowc != stage3.flowc"
    );

    // Clean-env execution of stage2.flowc without rustc/cargo compiling a multi-function program
    let sample = r#"
use io

@double n:int
    n * 2 -> back

@main
    [1, 2, 3] -> nums
    nums -> loop x
        x -> double -> io.show
"#;
    fs::write(dir.join("sample.flow"), sample).expect("write sample.flow");
    let flow_bin = env!("CARGO_BIN_EXE_flowcode");
    let compile_out = std::process::Command::new(flow_bin)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .args([
            "exec",
            dir.join("stage2.flowc").to_str().unwrap(),
            "--",
            "sample.flow",
            "sample.flowc",
        ])
        .output()
        .expect("run stage2 in clean env");
    assert!(
        compile_out.status.success(),
        "stage2 clean-env compile failed: {}",
        String::from_utf8_lossy(&compile_out.stderr)
    );
    let run_out = std::process::Command::new(flow_bin)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .args(["exec", dir.join("sample.flowc").to_str().unwrap()])
        .output()
        .expect("run sample.flowc in clean env");
    assert!(
        run_out.status.success(),
        "sample.flowc failed: {}",
        String::from_utf8_lossy(&run_out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&run_out.stdout), "2\n4\n6\n");
    let _ = fs::remove_dir_all(&dir);
}
