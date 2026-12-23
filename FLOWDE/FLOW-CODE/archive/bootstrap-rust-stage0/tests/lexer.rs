use flowcode::lexer::{LexErrorKind, Position, StringLiteral, StringPart, TokenKind, lex};

fn kinds(source: &str) -> Vec<TokenKind> {
    lex(source)
        .expect("source should lex")
        .into_iter()
        .map(|token| token.kind)
        .collect()
}

#[test]
fn tokenizes_keywords_and_function_prefixes() {
    assert_eq!(
        kinds("@main\n    true -> set active\n"),
        vec![
            TokenKind::At,
            TokenKind::Identifier("main".into()),
            TokenKind::Newline,
            TokenKind::Indent,
            TokenKind::True,
            TokenKind::Arrow,
            TokenKind::Set,
            TokenKind::Identifier("active".into()),
            TokenKind::Newline,
            TokenKind::Dedent,
            TokenKind::Eof,
        ]
    );
}

#[test]
fn emits_indent_and_dedent_for_nested_blocks() {
    let tokens = kinds("@main\n    yes ->\n        1 -> value\n    no ->\n        0 -> value\n");
    assert_eq!(
        tokens
            .iter()
            .filter(|kind| **kind == TokenKind::Indent)
            .count(),
        3
    );
    assert_eq!(
        tokens
            .iter()
            .filter(|kind| **kind == TokenKind::Dedent)
            .count(),
        3
    );
}

#[test]
fn ignores_blank_lines_and_comments_without_changing_indent() {
    let tokens = kinds("@main\n    // comment\n\n    1 -> value // tail\n");
    assert_eq!(
        tokens
            .iter()
            .filter(|kind| **kind == TokenKind::Indent)
            .count(),
        1
    );
    assert!(tokens.contains(&TokenKind::Integer(1)));
    assert_eq!(
        tokens
            .iter()
            .filter(|kind| **kind == TokenKind::Newline)
            .count(),
        2
    );
}

#[test]
fn tokenizes_integer_float_and_exponent_literals() {
    assert_eq!(
        kinds("0 42 -7 1.25 2.0e3\n"),
        vec![
            TokenKind::Integer(0),
            TokenKind::Integer(42),
            TokenKind::Minus,
            TokenKind::Integer(7),
            TokenKind::Float(1.25),
            TokenKind::Float(2000.0),
            TokenKind::Newline,
            TokenKind::Eof,
        ]
    );
}

#[test]
fn decodes_supported_string_escapes_and_keeps_interpolation() {
    assert_eq!(
        kinds(r#""hello\n$name \$ 100%""#),
        vec![
            TokenKind::String(StringLiteral {
                parts: vec![
                    StringPart::Text("hello\n".into()),
                    StringPart::Interpolation("name".into()),
                    StringPart::Text(" $ 100%".into()),
                ],
            }),
            TokenKind::Newline,
            TokenKind::Eof,
        ]
    );
}

#[test]
fn tokenizes_all_v1_operators() {
    assert_eq!(
        kinds("-> | + - * / % == != < <= > >= . : , [ ]\n"),
        vec![
            TokenKind::Arrow,
            TokenKind::Pipe,
            TokenKind::Plus,
            TokenKind::Minus,
            TokenKind::Star,
            TokenKind::Slash,
            TokenKind::Percent,
            TokenKind::EqualEqual,
            TokenKind::BangEqual,
            TokenKind::Less,
            TokenKind::LessEqual,
            TokenKind::Greater,
            TokenKind::GreaterEqual,
            TokenKind::Dot,
            TokenKind::Colon,
            TokenKind::Comma,
            TokenKind::LeftBracket,
            TokenKind::RightBracket,
            TokenKind::Newline,
            TokenKind::Eof,
        ]
    );
}

#[test]
fn rejects_indentation_errors() {
    for (source, expected) in [
        ("    @main\n", LexErrorKind::UnexpectedIndent),
        ("@main\n  value\n", LexErrorKind::InvalidIndentWidth),
        (
            "@main\n    value\n  other\n",
            LexErrorKind::InvalidIndentWidth,
        ),
        ("@main\n\tvalue\n", LexErrorKind::TabIndentation),
    ] {
        assert_eq!(lex(source).unwrap_err().kind, expected, "{source:?}");
    }
}

#[test]
fn rejects_unterminated_or_invalid_strings() {
    assert_eq!(
        lex("\"unterminated").unwrap_err().kind,
        LexErrorKind::UnterminatedString
    );
    assert_eq!(
        lex(r#""bad\q""#).unwrap_err().kind,
        LexErrorKind::InvalidEscape('q')
    );
    assert_eq!(
        lex(r#""value $""#).unwrap_err().kind,
        LexErrorKind::InvalidInterpolation
    );
}

#[test]
fn rejects_forbidden_syntax_and_out_of_range_numbers() {
    for source in ["()", "{}", "=", ";", "!"] {
        assert!(lex(source).is_err(), "{source:?} must be rejected");
    }
    assert_eq!(
        lex("9223372036854775808").unwrap_err().kind,
        LexErrorKind::InvalidInteger
    );
    assert_eq!(lex("1e9999").unwrap_err().kind, LexErrorKind::InvalidFloat);
}

#[test]
fn reports_source_positions_for_tokens_and_errors() {
    let tokens = lex("@main\n    \"é\" -> x").expect("source should lex");
    let string = tokens
        .iter()
        .find(|token| matches!(token.kind, TokenKind::String(_)))
        .expect("string token");
    assert_eq!(
        string.position,
        Position {
            source_id: 0,
            line: 2,
            column: 5
        }
    );

    let error = lex("@main\n    value\n  other").unwrap_err();
    assert_eq!(
        error.position,
        Position {
            source_id: 0,
            line: 3,
            column: 1
        }
    );
}
