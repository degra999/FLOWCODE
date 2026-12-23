use std::io::Cursor;

use flowcode::lsp;

fn frame(json: &str) -> String {
    format!("Content-Length: {}\r\n\r\n{json}", json.len())
}

fn run_lsp_session(requests: &[&str]) -> String {
    let mut input = String::new();
    for req in requests {
        input.push_str(&frame(req));
    }
    let mut output = Vec::new();
    lsp::run_server(Cursor::new(input.into_bytes()), &mut output).expect("lsp server run");
    String::from_utf8(output).expect("valid utf-8 lsp output")
}

#[test]
fn lsp_initialize_diagnostics_symbols_definition_hover_format_shutdown() {
    let valid_doc = "use io\n\n@greet name:string\n    \"hi $name\" -> io.show\n\n@main\n    \"world\" -> greet\n";
    let unformatted_doc = "use io\n\n@main\n  1 -> x\n  x -> io.show\n";
    let bad_doc = "use io\n\n@main\n    1 + \"oops\" -> io.show\n";

    let escape = |s: &str| {
        s.replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('\n', "\\n")
    };

    let init = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#;
    let initialized = r#"{"jsonrpc":"2.0","method":"initialized","params":{}}"#;
    let open_valid = format!(
        r#"{{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{{"textDocument":{{"uri":"file:///app.flow","languageId":"flowcode","version":1,"text":"{}"}}}}}}"#,
        escape(valid_doc)
    );
    let symbols = r#"{"jsonrpc":"2.0","id":2,"method":"textDocument/documentSymbol","params":{"textDocument":{"uri":"file:///app.flow"}}}"#;
    let definition = r#"{"jsonrpc":"2.0","id":3,"method":"textDocument/definition","params":{"textDocument":{"uri":"file:///app.flow"},"position":{"line":6,"character":16}}}"#;
    let hover = r#"{"jsonrpc":"2.0","id":4,"method":"textDocument/hover","params":{"textDocument":{"uri":"file:///app.flow"},"position":{"line":6,"character":16}}}"#;
    let change_bad = format!(
        r#"{{"jsonrpc":"2.0","method":"textDocument/didChange","params":{{"textDocument":{{"uri":"file:///app.flow","version":2}},"contentChanges":[{{"text":"{}"}}]}}}}"#,
        escape(bad_doc)
    );
    let change_unfmt = format!(
        r#"{{"jsonrpc":"2.0","method":"textDocument/didChange","params":{{"textDocument":{{"uri":"file:///app.flow","version":3}},"contentChanges":[{{"text":"{}"}}]}}}}"#,
        escape(unformatted_doc)
    );
    let fmt_req = r#"{"jsonrpc":"2.0","id":5,"method":"textDocument/formatting","params":{"textDocument":{"uri":"file:///app.flow"}}}"#;
    let complete_req = r#"{"jsonrpc":"2.0","id":7,"method":"textDocument/completion","params":{"textDocument":{"uri":"file:///app.flow"},"position":{"line":6,"character":16}}}"#;
    let shutdown = r#"{"jsonrpc":"2.0","id":6,"method":"shutdown","params":null}"#;
    let exit = r#"{"jsonrpc":"2.0","method":"exit","params":null}"#;

    let output = run_lsp_session(&[
        init,
        initialized,
        &open_valid,
        symbols,
        definition,
        hover,
        complete_req,
        &change_bad,
        &change_unfmt,
        fmt_req,
        shutdown,
        exit,
    ]);

    assert!(output.contains("flowcode-lsp"));
    assert!(output.contains("\"documentFormattingProvider\":true"));
    assert!(output.contains("\"documentSymbolProvider\":true"));
    assert!(output.contains("\"completionProvider\""));
    assert!(output.contains("\"label\":\"greet\""));
    assert!(output.contains("\"name\":\"greet\""));
    assert!(output.contains("\"name\":\"main\""));
    // Definition for `greet` jumps to line 2 (0-based)
    assert!(output.contains("\"line\":2"));
    // Hover displays signature
    assert!(output.contains("@greet name:string"));
    // Type error diagnostic emitted for `1 + "oops"`
    assert!(output.contains("publishDiagnostics"));
    assert!(output.contains("\"severity\":1"));
    // Formatting emits normalized 4-space indentation
    assert!(output.contains("    1 -> x"));
    // Shutdown acknowledged (BTreeMap emits keys alphabetically)
    assert!(output.contains("\"id\":6,\"jsonrpc\":\"2.0\",\"result\":null"));
}

#[test]
fn lsp_close_clears_diagnostics() {
    let bad_doc = "@main\n    1 + \"x\" -> y\n";
    let open = format!(
        r#"{{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{{"textDocument":{{"uri":"file:///bad.flow","languageId":"flowcode","version":1,"text":"{}"}}}}}}"#,
        bad_doc.replace('"', "\\\"").replace('\n', "\\n")
    );
    let close = r#"{"jsonrpc":"2.0","method":"textDocument/didClose","params":{"textDocument":{"uri":"file:///bad.flow"}}}"#;
    let output = run_lsp_session(&[&open, close]);
    assert!(output.contains("\"diagnostics\":[]"));
}
