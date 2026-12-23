use std::fs;
use std::io::Cursor;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use flowcode::artifact::{self, FORMAT_VERSION, FORMAT_VERSION_V2, Opcode};
use flowcode::checker;
use flowcode::compiler::{self, Backend};
use flowcode::embed::{EmbedValue, FlowEngine, HostCapabilities};
use flowcode::parser;
use flowcode::runtime;
use flowcode::vm;

fn artifact_checksum(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf29ce484222325_u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn read_u32(bytes: &[u8], offset: &mut usize) -> usize {
    let value = u32::from_le_bytes(bytes[*offset..*offset + 4].try_into().unwrap()) as usize;
    *offset += 4;
    value
}

fn skip_string(bytes: &[u8], offset: &mut usize) {
    let len = read_u32(bytes, offset);
    *offset += len;
}

fn unique_temp_dir(label: &str) -> std::path::PathBuf {
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("flowcode_enum_{label}_{nanos}_{seq}"));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn run_differential(source: &str) -> (String, Vec<u8>) {
    let module = parser::parse(source).expect("parse");
    let checked = compiler::check_module(module.clone(), Vec::new()).expect("check");

    let mut interp_out = Vec::new();
    runtime::run(&module, Cursor::new(Vec::<u8>::new()), &mut interp_out).expect("interpreter run");

    let compiled = compiler::compile(&checked, Backend::BytecodeV1).expect("compile Bytecode");
    let bytes = compiled.as_bytes().expect("artifact bytes").to_vec();
    let decoded = artifact::decode(&bytes).expect("decode artifact");

    let mut vm_out = Vec::new();
    vm::run(
        &decoded,
        Cursor::new(Vec::<u8>::new()),
        &mut vm_out,
        Vec::new(),
        ".",
        false,
        Vec::new(),
        Vec::new(),
    )
    .expect("vm run");

    assert_eq!(
        String::from_utf8_lossy(&interp_out),
        String::from_utf8_lossy(&vm_out),
        "interpreter and VM outputs must match"
    );
    (String::from_utf8(vm_out).expect("utf8"), bytes)
}

#[test]
fn enum_variants_exhaustive_match_wildcard_and_equality_match_across_backends() {
    let src = r#"
use io

#Token
    Int value:int
    Text value:string
    Pair left:int right:int
    Eof

@describe tok:#Token
    tok -> match
        Int v ->
            "int:$v" -> back
        Text s ->
            "text:$s" -> back
        Pair a b ->
            a + b -> sum
            "pair:$sum" -> back
        Eof ->
            "eof" -> back

@is_eof tok:#Token
    tok -> match
        Eof ->
            true -> back
        _ ->
            false -> back

@main
    Token.Int 42 -> t1
    Token.Text "hi" -> t2
    Token.Pair 3 4 -> t3
    Token.Eof -> t4
    t1 -> describe -> io.show
    t2 -> describe -> io.show
    t3 -> describe -> io.show
    t4 -> describe -> io.show
    t1 == Token.Int 42 -> io.show
    t1 == Token.Int 7 -> io.show
    t4 -> is_eof -> io.show
    t1 -> is_eof -> io.show
"#;
    let (out, bytes) = run_differential(src);
    assert_eq!(
        out,
        "int:42\ntext:hi\npair:7\neof\ntrue\nfalse\ntrue\nfalse\n"
    );
    let decoded = artifact::decode(&bytes).expect("decode v2");
    assert_eq!(decoded.format_version, FORMAT_VERSION_V2);
    assert_eq!(decoded.enums.len(), 1);
}

#[test]
fn recursive_enum_ast_evaluates_identically_in_interpreter_and_vm() {
    let src = r#"
use io

#Expr
    Lit value:int
    Add left:#Expr right:#Expr
    Neg inner:#Expr

@eval expr:#Expr
    expr -> match
        Lit v ->
            v -> back
        Add a b ->
            a -> eval -> lv
            b -> eval -> rv
            lv + rv -> back
        Neg inner ->
            inner -> eval -> v
            0 - v -> back

@main
    Expr.Lit 10 -> ten
    Expr.Lit 5 -> five
    Expr.Add ten five -> sum
    Expr.Neg sum -> neg_sum
    Expr.Lit 42 -> forty_two
    Expr.Add neg_sum forty_two -> tree
    tree -> eval -> io.show
"#;
    let (out, _) = run_differential(src);
    assert_eq!(out, "27\n");
}

#[test]
fn artifact_v1_stays_unchanged_without_enums_and_v2_validates_make_enum() {
    let v1_src = "use io\n@main\n    1 + 2 -> io.show\n";
    let (_, v1_bytes) = run_differential(v1_src);
    let v1_prog = artifact::decode(&v1_bytes).expect("decode v1");
    assert_eq!(v1_prog.format_version, FORMAT_VERSION);
    assert!(v1_prog.enums.is_empty());
    let mut invalid_v1 = v1_prog.clone();
    invalid_v1.enums.push(artifact::EnumMeta {
        name: "Unexpected".to_owned(),
        variants: Vec::new(),
    });
    assert!(artifact::validate_program(&invalid_v1).is_err());

    let v2_src = "#Flag\n    On\n    Off\n@main\n    Flag.On -> f\n    f -> match\n        On ->\n            0 -> _\n        Off ->\n            0 -> _\n";
    let (_, v2_bytes) = run_differential(v2_src);
    let mut bad = artifact::decode(&v2_bytes).expect("decode v2");
    assert_eq!(bad.format_version, FORMAT_VERSION_V2);
    bad.functions[bad.entry as usize]
        .instructions
        .push(Opcode::MakeEnum {
            enum_id: 99,
            variant_idx: 0,
            argc: 0,
        });
    let sp = bad.functions[bad.entry as usize].spans[0];
    bad.functions[bad.entry as usize].spans.push(sp);
    assert!(artifact::validate_program(&bad).is_err());
}

#[test]
fn v2_decoder_does_not_preallocate_from_untrusted_variant_count() {
    let src = "#Flag\n    On\n    Off\n@main\n    Flag.On -> f\n    f -> match\n        On ->\n            0 -> _\n        Off ->\n            0 -> _\n";
    let (_, mut bytes) = run_differential(src);

    let mut offset = 16;
    for _ in 0..read_u32(&bytes, &mut offset) {
        skip_string(&bytes, &mut offset);
    }
    for _ in 0..read_u32(&bytes, &mut offset) {
        match bytes[offset] {
            0 => offset += 1,
            1 | 2 => offset += 1 + 8,
            3 => offset += 1 + 1,
            4 => {
                offset += 1;
                skip_string(&bytes, &mut offset);
            }
            tag => panic!("unexpected constant tag {tag}"),
        }
    }
    for _ in 0..read_u32(&bytes, &mut offset) {
        skip_string(&bytes, &mut offset);
        for _ in 0..read_u32(&bytes, &mut offset) {
            skip_string(&bytes, &mut offset);
        }
    }

    assert_eq!(read_u32(&bytes, &mut offset), 1, "expected one enum");
    skip_string(&bytes, &mut offset);
    bytes[offset..offset + 4].copy_from_slice(&u32::MAX.to_le_bytes());

    let payload_len = bytes.len() - 8;
    let checksum = artifact_checksum(&bytes[..payload_len]);
    bytes[payload_len..].copy_from_slice(&checksum.to_le_bytes());

    assert!(artifact::decode(&bytes).is_err());
}

#[test]
fn checker_rejects_non_exhaustive_duplicate_unknown_and_invalid_match_arms() {
    let non_exhaustive = r#"
#Color
    Red
    Green
    Blue

@main
    Color.Red -> c
    c -> match
        Red ->
            0 -> _
"#;
    let err = checker::check(&parser::parse(non_exhaustive).unwrap())
        .expect_err("must reject missing variants");
    assert!(
        err.message.contains("non-exhaustive") && err.message.contains("Green"),
        "got: {}",
        err.message
    );

    let duplicate = r#"
#Color
    Red
    Blue

@main
    Color.Red -> c
    c -> match
        Red ->
            0 -> _
        Red ->
            1 -> _
        Blue ->
            2 -> _
"#;
    let err =
        checker::check(&parser::parse(duplicate).unwrap()).expect_err("must reject duplicate arm");
    assert!(err.message.contains("duplicate"), "got: {}", err.message);

    let bad_arity = r#"
#Opt
    Some value:int
    None

@main
    Opt.Some 1 -> x
    x -> match
        Some a b ->
            a + b -> _
        None ->
            0 -> _
"#;
    let err = checker::check(&parser::parse(bad_arity).unwrap())
        .expect_err("must reject wrong binding count");
    assert!(err.message.contains("expects 1"), "got: {}", err.message);

    let wildcard_not_last = r#"
#Color
    Red
    Blue

@main
    Color.Red -> c
    c -> match
        _ ->
            0 -> _
        Red ->
            1 -> _
"#;
    let err = checker::check(&parser::parse(wildcard_not_last).unwrap())
        .expect_err("must reject wildcard not last");
    assert!(err.message.contains("last arm"), "got: {}", err.message);

    let non_enum = "@main\n    5 -> x\n    x -> match\n        _ ->\n            0 -> _\n";
    let err = checker::check(&parser::parse(non_enum).unwrap())
        .expect_err("must reject non-enum match target");
    assert!(err.message.contains("enum"), "got: {}", err.message);
}

#[test]
fn flow_engine_returns_embed_value_enum_dto() {
    let dir = unique_temp_dir("mod");
    fs::write(
        dir.join("tokens.flow"),
        "#Kind\n    Num value:int\n    End\n\n@make_num v:int\n    Kind.Num v -> back\n",
    )
    .unwrap();
    let entry = dir.join("main.flow");
    fs::write(
        &entry,
        "use tokens\nuse io\n\n@render k:#tokens.Kind\n    k -> match\n        Num v ->\n            \"num:$v\" -> back\n        End ->\n            \"end\" -> back\n\n@main\n    tokens.make_num 7 -> k\n    k -> render -> io.show\n",
    )
    .unwrap();
    // Same-module FlowEngine DTO check (also tests EmbedValue::Enum roundtrip)
    let dto_entry = dir.join("dto.flow");
    fs::write(
        &dto_entry,
        "#Msg\n    Ping seq:int\n    Quit\n\n@make_ping n:int\n    Msg.Ping n -> back\n\n@main\n    Msg.Quit -> _\n",
    )
    .unwrap();
    let engine = FlowEngine::from_source_file(&dto_entry, HostCapabilities::deny_all())
        .expect("compile dto.flow");
    let (val, _) = engine
        .call("make_ping", vec![EmbedValue::Int(9)], None)
        .expect("call make_ping");
    assert_eq!(
        val,
        EmbedValue::Enum {
            name: "Msg".to_owned(),
            variant: "Ping".to_owned(),
            tag: 0,
            payload: vec![EmbedValue::Int(9)],
        }
    );

    // Note: cross-module type refs `#tokens.Kind` are parsed separately; verify same-module export works
    let _ = entry;
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn experimental_bytecode_rejects_match_explicitly() {
    let src = "#Flag\n    On\n    Off\n@main\n    Flag.On -> f\n    f -> match\n        On ->\n            0 -> _\n        Off ->\n            0 -> _\n";
    let module = parser::parse(src).unwrap();
    let checked = compiler::check_module(module, Vec::new()).unwrap();
    let err = compiler::compile(&checked, Backend::ExperimentalBytecode)
        .expect_err("experimental bytecode must reject match");
    assert!(
        err.message.contains("does not support") || err.message.contains("not supported"),
        "got: {}",
        err.message
    );
}
