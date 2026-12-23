use flowcode::parser::{BinaryOperator, Expression, LoopKind, PipelineStage, Statement, parse};

#[test]
fn parses_functions_parameters_and_return_pipeline() {
    let module = parse("@add left:int right:int\n    left + right -> back\n").unwrap();
    assert_eq!(module.functions.len(), 1);
    let function = &module.functions[0];
    assert_eq!(function.name, "add");
    assert_eq!(function.parameters.len(), 2);
    assert_eq!(function.parameters[0].ty.name, "int");
    assert!(matches!(
        &function.body[0],
        Statement::Expression {
            expression: Expression::Pipeline { stages, .. },
            ..
        }
            if stages == &vec![PipelineStage::Return]
    ));
}

#[test]
fn parses_expression_precedence() {
    let module = parse("@main\n    1 + 2 * 3 -> result\n").unwrap();
    let Statement::Expression {
        expression: Expression::Pipeline { input, .. },
        ..
    } = &module.functions[0].body[0]
    else {
        panic!("expected expression pipeline");
    };
    let Expression::Binary {
        operator: BinaryOperator::Add,
        right,
        ..
    } = input.as_ref()
    else {
        panic!("addition should be the root operation");
    };
    assert!(matches!(
        right.as_ref(),
        Expression::Binary {
            operator: BinaryOperator::Multiply,
            ..
        }
    ));
}

#[test]
fn parses_operators_at_each_precedence_left_associatively() {
    let module = parse("@main\n    8 - 3 - 1 -> result\n").unwrap();
    let Statement::Expression {
        expression: Expression::Pipeline { input, .. },
        ..
    } = &module.functions[0].body[0]
    else {
        panic!("expected expression pipeline");
    };
    let Expression::Binary {
        left,
        operator: BinaryOperator::Subtract,
        right,
    } = input.as_ref()
    else {
        panic!("subtraction should be the root operation");
    };
    assert!(matches!(right.as_ref(), Expression::Integer(1)));
    assert!(matches!(
        left.as_ref(),
        Expression::Binary {
            left,
            operator: BinaryOperator::Subtract,
            right,
        } if matches!(left.as_ref(), Expression::Integer(8))
            && matches!(right.as_ref(), Expression::Integer(3))
    ));
}

#[test]
fn parses_yes_no_branches_and_nested_blocks() {
    let module = parse(
        "@main\n    7 >= 5\n        yes ->\n            1 -> answer\n        no ->\n            0 -> answer\n",
    )
    .unwrap();
    assert!(matches!(
        &module.functions[0].body[0],
        Statement::If { yes, no, .. } if yes.len() == 1 && no.len() == 1
    ));
}

#[test]
fn parses_count_condition_and_collection_loops() {
    let module = parse(
        "@main\n    loop 3\n        stop\n    loop true\n        next\n    [1, 2] -> loop item\n        item -> consume\n",
    )
    .unwrap();
    assert!(matches!(
        &module.functions[0].body[0],
        Statement::Loop {
            kind: LoopKind::Expression(Expression::Integer(3)),
            ..
        }
    ));
    assert!(matches!(
        &module.functions[0].body[1],
        Statement::Loop {
            kind: LoopKind::Expression(Expression::Boolean(true)),
            ..
        }
    ));
    assert!(matches!(
        &module.functions[0].body[2],
        Statement::Loop { kind: LoopKind::Each { item, .. }, .. } if item == "item"
    ));
}

#[test]
fn parses_imports_structs_and_generic_types() {
    let module =
        parse("use fs\n#User\n    name:string\n    scores:list<int>\n@main\n    1 -> value\n")
            .unwrap();
    assert_eq!(
        module.imports,
        vec![flowcode::parser::ImportDecl {
            module: "fs".into(),
            alias: None,
        }]
    );
    assert_eq!(module.structs[0].name, "User");
    assert_eq!(module.structs[0].fields[1].ty.name, "list");
    assert_eq!(module.structs[0].fields[1].ty.arguments[0].name, "int");
}

#[test]
fn parses_aliased_module_imports() {
    let module = parse("use helpers as h\n@main\n    1 -> h.twice -> value\n").unwrap();
    assert_eq!(
        module.imports,
        vec![flowcode::parser::ImportDecl {
            module: "helpers".into(),
            alias: Some("h".into()),
        }]
    );
}

#[test]
fn parses_pipeline_calls_bindings_fallback_and_constructors() {
    let module = parse(
        "@main\n    [1, 2] -> set values\n    values -> collections.at 0 | \"missing\" -> io.show\n    User \"Ayu\" 20 -> user\n",
    )
    .unwrap();
    assert!(matches!(
        &module.functions[0].body[0],
        Statement::Expression {
            expression: Expression::Pipeline { stages, .. },
            ..
        }
            if matches!(stages.as_slice(), [PipelineStage::Bind { mutable: true, .. }])
    ));
    assert!(matches!(
        &module.functions[0].body[1],
        Statement::Expression {
            expression: Expression::Pipeline { stages, .. },
            ..
        }
            if matches!(stages.as_slice(), [
                PipelineStage::Call { arguments, .. },
                PipelineStage::Fallback(Expression::String(_)),
                PipelineStage::Call { .. }
            ] if arguments == &vec![Expression::Integer(0)])
    ));
    assert!(matches!(
        &module.functions[0].body[2],
        Statement::Expression {
            expression: Expression::Pipeline { input, .. },
            ..
        }
            if matches!(input.as_ref(), Expression::Call { arguments, .. } if arguments.len() == 2)
    ));
}

#[test]
fn parses_consecutive_identifier_arguments_as_separate_values() {
    let module = parse(
        "@sum left:int right:int\n    left + right -> back\n@main\n    1 -> set first\n    2 -> set second\n    sum first second -> total\n",
    )
    .unwrap();
    assert!(matches!(
        &module.functions[1].body[2],
        Statement::Expression {
            expression: Expression::Pipeline { input, .. },
            ..
        }
            if matches!(
                input.as_ref(),
                Expression::Call { arguments, .. }
                    if matches!(
                        arguments.as_slice(),
                        [Expression::Name(first), Expression::Name(second)]
                            if first == "first" && second == "second"
                    )
            )
    ));
}

#[test]
fn parses_forward_declared_zero_argument_pipeline_calls() {
    let module = parse(
        "@main\n    \"input\" -> source\n    source -> load -> output\n@load\n    \"loaded\" -> back\n",
    )
    .unwrap();
    assert!(matches!(
        &module.functions[0].body[1],
        Statement::Expression {
            expression: Expression::Pipeline { stages, .. },
            ..
        }
            if matches!(stages.as_slice(), [
                PipelineStage::Call { callee: Expression::Name(name), arguments },
                PipelineStage::Bind { name: target, .. }
            ] if name == "load" && arguments.is_empty() && target == "output")
    ));
}

#[test]
fn parses_standalone_zero_argument_function_calls() {
    let module = parse(
        "use io\n@main\n    io.now -> timestamp\n    load -> loaded\n@load\n    \"ready\" -> back\n",
    )
    .unwrap();
    assert!(matches!(
        &module.functions[0].body[0],
        Statement::Expression {
            expression: Expression::Pipeline { input, .. },
            ..
        }
            if matches!(input.as_ref(), Expression::Call { callee, arguments }
                if matches!(callee.as_ref(), Expression::Field { name, .. } if name == "now")
                    && arguments.is_empty())
    ));
    assert!(matches!(
        &module.functions[0].body[1],
        Statement::Expression {
            expression: Expression::Pipeline { input, .. },
            ..
        }
            if matches!(input.as_ref(), Expression::Call { callee, arguments }
                if matches!(callee.as_ref(), Expression::Name(name) if name == "load")
                    && arguments.is_empty())
    ));
}

#[test]
fn parses_result_failure_handler_blocks() {
    let module = parse(
        "use fs\n@main\n    \"data.txt\" -> fs.read | fail error\n        error -> io.show\n        \"\" -> back\n",
    )
    .unwrap();
    assert!(matches!(
        &module.functions[0].body[0],
        Statement::Expression {
            expression: Expression::Pipeline { stages, .. },
            ..
        }
            if matches!(stages.as_slice(), [
                PipelineStage::Call { .. },
                PipelineStage::Fail { error_name, body }
            ] if error_name == "error" && body.len() == 2)
    ));
}

#[test]
fn rejects_malformed_declarations_branches_and_expressions() {
    for (source, expected) in [
        ("@main\n", "indented function body"),
        ("use fs\n@main\n    1 -> x\nuse io\n", "imports must appear"),
        (
            "@main\n    true\n        no ->\n            1 -> value\n",
            "must come before",
        ),
        (
            "@main\n    true\n        no ->\n            0 -> value\n        yes ->\n            1 -> value\n",
            "must come before",
        ),
        (
            "@main\n    [1, 2 -> x\n",
            "collection literal values cannot contain pipelines",
        ),
        ("@main\n    1 ->\n", "expected an expression"),
        (
            "@main\n    [\"a\": 1, \"a\": 2] -> x\n",
            "duplicate map key",
        ),
        (
            "use io\nuse io\n@main\n    1 -> value\n",
            "duplicate module import",
        ),
        (
            "use io as output\nuse fs as output\n@main\n    1 -> value\n",
            "duplicate module import alias",
        ),
    ] {
        let error = parse(source).expect_err(source);
        assert!(
            error.message.contains(expected),
            "expected {expected:?} in {:?}",
            error.message
        );
    }
}

#[test]
fn rejects_undeclared_constant_global_and_pattern_syntax() {
    for source in [
        "const ANSWER:int\n    42 -> value\n",
        "global state:int\n",
        "match value\n    case 1 ->\n        1 -> result\n",
    ] {
        assert!(
            parse(source).is_err(),
            "deferred syntax must not be accepted accidentally: {source}"
        );
    }
}

#[test]
fn rejects_user_type_and_module_forms_without_v1_contracts() {
    for source in [
        "enum Color\n    Red\n",
        "impl Point\n    @show\n        1 -> back\n",
        "trait Display\n    @show value:string\n        value -> back\n",
        "type UserId = int\n",
        "@identity<T> value:T\n    value -> back\n",
        "module graphics\n",
    ] {
        assert!(
            parse(source).is_err(),
            "deferred type/module syntax must not be accepted accidentally: {source}"
        );
    }
}

#[test]
fn rejects_closure_unsafe_async_ffi_and_dynamic_dispatch_forms() {
    for source in [
        "@main\n    |value| value -> function\n",
        "@main\n    match value\n        case &item ->\n            item -> result\n",
        "unsafe { 1 } -> value\n",
        "async @run\n    1 -> back\n",
        "extern \"C\"\n    @puts value:string -> int\n",
        "dyn Display\n",
    ] {
        assert!(
            parse(source).is_err(),
            "deferred runtime/type-system syntax must not be accepted accidentally: {source}"
        );
    }
}

#[test]
fn rejects_compile_time_and_reference_syntax_without_v1_contracts() {
    for source in [
        "@main\n    &value -> reference\n",
        "@main\n    &mut value -> reference\n",
        "@main\n    1 matches 1 -> result\n",
    ] {
        assert!(
            parse(source).is_err(),
            "deferred compile-time/reference syntax must not be accepted accidentally: {source}"
        );
    }
}
