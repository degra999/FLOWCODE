//! Minimal zero-dependency Language Server Protocol (LSP) server for FlowCode (`flow lsp`).
//!
//! Communicates via standard `Content-Length`-framed JSON-RPC 2.0 messages over stdio.
//! Supports real-time diagnostics (parse/type errors and warnings), document formatting,
//! document symbols, go-to-definition, and hover information.

use std::collections::BTreeMap;
use std::io::{self, BufRead, Write};

use crate::checker;
use crate::formatter::format_source;
use crate::parser::{self, Module, TypeRef};

#[derive(Debug, Clone, PartialEq)]
enum Json {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<Json>),
    Object(BTreeMap<String, Json>),
}

impl Json {
    fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(s) => Some(s),
            _ => None,
        }
    }

    fn as_u64(&self) -> Option<u64> {
        match self {
            Self::Number(n) if *n >= 0.0 && n.is_finite() => Some(*n as u64),
            _ => None,
        }
    }

    fn as_object(&self) -> Option<&BTreeMap<String, Json>> {
        match self {
            Self::Object(map) => Some(map),
            _ => None,
        }
    }

    fn as_array(&self) -> Option<&[Json]> {
        match self {
            Self::Array(items) => Some(items),
            _ => None,
        }
    }

    fn get(&self, key: &str) -> Option<&Json> {
        self.as_object()?.get(key)
    }

    fn to_json_string(&self) -> String {
        let mut out = String::new();
        self.write_to(&mut out);
        out
    }

    fn write_to(&self, out: &mut String) {
        match self {
            Self::Null => out.push_str("null"),
            Self::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Self::Number(n) => {
                if n.fract() == 0.0 && *n >= i64::MIN as f64 && *n <= i64::MAX as f64 {
                    out.push_str(&format!("{}", *n as i64));
                } else {
                    out.push_str(&format!("{n}"));
                }
            }
            Self::String(s) => write_json_string(s, out),
            Self::Array(items) => {
                out.push('[');
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    item.write_to(out);
                }
                out.push(']');
            }
            Self::Object(map) => {
                out.push('{');
                for (i, (k, v)) in map.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    write_json_string(k, out);
                    out.push(':');
                    v.write_to(out);
                }
                out.push('}');
            }
        }
    }
}

fn write_json_string(s: &str, out: &mut String) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn parse(input: &'a str) -> Result<Json, String> {
        let mut parser = Self {
            bytes: input.as_bytes(),
            pos: 0,
        };
        let value = parser.parse_value(0)?;
        parser.skip_ws();
        if parser.pos != parser.bytes.len() {
            return Err("trailing characters after JSON value".to_owned());
        }
        Ok(value)
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len()
            && matches!(self.bytes[self.pos], b' ' | b'\t' | b'\r' | b'\n')
        {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn parse_value(&mut self, depth: usize) -> Result<Json, String> {
        if depth > 64 {
            return Err("JSON nesting depth exceeded".to_owned());
        }
        self.skip_ws();
        match self.peek() {
            Some(b'{') => self.parse_object(depth + 1),
            Some(b'[') => self.parse_array(depth + 1),
            Some(b'"') => self.parse_string().map(Json::String),
            Some(b't') => self.expect_literal(b"true", Json::Bool(true)),
            Some(b'f') => self.expect_literal(b"false", Json::Bool(false)),
            Some(b'n') => self.expect_literal(b"null", Json::Null),
            Some(b'-' | b'0'..=b'9') => self.parse_number(),
            Some(ch) => Err(format!("unexpected byte {} in JSON", ch as char)),
            None => Err("unexpected end of JSON input".to_owned()),
        }
    }

    fn expect_literal(&mut self, lit: &[u8], value: Json) -> Result<Json, String> {
        if self.bytes[self.pos..].starts_with(lit) {
            self.pos += lit.len();
            Ok(value)
        } else {
            Err("invalid JSON literal".to_owned())
        }
    }

    fn parse_object(&mut self, depth: usize) -> Result<Json, String> {
        self.pos += 1; // '{'
        let mut map = BTreeMap::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(Json::Object(map));
        }
        loop {
            self.skip_ws();
            let key = self.parse_string()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err("expected ':' in JSON object".to_owned());
            }
            self.pos += 1;
            let value = self.parse_value(depth)?;
            map.insert(key, value);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(Json::Object(map));
                }
                _ => return Err("expected ',' or '}' in JSON object".to_owned()),
            }
        }
    }

    fn parse_array(&mut self, depth: usize) -> Result<Json, String> {
        self.pos += 1; // '['
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(Json::Array(items));
        }
        loop {
            items.push(self.parse_value(depth)?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(Json::Array(items));
                }
                _ => return Err("expected ',' or ']' in JSON array".to_owned()),
            }
        }
    }

    fn parse_string(&mut self) -> Result<String, String> {
        if self.peek() != Some(b'"') {
            return Err("expected '\"' to start JSON string".to_owned());
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos += 1;
            match b {
                b'"' => return Ok(out),
                b'\\' => {
                    let esc = self
                        .bytes
                        .get(self.pos)
                        .copied()
                        .ok_or_else(|| "unterminated escape sequence".to_owned())?;
                    self.pos += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\x08'),
                        b'f' => out.push('\x0c'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let hex = self
                                .bytes
                                .get(self.pos..self.pos + 4)
                                .ok_or_else(|| "invalid \\u escape".to_owned())?;
                            let hex_str = std::str::from_utf8(hex)
                                .map_err(|_| "invalid \\u escape".to_owned())?;
                            let code = u32::from_str_radix(hex_str, 16)
                                .map_err(|_| "invalid \\u hex digits".to_owned())?;
                            self.pos += 4;
                            if let Some(ch) = char::from_u32(code) {
                                out.push(ch);
                            }
                        }
                        _ => return Err("unsupported JSON escape".to_owned()),
                    }
                }
                _ => {
                    let start = self.pos - 1;
                    while self.pos < self.bytes.len()
                        && self.bytes[self.pos] != b'"'
                        && self.bytes[self.pos] != b'\\'
                    {
                        self.pos += 1;
                    }
                    let slice = std::str::from_utf8(&self.bytes[start..self.pos])
                        .map_err(|_| "invalid UTF-8 in JSON string".to_owned())?;
                    out.push_str(slice);
                }
            }
        }
        Err("unterminated JSON string".to_owned())
    }

    fn parse_number(&mut self) -> Result<Json, String> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        while matches!(
            self.peek(),
            Some(b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-')
        ) {
            self.pos += 1;
        }
        let text = std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| "invalid JSON number".to_owned())?;
        text.parse::<f64>()
            .map(Json::Number)
            .map_err(|_| format!("invalid JSON number: {text}"))
    }
}

fn read_lsp_message<R: BufRead>(reader: &mut R) -> io::Result<Option<String>> {
    let mut content_length: Option<usize> = None;
    loop {
        let mut line = String::new();
        let read = reader.read_line(&mut line)?;
        if read == 0 {
            return Ok(None);
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        if let Some((name, value)) = trimmed.split_once(':')
            && name.eq_ignore_ascii_case("Content-Length")
        {
            content_length = value.trim().parse::<usize>().ok();
        }
    }
    let len = content_length
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "missing Content-Length"))?;
    if len > 16 * 1024 * 1024 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "LSP message exceeds 16 MiB limit",
        ));
    }
    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf)?;
    String::from_utf8(buf)
        .map(Some)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

fn write_lsp_message<W: Write>(writer: &mut W, payload: &Json) -> io::Result<()> {
    let body = payload.to_json_string();
    write!(writer, "Content-Length: {}\r\n\r\n{}", body.len(), body)?;
    writer.flush()
}

fn obj(pairs: impl IntoIterator<Item = (&'static str, Json)>) -> Json {
    let mut map = BTreeMap::new();
    for (k, v) in pairs {
        map.insert(k.to_owned(), v);
    }
    Json::Object(map)
}

fn position_json(line_zero: u64, char_zero: u64) -> Json {
    obj([
        ("line", Json::Number(line_zero as f64)),
        ("character", Json::Number(char_zero as f64)),
    ])
}

fn range_json(line_zero: u64, char_zero: u64, end_char: u64) -> Json {
    obj([
        ("start", position_json(line_zero, char_zero)),
        ("end", position_json(line_zero, end_char.max(char_zero))),
    ])
}

fn diagnostic_json(line: usize, column: usize, severity: u8, message: &str) -> Json {
    let l = line.saturating_sub(1) as u64;
    let c = column.saturating_sub(1) as u64;
    obj([
        ("range", range_json(l, c, c + 1)),
        ("severity", Json::Number(severity as f64)),
        ("source", Json::String("flowcode".to_owned())),
        ("message", Json::String(message.to_owned())),
    ])
}

fn analyze_document(text: &str) -> Vec<Json> {
    let module = match parser::parse(text) {
        Ok(module) => module,
        Err(error) => {
            return vec![diagnostic_json(
                error.position.line,
                error.position.column,
                1,
                &error.message,
            )];
        }
    };
    match checker::check_with_warnings(&module) {
        Ok(warnings) => warnings
            .into_iter()
            .map(|w| diagnostic_json(w.position.line, w.position.column, 2, &w.message))
            .collect(),
        Err(error) => vec![diagnostic_json(
            error.position.line,
            error.position.column,
            1,
            &error.message,
        )],
    }
}

fn format_type_ref(ty: &TypeRef) -> String {
    if ty.arguments.is_empty() {
        ty.name.clone()
    } else {
        let args = ty
            .arguments
            .iter()
            .map(format_type_ref)
            .collect::<Vec<_>>()
            .join(", ");
        format!("{}<{args}>", ty.name)
    }
}

fn find_decl_line(text: &str, prefix: &str, name: &str) -> Option<(usize, usize)> {
    for (idx, raw_line) in text.lines().enumerate() {
        let trimmed = raw_line.trim_start();
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            let ident: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            if ident == name {
                let col = raw_line.len() - trimmed.len();
                return Some((idx, col));
            }
        }
    }
    None
}

fn word_at(text: &str, target_line: usize, target_col: usize) -> Option<String> {
    let line = text.lines().nth(target_line)?;
    let bytes = line.as_bytes();
    if bytes.is_empty() {
        return None;
    }
    let idx = target_col.min(bytes.len() - 1);
    let is_ident = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'.';
    if !is_ident(bytes[idx]) {
        return None;
    }
    let mut start = idx;
    while start > 0 && is_ident(bytes[start - 1]) {
        start -= 1;
    }
    let mut end = idx;
    while end < bytes.len() && is_ident(bytes[end]) {
        end += 1;
    }
    std::str::from_utf8(&bytes[start..end])
        .ok()
        .map(str::to_owned)
}

fn document_symbols(text: &str, module: &Module) -> Vec<Json> {
    let mut symbols = Vec::new();
    for s in &module.structs {
        let (line, col) = find_decl_line(text, "#", &s.name).unwrap_or((0, 0));
        symbols.push(obj([
            ("name", Json::String(s.name.clone())),
            ("kind", Json::Number(23.0)), // SymbolKind::Struct
            (
                "range",
                range_json(line as u64, col as u64, (col + s.name.len() + 1) as u64),
            ),
            (
                "selectionRange",
                range_json(line as u64, col as u64, (col + s.name.len() + 1) as u64),
            ),
        ]));
    }
    for e in &module.enums {
        let (line, col) = find_decl_line(text, "#", &e.name).unwrap_or((0, 0));
        symbols.push(obj([
            ("name", Json::String(e.name.clone())),
            ("kind", Json::Number(10.0)), // SymbolKind::Enum
            (
                "range",
                range_json(line as u64, col as u64, (col + e.name.len() + 1) as u64),
            ),
            (
                "selectionRange",
                range_json(line as u64, col as u64, (col + e.name.len() + 1) as u64),
            ),
        ]));
    }
    for f in &module.functions {
        let (line, col) = find_decl_line(text, "@", &f.name).unwrap_or((0, 0));
        symbols.push(obj([
            ("name", Json::String(f.name.clone())),
            ("kind", Json::Number(12.0)), // SymbolKind::Function
            (
                "range",
                range_json(line as u64, col as u64, (col + f.name.len() + 1) as u64),
            ),
            (
                "selectionRange",
                range_json(line as u64, col as u64, (col + f.name.len() + 1) as u64),
            ),
        ]));
    }
    symbols
}

fn hover_text(module: &Module, ident: &str) -> Option<String> {
    if let Some(func) = module.functions.iter().find(|f| f.name == ident) {
        let params = func
            .parameters
            .iter()
            .map(|p| format!("{}:{}", p.name, format_type_ref(&p.ty)))
            .collect::<Vec<_>>()
            .join(" ");
        return Some(if params.is_empty() {
            format!("```flowcode\n@{}\n```", func.name)
        } else {
            format!("```flowcode\n@{} {params}\n```", func.name)
        });
    }
    if let Some(st) = module.structs.iter().find(|s| s.name == ident) {
        let fields = st
            .fields
            .iter()
            .map(|f| format!("    {}:{}", f.name, format_type_ref(&f.ty)))
            .collect::<Vec<_>>()
            .join("\n");
        return Some(format!("```flowcode\n#{}\n{fields}\n```", st.name));
    }
    if let Some(en) = module.enums.iter().find(|e| e.name == ident) {
        let variants = en
            .variants
            .iter()
            .map(|v| {
                if v.fields.is_empty() {
                    format!("    {}", v.name)
                } else {
                    let fields = v
                        .fields
                        .iter()
                        .map(|f| format!("{}:{}", f.name, format_type_ref(&f.ty)))
                        .collect::<Vec<_>>()
                        .join(" ");
                    format!("    {} {fields}", v.name)
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        return Some(format!("```flowcode\n#{}\n{variants}\n```", en.name));
    }
    match ident {
        "io.show" => Some("`io.show(value)` — prints a value followed by a newline to stdout.".to_owned()),
        "io.write" => Some("`io.write(text:string)` — writes raw UTF-8 text to stdout.".to_owned()),
        "io.show_error" => Some("`io.show_error(text:string)` — writes a line to stderr.".to_owned()),
        "io.flush" => Some("`io.flush()` — flushes the host output stream.".to_owned()),
        "debug.assert" => Some("`debug.assert(cond:bool)` — fails at runtime if condition is false.".to_owned()),
        "debug.format" => Some("`debug.format(value) -> string` — stable type-revealing debug representation.".to_owned()),
        "sys.run" => Some("`sys.run(argv:list<string>) -> Result<ProcessOutput, #ProcessError>` — capability-gated subprocess execution (no shell).".to_owned()),
        "sys.args" => Some("`sys.args() -> list<string>` — explicit UTF-8 CLI arguments after `--`.".to_owned()),
        "sys.target_os" => Some("`sys.target_os() -> string` — host runtime compile-time target OS.".to_owned()),
        _ => None,
    }
}

/// Runs the FlowCode LSP server loop on the given buffered input and output streams.
pub fn run_server<R: BufRead, W: Write>(mut reader: R, mut writer: W) -> io::Result<()> {
    let mut documents: BTreeMap<String, String> = BTreeMap::new();
    let mut shutdown_requested = false;

    while let Some(raw) = read_lsp_message(&mut reader)? {
        let msg = match JsonParser::parse(&raw) {
            Ok(val) => val,
            Err(err) => {
                let resp = obj([
                    ("jsonrpc", Json::String("2.0".to_owned())),
                    ("id", Json::Null),
                    (
                        "error",
                        obj([
                            ("code", Json::Number(-32700.0)),
                            ("message", Json::String(format!("parse error: {err}"))),
                        ]),
                    ),
                ]);
                write_lsp_message(&mut writer, &resp)?;
                continue;
            }
        };

        let id = msg.get("id").cloned();
        let method = msg.get("method").and_then(Json::as_str).unwrap_or("");
        let params = msg.get("params");

        match method {
            "initialize" => {
                let result = obj([
                    (
                        "capabilities",
                        obj([
                            ("textDocumentSync", Json::Number(1.0)), // Full sync
                            ("documentFormattingProvider", Json::Bool(true)),
                            ("documentSymbolProvider", Json::Bool(true)),
                            ("definitionProvider", Json::Bool(true)),
                            ("hoverProvider", Json::Bool(true)),
                            (
                                "completionProvider",
                                obj([(
                                    "triggerCharacters",
                                    Json::Array(vec![Json::String(".".to_owned())]),
                                )]),
                            ),
                        ]),
                    ),
                    (
                        "serverInfo",
                        obj([
                            ("name", Json::String("flowcode-lsp".to_owned())),
                            (
                                "version",
                                Json::String(env!("CARGO_PKG_VERSION").to_owned()),
                            ),
                        ]),
                    ),
                ]);
                if let Some(id) = id {
                    write_lsp_message(
                        &mut writer,
                        &obj([
                            ("jsonrpc", Json::String("2.0".to_owned())),
                            ("id", id),
                            ("result", result),
                        ]),
                    )?;
                }
            }
            "initialized" => {}
            "shutdown" => {
                shutdown_requested = true;
                if let Some(id) = id {
                    write_lsp_message(
                        &mut writer,
                        &obj([
                            ("jsonrpc", Json::String("2.0".to_owned())),
                            ("id", id),
                            ("result", Json::Null),
                        ]),
                    )?;
                }
            }
            "exit" => {
                if shutdown_requested {
                    return Ok(());
                }
                return Ok(());
            }
            "textDocument/didOpen" => {
                if let Some(doc) = params.and_then(|p| p.get("textDocument"))
                    && let (Some(uri), Some(text)) = (
                        doc.get("uri").and_then(Json::as_str),
                        doc.get("text").and_then(Json::as_str),
                    )
                {
                    let diags = analyze_document(text);
                    documents.insert(uri.to_owned(), text.to_owned());
                    write_lsp_message(
                        &mut writer,
                        &obj([
                            ("jsonrpc", Json::String("2.0".to_owned())),
                            (
                                "method",
                                Json::String("textDocument/publishDiagnostics".to_owned()),
                            ),
                            (
                                "params",
                                obj([
                                    ("uri", Json::String(uri.to_owned())),
                                    ("diagnostics", Json::Array(diags)),
                                ]),
                            ),
                        ]),
                    )?;
                }
            }
            "textDocument/didChange" => {
                if let Some(p) = params
                    && let Some(uri) = p
                        .get("textDocument")
                        .and_then(|d| d.get("uri"))
                        .and_then(Json::as_str)
                    && let Some(text) = p
                        .get("contentChanges")
                        .and_then(Json::as_array)
                        .and_then(|arr| arr.last())
                        .and_then(|chg| chg.get("text"))
                        .and_then(Json::as_str)
                {
                    let diags = analyze_document(text);
                    documents.insert(uri.to_owned(), text.to_owned());
                    write_lsp_message(
                        &mut writer,
                        &obj([
                            ("jsonrpc", Json::String("2.0".to_owned())),
                            (
                                "method",
                                Json::String("textDocument/publishDiagnostics".to_owned()),
                            ),
                            (
                                "params",
                                obj([
                                    ("uri", Json::String(uri.to_owned())),
                                    ("diagnostics", Json::Array(diags)),
                                ]),
                            ),
                        ]),
                    )?;
                }
            }
            "textDocument/didClose" => {
                if let Some(uri) = params
                    .and_then(|p| p.get("textDocument"))
                    .and_then(|d| d.get("uri"))
                    .and_then(Json::as_str)
                {
                    documents.remove(uri);
                    write_lsp_message(
                        &mut writer,
                        &obj([
                            ("jsonrpc", Json::String("2.0".to_owned())),
                            (
                                "method",
                                Json::String("textDocument/publishDiagnostics".to_owned()),
                            ),
                            (
                                "params",
                                obj([
                                    ("uri", Json::String(uri.to_owned())),
                                    ("diagnostics", Json::Array(Vec::new())),
                                ]),
                            ),
                        ]),
                    )?;
                }
            }
            "textDocument/formatting" => {
                let result = params
                    .and_then(|p| p.get("textDocument"))
                    .and_then(|d| d.get("uri"))
                    .and_then(Json::as_str)
                    .and_then(|uri| documents.get(uri))
                    .and_then(|text| {
                        let formatted = format_source(text).ok()?;
                        if formatted == *text {
                            return Some(Json::Array(Vec::new()));
                        }
                        let line_count = text.lines().count() as u64;
                        let last_len = text.lines().last().map_or(0, str::len) as u64;
                        Some(Json::Array(vec![obj([
                            (
                                "range",
                                obj([
                                    ("start", position_json(0, 0)),
                                    ("end", position_json(line_count, last_len)),
                                ]),
                            ),
                            ("newText", Json::String(formatted)),
                        ])]))
                    })
                    .unwrap_or(Json::Null);
                if let Some(id) = id {
                    write_lsp_message(
                        &mut writer,
                        &obj([
                            ("jsonrpc", Json::String("2.0".to_owned())),
                            ("id", id),
                            ("result", result),
                        ]),
                    )?;
                }
            }
            "textDocument/documentSymbol" => {
                let result = params
                    .and_then(|p| p.get("textDocument"))
                    .and_then(|d| d.get("uri"))
                    .and_then(Json::as_str)
                    .and_then(|uri| documents.get(uri))
                    .and_then(|text| parser::parse(text).ok().map(|m| document_symbols(text, &m)))
                    .map(Json::Array)
                    .unwrap_or_else(|| Json::Array(Vec::new()));
                if let Some(id) = id {
                    write_lsp_message(
                        &mut writer,
                        &obj([
                            ("jsonrpc", Json::String("2.0".to_owned())),
                            ("id", id),
                            ("result", result),
                        ]),
                    )?;
                }
            }
            "textDocument/definition" => {
                let result = params
                    .and_then(|p| {
                        let uri = p.get("textDocument")?.get("uri")?.as_str()?;
                        let pos = p.get("position")?;
                        let line = pos.get("line")?.as_u64()? as usize;
                        let ch = pos.get("character")?.as_u64()? as usize;
                        let text = documents.get(uri)?;
                        let word = word_at(text, line, ch)?;
                        let (def_line, def_col) = find_decl_line(text, "@", &word)
                            .or_else(|| find_decl_line(text, "#", &word))?;
                        Some(obj([
                            ("uri", Json::String(uri.to_owned())),
                            (
                                "range",
                                range_json(
                                    def_line as u64,
                                    def_col as u64,
                                    (def_col + word.len() + 1) as u64,
                                ),
                            ),
                        ]))
                    })
                    .unwrap_or(Json::Null);
                if let Some(id) = id {
                    write_lsp_message(
                        &mut writer,
                        &obj([
                            ("jsonrpc", Json::String("2.0".to_owned())),
                            ("id", id),
                            ("result", result),
                        ]),
                    )?;
                }
            }
            "textDocument/hover" => {
                let result = params
                    .and_then(|p| {
                        let uri = p.get("textDocument")?.get("uri")?.as_str()?;
                        let pos = p.get("position")?;
                        let line = pos.get("line")?.as_u64()? as usize;
                        let ch = pos.get("character")?.as_u64()? as usize;
                        let text = documents.get(uri)?;
                        let word = word_at(text, line, ch)?;
                        let module = parser::parse(text).ok()?;
                        let markdown = hover_text(&module, &word)?;
                        Some(obj([(
                            "contents",
                            obj([
                                ("kind", Json::String("markdown".to_owned())),
                                ("value", Json::String(markdown)),
                            ]),
                        )]))
                    })
                    .unwrap_or(Json::Null);
                if let Some(id) = id {
                    write_lsp_message(
                        &mut writer,
                        &obj([
                            ("jsonrpc", Json::String("2.0".to_owned())),
                            ("id", id),
                            ("result", result),
                        ]),
                    )?;
                }
            }
            "textDocument/completion" => {
                let result = params
                    .and_then(|p| {
                        let uri = p.get("textDocument")?.get("uri")?.as_str()?;
                        let pos = p.get("position")?;
                        let line = pos.get("line")?.as_u64()? as usize;
                        let ch = pos.get("character")?.as_u64()? as usize;
                        let text = documents.get(uri)?;
                        let prefix = word_at(text, line, ch.saturating_sub(1)).unwrap_or_default();
                        Some(Json::Array(completion_items(text, &prefix)))
                    })
                    .unwrap_or_else(|| Json::Array(Vec::new()));
                if let Some(id) = id {
                    write_lsp_message(
                        &mut writer,
                        &obj([
                            ("jsonrpc", Json::String("2.0".to_owned())),
                            ("id", id),
                            ("result", result),
                        ]),
                    )?;
                }
            }
            _ => {
                if let Some(id) = id {
                    write_lsp_message(
                        &mut writer,
                        &obj([
                            ("jsonrpc", Json::String("2.0".to_owned())),
                            ("id", id),
                            (
                                "error",
                                obj([
                                    ("code", Json::Number(-32601.0)),
                                    (
                                        "message",
                                        Json::String(format!("method not found: {method}")),
                                    ),
                                ]),
                            ),
                        ]),
                    )?;
                }
            }
        }
    }

    Ok(())
}

fn completion_items(text: &str, prefix: &str) -> Vec<Json> {
    let mut items: Vec<(String, u8, &'static str)> = Vec::new();
    for kw in [
        "use",
        "as",
        "yes",
        "no",
        "loop",
        "stop",
        "next",
        "back",
        "match",
        "set",
        "call",
        "fail",
        "propagate",
        "and",
        "or",
        "not",
        "true",
        "false",
    ] {
        items.push((kw.to_owned(), 14, "keyword"));
    }
    for entry in [
        "io.show",
        "io.write",
        "io.show_error",
        "io.ask",
        "io.flush",
        "fs.read",
        "fs.read_bytes",
        "fs.write",
        "fs.write_bytes",
        "fs.exists",
        "fs.is_file",
        "fs.is_dir",
        "fs.join",
        "fs.parent",
        "fs.file_name",
        "fs.extension",
        "text.length",
        "text.byte_length",
        "text.replace",
        "text.split",
        "text.join",
        "text.trim",
        "text.bytes",
        "math.abs",
        "math.min",
        "math.max",
        "math.pow",
        "math.sqrt",
        "math.clamp",
        "math.bit_xor",
        "math.bit_and",
        "math.shr_u",
        "collections.count",
        "collections.add",
        "collections.at",
        "collections.put",
        "collections.get",
        "collections.keys",
        "collections.values",
        "collections.sort",
        "collections.reverse",
        "collections.flatten",
        "convert.to_int",
        "convert.to_float",
        "convert.to_str",
        "option.unwrap",
        "option.expect",
        "option.ok_or",
        "result.unwrap",
        "result.expect",
        "result.to_option",
        "debug.assert",
        "debug.format",
        "debug.print",
        "debug.fail",
        "sys.args",
        "sys.target_os",
        "sys.now",
        "sys.wait",
        "sys.run",
    ] {
        items.push((entry.to_owned(), 3, "stdlib"));
    }
    if let Ok(module) = parser::parse(text) {
        for f in module.functions {
            items.push((f.name, 3, "function"));
        }
        for s in module.structs {
            items.push((s.name, 22, "struct"));
        }
        for e in module.enums {
            let ename = e.name;
            items.push((ename.clone(), 13, "enum"));
            for v in e.variants {
                items.push((format!("{ename}.{}", v.name), 20, "enum variant"));
            }
        }
    }
    items
        .into_iter()
        .filter(|(label, _, _)| prefix.is_empty() || label.starts_with(prefix))
        .map(|(label, kind, detail)| {
            obj([
                ("label", Json::String(label)),
                ("kind", Json::Number(kind as f64)),
                ("detail", Json::String(detail.to_owned())),
            ])
        })
        .collect()
}

/// Runs the LSP server attached to process stdin/stdout.
pub fn run_stdio() -> io::Result<()> {
    run_server(io::stdin().lock(), io::stdout().lock())
}
