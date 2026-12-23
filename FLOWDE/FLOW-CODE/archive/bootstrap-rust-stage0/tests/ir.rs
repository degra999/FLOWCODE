use flowcode::artifact::{self, ABI_VERSION, FORMAT_VERSION, MAGIC};
use flowcode::compiler::{Backend, check_module, compile};
use flowcode::diagnostics::SourceFile;
use flowcode::ir::{
    self, FunctionId, IrCallTarget, IrExpr, IrExprKind, IrStmt, IrType, Span, StructId, SymbolId,
};
use flowcode::parser::parse;
use flowcode::vm;
use std::path::PathBuf;

fn artifact_checksum(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

fn lower_source(source: &str) -> ir::IrModule {
    let module = parse(source).expect("source should parse");
    let project = check_module(
        module,
        vec![SourceFile {
            path: PathBuf::from("test.flow"),
            text: source.to_owned(),
        }],
    )
    .expect("source should type check");
    ir::lower_project(&project).expect("source should lower to Typed IR")
}

#[test]
fn lowers_and_verifies_structs_loops_pipelines_and_capabilities() {
    let source = r#"
use io
use math

#Point
    x:int
    y:int

@sum_point p:#Point
    p.x + p.y -> back

@main
    Point 3 4 -> pt
    pt -> sum_point -> total
    -5 -> math.abs | 0 -> mag
    "total=$total mag=$mag" -> io.show
"#;
    let ir_module = lower_source(source);
    ir::verify(&ir_module).expect("valid IR must pass verifier");

    assert!(ir_module.capabilities.stdout, "io.show requires stdout");
    assert!(!ir_module.capabilities.process, "no sys.run used");
    assert!(!ir_module.capabilities.filesystem, "no fs calls used");

    let dump = ir::format_ir(&ir_module);
    assert!(dump.contains("struct s0 #Point"));
    assert!(dump.contains("fn f0 @main"));
    assert!(dump.contains("fn f1 @sum_point"));
}

#[test]
fn ir_lowering_is_deterministic_across_runs() {
    let source = r#"
use io

@helper x:int
    x * 2 -> back

@main
    10 -> helper -> io.show
"#;
    let a = ir::lower_module(&parse(source).unwrap()).unwrap();
    let b = ir::lower_module(&parse(source).unwrap()).unwrap();
    assert_eq!(ir::format_ir(&a), ir::format_ir(&b));

    let prog_a = vm::compile_ir(&a).unwrap();
    let prog_b = vm::compile_ir(&b).unwrap();
    assert_eq!(artifact::encode(&prog_a), artifact::encode(&prog_b));
}

#[test]
fn verifier_rejects_corrupted_ir_invariants() {
    let base = lower_source("@main\n    1 -> x\n    x -> _unused\n");

    // Bad entry ID
    let mut bad_entry = base.clone();
    bad_entry.entry = FunctionId(99);
    assert!(ir::verify(&bad_entry).is_err());

    // Stop outside loop
    let mut bad_stop = base.clone();
    bad_stop.functions[0].body.push(IrStmt::Stop {
        span: Span {
            source_id: 0,
            line: 1,
            column: 1,
        },
    });
    assert!(ir::verify(&bad_stop).is_err());
    assert!(vm::compile_ir(&bad_stop).is_err());

    // Assign to immutable local
    let mut bad_assign = base.clone();
    bad_assign.functions[0].body.push(IrStmt::Assign {
        local: SymbolId(0),
        value: IrExpr {
            ty: IrType::Int,
            span: Span {
                source_id: 0,
                line: 2,
                column: 1,
            },
            kind: IrExprKind::Int(42),
        },
        span: Span {
            source_id: 0,
            line: 2,
            column: 1,
        },
    });
    assert!(ir::verify(&bad_assign).is_err());

    // Return type mismatch in @main
    let mut bad_ret = base.clone();
    bad_ret.functions[0].body.push(IrStmt::Return {
        value: Some(IrExpr {
            ty: IrType::Int,
            span: Span {
                source_id: 0,
                line: 2,
                column: 1,
            },
            kind: IrExprKind::Int(1),
        }),
        span: Span {
            source_id: 0,
            line: 2,
            column: 1,
        },
    });
    assert!(ir::verify(&bad_ret).is_err());

    // Invalid StructId
    let mut bad_struct = base.clone();
    bad_struct.functions[0].body.push(IrStmt::Expr(IrExpr {
        ty: IrType::Struct(StructId(999)),
        span: Span {
            source_id: 0,
            line: 1,
            column: 1,
        },
        kind: IrExprKind::Call {
            target: IrCallTarget::StructCtor(StructId(999)),
            arguments: Vec::new(),
        },
    }));
    assert!(ir::verify(&bad_struct).is_err());

    // Top-level Uninhabited local must be rejected (only allowed nested inside containers)
    let mut bad_uninhabited = base;
    bad_uninhabited.functions[0].locals[0].ty = IrType::Uninhabited;
    assert!(ir::verify(&bad_uninhabited).is_err());
}

#[test]
fn artifact_encode_decode_roundtrip_and_integrity_checks() {
    let source = r#"
use io

@main
    "hello artifact" -> io.show
"#;
    let module = parse(source).unwrap();
    let checked = check_module(
        module,
        vec![SourceFile {
            path: PathBuf::from("artifact.flow"),
            text: source.to_owned(),
        }],
    )
    .unwrap();
    let built = compile(&checked, Backend::BytecodeV1).expect("BytecodeV1 should compile");
    let bytes = built.as_bytes().expect("BytecodeV1 must emit bytes");
    assert_eq!(&bytes[..4], MAGIC);

    let decoded = artifact::decode(bytes).expect("valid artifact must decode");
    assert_eq!(decoded.format_version, FORMAT_VERSION);
    assert_eq!(decoded.abi_version, ABI_VERSION);
    assert!(decoded.capabilities.stdout);

    // Corrupted payload must fail checksum
    let mut tampered = bytes.to_vec();
    tampered[12] ^= 0xff;
    assert!(artifact::decode(&tampered).is_err());

    // Truncated payload must fail cleanly without panic
    assert!(artifact::decode(&bytes[..10]).is_err());

    // Bad magic must fail cleanly
    let mut bad_magic = bytes.to_vec();
    bad_magic[0] = b'X';
    assert!(artifact::decode(&bad_magic).is_err());

    // Untrusted counts are parsed incrementally, not used as allocation capacities.
    let mut huge_count = Vec::from(MAGIC.as_slice());
    huge_count.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
    huge_count.extend_from_slice(&ABI_VERSION.to_le_bytes());
    huge_count.extend_from_slice(&0_u32.to_le_bytes());
    huge_count.extend_from_slice(&0_u32.to_le_bytes());
    huge_count.extend_from_slice(&u32::MAX.to_le_bytes());
    let checksum = artifact_checksum(&huge_count);
    huge_count.extend_from_slice(&checksum.to_le_bytes());
    assert!(artifact::decode(&huge_count).is_err());

    // Structural bytecode errors are rejected before the VM indexes its tables.
    let mut invalid_program = decoded;
    invalid_program.functions[invalid_program.entry as usize]
        .spans
        .pop();
    assert!(artifact::validate_program(&invalid_program).is_err());
    assert!(
        vm::run(
            &invalid_program,
            std::io::Cursor::new(Vec::<u8>::new()),
            Vec::<u8>::new(),
            Vec::<u8>::new(),
            ".",
            false,
            Vec::new(),
            Vec::new(),
        )
        .is_err()
    );
}

#[test]
fn optimizer_folds_constants_identities_and_prunes_dead_code() {
    let source = "use io\n\n@calc x:int\n    x + 0 -> a\n    a * 1 -> b\n    b + 2 * 3 + 4 -> back\n    999 -> io.show\n\n@main\n    1 + 2 * 3 -> io.show\n    \"hello\" == \"world\" -> io.show\n    true and false\n        yes ->\n            \"never\" -> io.show\n        no ->\n            \"always\" -> io.show\n    not not true\n        yes ->\n            7 -> calc -> io.show\n    loop false\n        \"skipped\" -> io.show\n    loop 0\n        \"skipped_count\" -> io.show\n";
    let module = flowcode::parser::parse(source).expect("parse");
    let mut ir = flowcode::ir::lower_module(&module).expect("lower");
    let stats = flowcode::ir::optimize(&mut ir).expect("optimize");
    assert!(stats.folded_constants >= 5, "stats: {stats:?}");
    assert!(stats.simplified_identities >= 2, "stats: {stats:?}");
    assert!(stats.eliminated_branches >= 2, "stats: {stats:?}");
    assert!(stats.eliminated_dead_stmts >= 1, "stats: {stats:?}");
    assert!(stats.eliminated_loops >= 2, "stats: {stats:?}");
    flowcode::ir::verify(&ir).expect("verify after optimize");

    let checked = flowcode::compiler::check_module(module, Vec::new()).expect("check");
    let compiled = flowcode::compiler::compile(&checked, flowcode::compiler::Backend::BytecodeV1)
        .expect("compile optimized");
    let mut vm_out = Vec::new();
    compiled.run(&mut vm_out).expect("run optimized");
    let mut interp_out = Vec::new();
    flowcode::runtime::run(
        &checked.loaded_project().module,
        std::io::Cursor::new(Vec::<u8>::new()),
        &mut interp_out,
    )
    .expect("run interpreter");
    assert_eq!(vm_out, interp_out);
}

#[test]
fn optimizer_preserves_overflow_and_division_by_zero_runtime_errors() {
    use flowcode::ir::{IrExpr, IrExprKind, IrStmt, IrType};
    use flowcode::parser::BinaryOperator;

    // Directly feed overflow and div-by-zero IR expressions to verify optimizer never folds them.
    let base_src = "use io\n\n@main\n    1 -> io.show\n";
    let base_mod = flowcode::parser::parse(base_src).expect("parse base");
    let mut overflow_ir = flowcode::ir::lower_module(&base_mod).expect("lower base");
    let span = overflow_ir.functions[0].span;
    let bin = |left, operator, right| IrExpr {
        ty: IrType::Int,
        span,
        kind: IrExprKind::Binary {
            left: Box::new(IrExpr {
                ty: IrType::Int,
                span,
                kind: IrExprKind::Int(left),
            }),
            operator,
            right: Box::new(IrExpr {
                ty: IrType::Int,
                span,
                kind: IrExprKind::Int(right),
            }),
        },
    };
    overflow_ir.functions[0].body = vec![
        IrStmt::Expr(bin(i64::MAX, BinaryOperator::Add, 1)),
        IrStmt::Expr(bin(10, BinaryOperator::Divide, 0)),
        IrStmt::Expr(bin(10, BinaryOperator::Remainder, 0)),
    ];
    let stats = flowcode::ir::optimize(&mut overflow_ir).expect("optimize");
    assert_eq!(stats.folded_constants, 0, "overflow/div0 must not fold");

    // Verify runtime behavior via VM for dynamic overflow and div0.
    let dyn_overflow =
        "use io\n\n@main\n    9223372036854775807 -> max_i\n    max_i + 1 -> io.show\n";
    let mod_ov = flowcode::parser::parse(dyn_overflow).expect("parse dyn overflow");
    let chk_ov = flowcode::compiler::check_module(mod_ov, Vec::new()).expect("check dyn overflow");
    let comp_ov = flowcode::compiler::compile(&chk_ov, flowcode::compiler::Backend::BytecodeV1)
        .expect("compile dyn overflow");
    let mut out = Vec::new();
    let err = comp_ov
        .run(&mut out)
        .expect_err("overflow must fail at runtime");
    assert!(err.message.contains("overflow"), "got: {}", err.message);

    let dyn_div = "use io\n\n@main\n    0 -> zero\n    10 / zero -> io.show\n";
    let mod_div = flowcode::parser::parse(dyn_div).expect("parse dyn div0");
    let chk_div = flowcode::compiler::check_module(mod_div, Vec::new()).expect("check dyn div0");
    let comp_div = flowcode::compiler::compile(&chk_div, flowcode::compiler::Backend::BytecodeV1)
        .expect("compile dyn div0");
    let mut div_out = Vec::new();
    let div_err = comp_div
        .run(&mut div_out)
        .expect_err("div0 must fail at runtime");
    assert!(div_err.message.contains("zero"), "got: {}", div_err.message);
}
