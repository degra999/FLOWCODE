use std::fs;
use std::io::Cursor;
use std::path::PathBuf;
use std::process::Command;

use flowcode::artifact;
use flowcode::compiler::{Backend, check_module, compile};
use flowcode::debugger::{self, DebugSession};
use flowcode::diagnostics::SourceFile;
use flowcode::parser::parse;
use flowcode::vm;

fn compile_source(source: &str, name: &str) -> (artifact::BytecodeProgram, Vec<PathBuf>) {
    let module = parse(source).expect("parse");
    let path = PathBuf::from(name);
    let checked = check_module(
        module,
        vec![SourceFile {
            path: path.clone(),
            text: source.to_owned(),
        }],
    )
    .expect("check");
    let built = compile(&checked, Backend::BytecodeV1).expect("compile BytecodeV1");
    let program = artifact::decode(built.as_bytes().expect("bytes")).expect("decode");
    (program, vec![path])
}

#[test]
fn debugger_supports_breakpoints_stepping_backtrace_and_locals() {
    let source = r#"
use io

@add_one x:int
    x + 1 -> res
    res -> back

@main
    10 -> start
    start -> add_one -> out
    out -> io.show
"#;
    let (program, sources) = compile_source(source, "sample.flow");
    // Entry stop -> set breakpoint on add_one -> continue -> inspect locals & bt -> continue
    let commands = "break add_one\ncontinue\nlocals\nbacktrace\ncontinue\n";
    let mut dbg_out = Vec::new();
    let mut prog_out = Vec::new();
    let mut prog_err = Vec::new();
    let mut session = DebugSession::new(
        Cursor::new(commands.as_bytes()),
        &mut dbg_out,
        sources.clone(),
        false,
    );
    let root = std::env::temp_dir();
    debugger::run_program(
        &program,
        &mut session,
        Cursor::new(Vec::<u8>::new()),
        &mut prog_out,
        &mut prog_err,
        &root,
        false,
        Vec::new(),
        sources,
    )
    .expect("program should complete under debugger");

    let dbg_text = String::from_utf8(dbg_out).unwrap();
    let prog_text = String::from_utf8(prog_out).unwrap();
    assert_eq!(prog_text, "11\n");
    assert!(dbg_text.contains("stopped (entry) in @main"), "{dbg_text}");
    assert!(
        dbg_text.contains("breakpoint #1 set at @add_one"),
        "{dbg_text}"
    );
    assert!(
        dbg_text.contains("stopped (breakpoint) in @add_one"),
        "{dbg_text}"
    );
    assert!(dbg_text.contains("x = 10"), "{dbg_text}");
    assert!(
        dbg_text.contains("#0 @add_one") && dbg_text.contains("#1 @main"),
        "{dbg_text}"
    );
}

#[test]
fn debugger_json_protocol_and_step_over_work() {
    let source = r#"
use io

@helper n:int
    n * 2 -> back

@main
    5 -> a
    a -> helper -> b
    b -> io.show
"#;
    let (program, sources) = compile_source(source, "step.flow");
    let commands = "next\nnext\nlocals\ncontinue\n";
    let mut dbg_out = Vec::new();
    let mut prog_out = Vec::new();
    let mut prog_err = Vec::new();
    let mut session = DebugSession::new(
        Cursor::new(commands.as_bytes()),
        &mut dbg_out,
        sources.clone(),
        true,
    );
    debugger::run_program(
        &program,
        &mut session,
        Cursor::new(Vec::<u8>::new()),
        &mut prog_out,
        &mut prog_err,
        std::env::temp_dir(),
        false,
        Vec::new(),
        sources,
    )
    .expect("step-over session should succeed");

    let dbg_text = String::from_utf8(dbg_out).unwrap();
    assert!(dbg_text.contains("\"event\":\"stopped\""), "{dbg_text}");
    assert!(dbg_text.contains("\"reason\":\"next\""), "{dbg_text}");
    assert!(dbg_text.contains("\"event\":\"locals\""), "{dbg_text}");
    assert_eq!(String::from_utf8(prog_out).unwrap(), "10\n");
}

#[test]
fn runtime_error_includes_structured_stack_trace() {
    let source = r#"
use debug

@inner
    "inner failure" -> debug.fail

@outer
    inner

@main
    outer
"#;
    let (program, sources) = compile_source(source, "trace.flow");
    let mut out = Vec::new();
    let mut err = Vec::new();
    let res = vm::run_traced(
        &program,
        Cursor::new(Vec::<u8>::new()),
        &mut out,
        &mut err,
        std::env::temp_dir(),
        false,
        Vec::new(),
        sources.clone(),
    );
    let exec_err = res.expect_err("must fail with stack trace");
    assert!(exec_err.error.message.contains("inner failure"));
    let names: Vec<_> = exec_err
        .frames
        .iter()
        .map(|f| f.function.as_str())
        .collect();
    assert_eq!(names, vec!["inner", "outer", "main"]);
    let formatted = debugger::format_stack_trace(&exec_err.frames, &sources);
    assert!(formatted.contains("#0 @inner at trace.flow:"));
    assert!(formatted.contains("#1 @outer at trace.flow:"));
    assert!(formatted.contains("#2 @main at trace.flow:"));
}

#[test]
fn cli_flow_debug_runs_compiled_artifact_and_aborts_cleanly() {
    let bin = env!("CARGO_BIN_EXE_flowcode");
    let tmp = std::env::temp_dir().join(format!("flowcode_dbg_cli_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();
    let src = tmp.join("app.flow");
    let art = tmp.join("app.flowc");
    fs::write(
        &src,
        "use io\n@main\n    42 -> answer\n    answer -> io.show\n",
    )
    .unwrap();

    let build = Command::new(bin)
        .args(["build", src.to_str().unwrap(), "-o", art.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(build.status.success());

    let mut child = Command::new(bin)
        .args(["debug", art.to_str().unwrap()])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    {
        use std::io::Write;
        let stdin = child.stdin.as_mut().unwrap();
        stdin.write_all(b"step\nlocals\ncontinue\n").unwrap();
    }
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "flow debug failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("42"), "{stdout}");
    assert!(
        stdout.contains("stopped (entry)") && stdout.contains("answer = 42"),
        "{stdout}"
    );

    let _ = fs::remove_dir_all(&tmp);
}
