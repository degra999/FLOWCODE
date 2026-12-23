use std::io::Cursor;

use flowcode::repl;

#[test]
fn evaluates_cells_and_supports_help_and_quit() {
    let input = Cursor::new(b":help\n1 + 2 -> result\nresult -> io.show\n\n:q\n".to_vec());
    let mut output = Vec::new();
    let mut diagnostics = Vec::new();

    repl::run(
        input,
        &mut output,
        &mut diagnostics,
        std::env::current_dir().unwrap(),
    )
    .unwrap();

    let output = String::from_utf8(output).unwrap();
    assert!(output.contains("Commands: :help, :quit, :q"));
    assert!(output.contains("flow> ....> ....> 3\nflow> Bye."));
    assert!(diagnostics.is_empty());
}

#[test]
fn evaluates_multiline_control_flow_inside_a_cell() {
    let input = Cursor::new(
        b"true\n    yes ->\n        5 -> io.show\n    no ->\n        0 -> io.show\n\n:quit\n"
            .to_vec(),
    );
    let mut output = Vec::new();
    let mut diagnostics = Vec::new();

    repl::run(
        input,
        &mut output,
        &mut diagnostics,
        std::env::current_dir().unwrap(),
    )
    .unwrap();

    assert!(String::from_utf8(output).unwrap().contains("5\n"));
    assert!(diagnostics.is_empty());
}

#[test]
fn reports_cell_errors_and_continues_to_the_next_cell() {
    let input = Cursor::new(b"1 + true -> result\n\n7 -> io.show\n\n:quit\n".to_vec());
    let mut output = Vec::new();
    let mut diagnostics = Vec::new();

    repl::run(
        input,
        &mut output,
        &mut diagnostics,
        std::env::current_dir().unwrap(),
    )
    .unwrap();

    assert!(String::from_utf8(output).unwrap().contains("7\n"));
    let diagnostics = String::from_utf8(diagnostics).unwrap();
    assert!(diagnostics.contains("error: type mismatch"));
    assert!(diagnostics.contains("<repl>:9:"), "{diagnostics}");
}

#[test]
fn cells_have_isolated_bindings() {
    let input = Cursor::new(b"1 -> value\n\nvalue -> io.show\n\n:quit\n".to_vec());
    let mut output = Vec::new();
    let mut diagnostics = Vec::new();

    repl::run(
        input,
        &mut output,
        &mut diagnostics,
        std::env::current_dir().unwrap(),
    )
    .unwrap();

    assert!(String::from_utf8(output).unwrap().matches("1\n").count() == 0);
    assert!(
        String::from_utf8(diagnostics)
            .unwrap()
            .contains("unknown variable `value`")
    );
}

#[test]
fn executes_pending_cell_at_end_of_input() {
    let input = Cursor::new(b"9 -> io.show\n".to_vec());
    let mut output = Vec::new();
    let mut diagnostics = Vec::new();

    repl::run(
        input,
        &mut output,
        &mut diagnostics,
        std::env::current_dir().unwrap(),
    )
    .unwrap();

    assert!(String::from_utf8(output).unwrap().contains("9\n"));
    assert!(diagnostics.is_empty());
}

#[test]
fn routes_cell_error_output_to_diagnostics_stream() {
    let input = Cursor::new(b"\"problem\" -> io.show_error\n\n:quit\n".to_vec());
    let mut output = Vec::new();
    let mut diagnostics = Vec::new();

    repl::run(
        input,
        &mut output,
        &mut diagnostics,
        std::env::current_dir().unwrap(),
    )
    .unwrap();

    assert!(!String::from_utf8(output).unwrap().contains("problem\n"));
    assert_eq!(diagnostics, b"problem\n");
}
