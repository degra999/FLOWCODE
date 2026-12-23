use std::error::Error;
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Position {
    pub source_id: usize,
    pub line: usize,
    pub column: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub kind: TokenKind,
    pub position: Position,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StringLiteral {
    pub parts: Vec<StringPart>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StringPart {
    Text(String),
    Interpolation(String),
}

impl StringLiteral {
    pub fn static_value(&self) -> Option<String> {
        let mut value = String::new();
        for part in &self.parts {
            match part {
                StringPart::Text(text) => value.push_str(text),
                StringPart::Interpolation(_) => return None,
            }
        }
        Some(value)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    At,
    Hash,
    Arrow,
    Pipe,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    EqualEqual,
    BangEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    Dot,
    Colon,
    Comma,
    LeftBracket,
    RightBracket,
    Identifier(String),
    Integer(i64),
    Float(f64),
    String(StringLiteral),
    Set,
    Yes,
    No,
    Loop,
    Stop,
    Next,
    Use,
    Back,
    Fail,
    And,
    Or,
    Not,
    True,
    False,
    Indent,
    Dedent,
    Newline,
    Eof,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LexErrorKind {
    UnexpectedIndent,
    InvalidIndentWidth,
    TabIndentation,
    UnexpectedCharacter(char),
    UnterminatedString,
    InvalidEscape(char),
    InvalidInterpolation,
    InvalidInteger,
    InvalidFloat,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LexError {
    pub kind: LexErrorKind,
    pub position: Position,
}

impl fmt::Display for LexError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} at {}:{}",
            self.kind, self.position.line, self.position.column
        )
    }
}

impl fmt::Display for LexErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnexpectedIndent => write!(f, "unexpected indentation"),
            Self::InvalidIndentWidth => write!(f, "indentation must use groups of 4 spaces"),
            Self::TabIndentation => write!(f, "tabs are not allowed for indentation"),
            Self::UnexpectedCharacter(ch) => write!(f, "unexpected character {ch:?}"),
            Self::UnterminatedString => write!(f, "unterminated string"),
            Self::InvalidEscape(ch) => write!(f, "invalid string escape \\{ch}"),
            Self::InvalidInterpolation => {
                write!(f, "string interpolation must use $identifier")
            }
            Self::InvalidInteger => write!(f, "integer literal is outside the int range"),
            Self::InvalidFloat => write!(f, "invalid or out-of-range float literal"),
        }
    }
}

impl Error for LexError {}

pub fn lex(source: &str) -> Result<Vec<Token>, LexError> {
    let mut tokens = Vec::new();
    let mut indentation = vec![0usize];
    let mut saw_code = false;

    for (line_index, raw_line) in source.split_terminator('\n').enumerate() {
        let line_number = line_index + 1;
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let chars: Vec<char> = line.chars().collect();
        let mut content_start = 0;

        while chars.get(content_start) == Some(&' ') {
            content_start += 1;
        }

        if chars.get(content_start) == Some(&'\t') {
            return Err(LexError {
                kind: LexErrorKind::TabIndentation,
                position: Position {
                    source_id: 0,
                    line: line_number,
                    column: content_start + 1,
                },
            });
        }

        if content_start == chars.len()
            || (chars.get(content_start) == Some(&'/')
                && chars.get(content_start + 1) == Some(&'/'))
        {
            continue;
        }

        let indent = content_start;
        let position = Position {
            source_id: 0,
            line: line_number,
            column: 1,
        };
        if indent % 4 != 0 {
            return Err(LexError {
                kind: LexErrorKind::InvalidIndentWidth,
                position,
            });
        }
        if !saw_code && indent != 0 {
            return Err(LexError {
                kind: LexErrorKind::UnexpectedIndent,
                position,
            });
        }

        let current_indent = *indentation
            .last()
            .expect("indentation stack starts at zero");
        if indent > current_indent {
            if indent != current_indent + 4 {
                return Err(LexError {
                    kind: LexErrorKind::InvalidIndentWidth,
                    position,
                });
            }
            indentation.push(indent);
            tokens.push(Token {
                kind: TokenKind::Indent,
                position,
            });
        } else if indent < current_indent {
            while indent < *indentation.last().expect("indentation stack is non-empty") {
                indentation.pop();
                tokens.push(Token {
                    kind: TokenKind::Dedent,
                    position,
                });
            }
            debug_assert_eq!(
                indent,
                *indentation
                    .last()
                    .expect("indentation stack starts at zero")
            );
        }

        scan_line(&chars, content_start, line_number, &mut tokens)?;
        tokens.push(Token {
            kind: TokenKind::Newline,
            position: Position {
                source_id: 0,
                line: line_number,
                column: chars.len() + 1,
            },
        });
        saw_code = true;
    }

    let eof_line = source.lines().count() + 1;
    let eof_position = Position {
        source_id: 0,
        line: eof_line,
        column: 1,
    };
    while indentation.len() > 1 {
        indentation.pop();
        tokens.push(Token {
            kind: TokenKind::Dedent,
            position: eof_position,
        });
    }
    tokens.push(Token {
        kind: TokenKind::Eof,
        position: eof_position,
    });

    Ok(tokens)
}

fn scan_line(
    chars: &[char],
    start: usize,
    line: usize,
    tokens: &mut Vec<Token>,
) -> Result<(), LexError> {
    let mut index = start;

    while index < chars.len() {
        let ch = chars[index];
        let position = Position {
            source_id: 0,
            line,
            column: index + 1,
        };

        if ch == ' ' {
            index += 1;
            continue;
        }
        if ch == '/' && chars.get(index + 1) == Some(&'/') {
            break;
        }
        if ch == '"' {
            let (value, next_index) = scan_string(chars, index, line)?;
            tokens.push(Token {
                kind: TokenKind::String(value),
                position,
            });
            index = next_index;
            continue;
        }
        if ch.is_ascii_digit() {
            let (kind, next_index) = scan_number(chars, index, line)?;
            tokens.push(Token { kind, position });
            index = next_index;
            continue;
        }
        if is_identifier_start(ch) {
            let start_index = index;
            index += 1;
            while chars
                .get(index)
                .is_some_and(|next| is_identifier_continue(*next))
            {
                index += 1;
            }
            let word: String = chars[start_index..index].iter().collect();
            tokens.push(Token {
                kind: keyword_or_identifier(word),
                position,
            });
            continue;
        }

        let (kind, width) = match ch {
            '-' if chars.get(index + 1) == Some(&'>') => (TokenKind::Arrow, 2),
            '=' if chars.get(index + 1) == Some(&'=') => (TokenKind::EqualEqual, 2),
            '!' if chars.get(index + 1) == Some(&'=') => (TokenKind::BangEqual, 2),
            '<' if chars.get(index + 1) == Some(&'=') => (TokenKind::LessEqual, 2),
            '>' if chars.get(index + 1) == Some(&'=') => (TokenKind::GreaterEqual, 2),
            '@' => (TokenKind::At, 1),
            '#' => (TokenKind::Hash, 1),
            '|' => (TokenKind::Pipe, 1),
            '+' => (TokenKind::Plus, 1),
            '-' => (TokenKind::Minus, 1),
            '*' => (TokenKind::Star, 1),
            '/' => (TokenKind::Slash, 1),
            '%' => (TokenKind::Percent, 1),
            '<' => (TokenKind::Less, 1),
            '>' => (TokenKind::Greater, 1),
            '.' => (TokenKind::Dot, 1),
            ':' => (TokenKind::Colon, 1),
            ',' => (TokenKind::Comma, 1),
            '[' => (TokenKind::LeftBracket, 1),
            ']' => (TokenKind::RightBracket, 1),
            _ => {
                return Err(LexError {
                    kind: LexErrorKind::UnexpectedCharacter(ch),
                    position,
                });
            }
        };
        tokens.push(Token { kind, position });
        index += width;
    }

    Ok(())
}

fn scan_string(
    chars: &[char],
    start: usize,
    line: usize,
) -> Result<(StringLiteral, usize), LexError> {
    let mut value = String::new();
    let mut parts = Vec::new();
    let mut index = start + 1;

    while index < chars.len() {
        match chars[index] {
            '"' => {
                if !value.is_empty() {
                    parts.push(StringPart::Text(value));
                }
                return Ok((StringLiteral { parts }, index + 1));
            }
            '\\' => {
                index += 1;
                let Some(escaped) = chars.get(index).copied() else {
                    return Err(LexError {
                        kind: LexErrorKind::UnterminatedString,
                        position: Position {
                            source_id: 0,
                            line,
                            column: start + 1,
                        },
                    });
                };
                let decoded = match escaped {
                    '"' => '"',
                    '\\' => '\\',
                    'n' => '\n',
                    'r' => '\r',
                    't' => '\t',
                    '$' => '$',
                    other => {
                        return Err(LexError {
                            kind: LexErrorKind::InvalidEscape(other),
                            position: Position {
                                source_id: 0,
                                line,
                                column: index + 1,
                            },
                        });
                    }
                };
                value.push(decoded);
                index += 1;
            }
            '$' => {
                if !chars
                    .get(index + 1)
                    .is_some_and(|next| is_identifier_start(*next))
                {
                    return Err(LexError {
                        kind: LexErrorKind::InvalidInterpolation,
                        position: Position {
                            source_id: 0,
                            line,
                            column: index + 1,
                        },
                    });
                }
                index += 1;
                let name_start = index;
                while chars
                    .get(index)
                    .is_some_and(|next| is_identifier_continue(*next))
                {
                    index += 1;
                }
                if !value.is_empty() {
                    parts.push(StringPart::Text(std::mem::take(&mut value)));
                }
                parts.push(StringPart::Interpolation(
                    chars[name_start..index].iter().collect(),
                ));
            }
            ch => {
                value.push(ch);
                index += 1;
            }
        }
    }

    Err(LexError {
        kind: LexErrorKind::UnterminatedString,
        position: Position {
            source_id: 0,
            line,
            column: start + 1,
        },
    })
}

fn scan_number(chars: &[char], start: usize, line: usize) -> Result<(TokenKind, usize), LexError> {
    let mut index = start;
    while chars.get(index).is_some_and(|ch| ch.is_ascii_digit()) {
        index += 1;
    }

    let has_fraction = chars.get(index) == Some(&'.')
        && chars.get(index + 1).is_some_and(|ch| ch.is_ascii_digit());
    if has_fraction {
        index += 1;
        while chars.get(index).is_some_and(|ch| ch.is_ascii_digit()) {
            index += 1;
        }
    }

    let has_exponent = matches!(chars.get(index), Some('e' | 'E'));
    if has_exponent {
        let exponent_start = index;
        index += 1;
        if matches!(chars.get(index), Some('+' | '-')) {
            index += 1;
        }
        let digit_start = index;
        while chars.get(index).is_some_and(|ch| ch.is_ascii_digit()) {
            index += 1;
        }
        if digit_start == index {
            return Err(LexError {
                kind: LexErrorKind::InvalidFloat,
                position: Position {
                    source_id: 0,
                    line,
                    column: exponent_start + 1,
                },
            });
        }
    }

    let literal: String = chars[start..index].iter().collect();
    if has_fraction || has_exponent {
        let value = literal.parse::<f64>().map_err(|_| LexError {
            kind: LexErrorKind::InvalidFloat,
            position: Position {
                source_id: 0,
                line,
                column: start + 1,
            },
        })?;
        if !value.is_finite() {
            return Err(LexError {
                kind: LexErrorKind::InvalidFloat,
                position: Position {
                    source_id: 0,
                    line,
                    column: start + 1,
                },
            });
        }
        Ok((TokenKind::Float(value), index))
    } else {
        let value = literal.parse::<i64>().map_err(|_| LexError {
            kind: LexErrorKind::InvalidInteger,
            position: Position {
                source_id: 0,
                line,
                column: start + 1,
            },
        })?;
        Ok((TokenKind::Integer(value), index))
    }
}

fn is_identifier_start(ch: char) -> bool {
    ch == '_' || ch.is_ascii_alphabetic()
}

fn is_identifier_continue(ch: char) -> bool {
    is_identifier_start(ch) || ch.is_ascii_digit()
}

fn keyword_or_identifier(word: String) -> TokenKind {
    match word.as_str() {
        "set" => TokenKind::Set,
        "yes" => TokenKind::Yes,
        "no" => TokenKind::No,
        "loop" => TokenKind::Loop,
        "stop" => TokenKind::Stop,
        "next" => TokenKind::Next,
        "use" => TokenKind::Use,
        "back" => TokenKind::Back,
        "fail" => TokenKind::Fail,
        "and" => TokenKind::And,
        "or" => TokenKind::Or,
        "not" => TokenKind::Not,
        "true" => TokenKind::True,
        "false" => TokenKind::False,
        _ => TokenKind::Identifier(word),
    }
}
