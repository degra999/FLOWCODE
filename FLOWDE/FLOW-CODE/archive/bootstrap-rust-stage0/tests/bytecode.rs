use std::io::Cursor;

use flowcode::bytecode::{compile, run};
use flowcode::checker::check;
use flowcode::parser::parse;

fn compile_source(source: &str) -> Result<flowcode::bytecode::Program, String> {
    let module = parse(source).map_err(|error| error.to_string())?;
    check(&module).map_err(|error| error.to_string())?;
    compile(&module).map_err(|error| error.message)
}

#[test]
fn compiles_and_runs_integer_loop_bytecode() {
    let program = compile_source(
        "use io\n@main\n    0 -> set total\n    loop 128\n        total + 1 -> total\n    total -> io.show\n",
    )
    .unwrap();
    let mut output = Vec::new();
    run(&program, &mut output).unwrap();
    assert_eq!(String::from_utf8(output).unwrap(), "128\n");
}

#[test]
fn runs_zero_iteration_loop() {
    let program =
        compile_source("use io\n@main\n    0 -> set total\n    loop 0\n        total + 1 -> total\n    total -> io.show\n")
            .unwrap();
    let mut output = Vec::new();
    run(&program, &mut output).unwrap();
    assert_eq!(String::from_utf8(output).unwrap(), "0\n");
}

#[test]
fn runs_loop_with_a_runtime_count() {
    let program = compile_source(
        "use io\n@main\n    8 -> set count\n    0 -> set total\n    loop count\n        total + 1 -> total\n    total -> io.show\n",
    )
    .unwrap();
    let mut output = Vec::new();
    run(&program, &mut output).unwrap();
    assert_eq!(String::from_utf8(output).unwrap(), "8\n");
}

#[test]
fn reports_checked_integer_overflow() {
    let program = compile_source(
        "use io\n@main\n    9223372036854775807 -> set total\n    total + 1 -> total\n    total -> io.show\n",
    )
    .unwrap();
    let error = run(&program, &mut Cursor::new(Vec::new())).unwrap_err();
    assert_eq!(error.message, "integer overflow");
    assert_eq!(error.position.line, 4);
}

#[test]
fn reports_overflow_inside_a_fused_counted_loop() {
    let program = compile_source(
        "use io\n@main\n    9223372036854775806 -> set total\n    loop 2\n        total + 1 -> total\n",
    )
    .unwrap();
    let error = run(&program, &mut Cursor::new(Vec::new())).unwrap_err();
    assert_eq!(error.message, "integer overflow");
    assert_eq!(error.position.line, 5);
}

#[test]
fn preserves_the_bytecode_execution_step_limit() {
    let program = compile_source("@main\n    loop 400000\n        0 -> value\n").unwrap();
    let error = run(&program, &mut Cursor::new(Vec::new())).unwrap_err();
    assert!(error.message.contains("maximum execution step limit"));
}

#[test]
fn keeps_the_fused_loop_step_limit_at_the_exact_boundary() {
    let succeeds =
        compile_source("@main\n    0 -> set total\n    loop 499998\n        total + 1 -> total\n")
            .unwrap();
    run(&succeeds, &mut Cursor::new(Vec::new())).unwrap();

    let exceeds =
        compile_source("@main\n    0 -> set total\n    loop 499999\n        total + 1 -> total\n")
            .unwrap();
    let error = run(&exceeds, &mut Cursor::new(Vec::new())).unwrap_err();
    assert!(error.message.contains("maximum execution step limit"));
    assert_eq!(error.position.line, 4);
}

#[test]
fn preserves_the_step_limit_position_inside_a_fused_counted_loop() {
    let program = compile_source(
        "use io\n@main\n    0 -> set total\n    loop 500000\n        total + 1 -> total\n",
    )
    .unwrap();
    let error = run(&program, &mut Cursor::new(Vec::new())).unwrap_err();
    assert!(error.message.contains("maximum execution step limit"));
    assert_eq!(error.position.line, 5);
}

#[test]
fn preserves_the_step_limit_position_after_a_partial_fused_iteration() {
    let program = compile_source(
        "@main\n    0 -> set total\n    500000 -> set count\n    total + 1 -> total\n    loop count\n        total + 1 -> total\n",
    )
    .unwrap();
    let error = run(&program, &mut Cursor::new(Vec::new())).unwrap_err();
    assert!(error.message.contains("maximum execution step limit"));
    assert_eq!(error.position.line, 5);
}

#[test]
fn rejects_features_outside_the_bytecode_subset() {
    let error =
        compile_source("use io\n@main\n    true\n        yes ->\n            1 -> io.show\n")
            .unwrap_err();
    assert!(error.contains("does not support conditionals"));
}

#[test]
fn bytecode_backend_rechecks_modules_at_its_public_compile_boundary() {
    let module = parse("@main\n    true + 1 -> invalid\n").unwrap();
    let error = compile(&module).unwrap_err();
    assert!(error.message.contains("type check failed"));
    assert!(
        error
            .message
            .contains("arithmetic requires numeric operands")
    );
    assert_eq!(error.position.line, 2);
}
