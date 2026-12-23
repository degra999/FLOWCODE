use flowcode::formatter::format_source;

#[test]
fn removes_trailing_whitespace_and_enforces_one_final_newline() {
    let source = "@main  \r\n    1 -> value\t \r\n\r\n";
    assert_eq!(format_source(source).unwrap(), "@main\n    1 -> value\n");
}

#[test]
fn leaves_valid_indentation_and_program_contents_unchanged() {
    let source = "@main\n    1 + 2 -> value\n";
    assert_eq!(format_source(source).unwrap(), source);
}

#[test]
fn normalizes_indentation_to_four_spaces_per_level() {
    let source = "@main\n  1 -> value\n";
    assert_eq!(format_source(source).unwrap(), "@main\n    1 -> value\n");
}

#[test]
fn refuses_to_format_invalid_flowcode() {
    let error = format_source("@main\n    true\n        yes ->\n").unwrap_err();
    assert!(error.message.contains("indented"));
}
