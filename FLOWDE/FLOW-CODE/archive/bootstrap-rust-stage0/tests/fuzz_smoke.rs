//! Deterministic property/fuzz smoke suite exercising parser, checker, formatter,
//! IR lowering/verifier, `.flowc` decoder, `.flowpkg` decoder, and LSP framing
//! against mutated and randomized inputs to ensure no host panics occur.

use std::io::Cursor;

use flowcode::artifact;
use flowcode::formatter;
use flowcode::ir;
use flowcode::lexer;
use flowcode::lsp;
use flowcode::package;
use flowcode::parser;

struct Rng(u64);

impl Rng {
    fn next_u64(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0
    }

    fn next_usize(&mut self, max: usize) -> usize {
        if max == 0 {
            0
        } else {
            (self.next_u64() as usize) % max
        }
    }
}

#[test]
fn fuzz_lexer_parser_checker_formatter_and_ir_never_panic() {
    let seeds = [
        "use io\n@main\n    1 + 2 -> x\n    x -> io.show\n",
        "#Opt\n    Some v:int\n    None\n@main\n    Opt.Some 1 -> o\n    o -> match\n        Some n ->\n            n\n        None ->\n            0\n",
        "#P\n    x:int\n    y:string\n@f a:#P\n    a.x -> back\n@main\n    P 1 \"s\" -> f\n",
        "@main\n    [1, 2, 3] -> xs\n    xs -> loop v\n        v\n",
        "use math\n@main\n    10 -> math.bit_xor 3 -> r\n",
    ];
    let alphabet: &[u8] = b" \n\t@#->:|,()[]{}<>\"'._0123456789abcdefxyz\0";
    let mut rng = Rng(0xDEAD_BEEF_CAFE_BABEu64);

    for iter in 0..800 {
        let mut buf = seeds[iter % seeds.len()].as_bytes().to_vec();
        let mutations = 1 + rng.next_usize(6);
        for _ in 0..mutations {
            let op = rng.next_usize(3);
            if op == 0 && !buf.is_empty() {
                let idx = rng.next_usize(buf.len());
                buf[idx] = alphabet[rng.next_usize(alphabet.len())];
            } else if op == 1 && buf.len() > 1 {
                let idx = rng.next_usize(buf.len());
                buf.remove(idx);
            } else {
                let idx = rng.next_usize(buf.len() + 1);
                buf.insert(idx, alphabet[rng.next_usize(alphabet.len())]);
            }
        }
        if let Ok(text) = std::str::from_utf8(&buf) {
            let _ = lexer::lex(text);
            let _ = formatter::format_source(text);
            if let Ok(module) = parser::parse(text)
                && let Ok(checked) = flowcode::compiler::check_module(module, Vec::new())
                && let Ok(ir_mod) = ir::lower_project(&checked)
            {
                let _ = ir::verify(&ir_mod);
            }
        }
    }
}

#[test]
fn fuzz_artifact_and_package_decoders_never_panic() {
    let mut rng = Rng(0x0123_4567_89AB_CDEFu64);
    for _ in 0..1_200 {
        let len = rng.next_usize(256);
        let mut buf = vec![0u8; len];
        for b in &mut buf {
            *b = (rng.next_u64() >> 32) as u8;
        }
        if rng.next_usize(4) == 0 && buf.len() >= 4 {
            buf[..4].copy_from_slice(b"FLWC");
        } else if rng.next_usize(4) == 1 && buf.len() >= 4 {
            buf[..4].copy_from_slice(b"FLPK");
        }
        let _ = artifact::decode(&buf);
        let _ = package::decode_and_verify_package(&buf, artifact::ABI_VERSION);
    }
}

#[test]
fn fuzz_lsp_server_handles_malformed_json_and_headers_without_panic() {
    let cases = [
        "Content-Length: 5\r\n\r\n{bad}",
        "Content-Length: 2\r\n\r\n[]",
        "Content-Length: 4\r\n\r\nnull",
        "Content-Length: 42\r\n\r\n{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"bogus!\"}",
        "Content-Length: 999999999\r\n\r\n",
        "BadHeader: nope\r\n\r\n",
    ];
    for case in cases {
        let mut out = Vec::new();
        let _ = lsp::run_server(Cursor::new(case.as_bytes()), &mut out);
    }
}
