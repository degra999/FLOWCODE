use flowcode::checker::{check, check_with_warnings};
use flowcode::parser::parse;

fn check_source(source: &str) -> Result<(), String> {
    let module = parse(source).map_err(|error| error.to_string())?;
    check(&module).map_err(|error| error.to_string())
}

#[test]
fn infers_forward_function_returns_and_checks_calls() {
    let source = "use io\n@main\n    \"ready\" -> later -> io.show\n@later value:string\n    value -> back\n";
    assert_eq!(check_source(source), Ok(()));
}

#[test]
fn infers_chained_forward_returns_across_multiple_functions() {
    let source = "@first value:string\n    value -> second -> back\n@second value:string\n    value -> third -> back\n@third value:string\n    value -> back\n@main\n    \"ready\" -> first -> io.show\n";
    assert_eq!(check_source(&format!("use io\n{source}")), Ok(()));
}

#[test]
fn infers_empty_collection_elements_from_function_parameters() {
    let source = "use io\n@consume values:list<int>\n    values -> back\n@main\n    [] -> consume -> io.show\n";
    assert_eq!(check_source(source), Ok(()));
}

#[test]
fn counts_empty_collections_without_inventing_an_element_type() {
    let source = "use collections\nuse io\n@main\n    [] -> collections.count -> io.show\n    collections.map_new -> collections.count -> io.show\n";
    assert_eq!(check_source(source), Ok(()));
}

#[test]
fn infers_nested_empty_collection_elements_from_sibling_values() {
    let source =
        "@main\n    [[], [1]] -> values\n    [\"empty\": [], \"numbers\": [1]] -> lookup\n";
    assert_eq!(check_source(source), Ok(()));
}

#[test]
fn rejects_inconsistent_nested_collection_element_types() {
    let source = "@main\n    [[1], [\"text\"]] -> values\n";
    assert!(
        check_source(source)
            .unwrap_err()
            .contains("type mismatch: expected int, found string")
    );
}

#[test]
fn checks_mutability_and_operator_types() {
    for (source, message) in [
        (
            "@main\n    1 -> value\n    2 -> value\n",
            "cannot reassign immutable variable",
        ),
        (
            "@main\n    \"text\" + 1 -> value\n",
            "arithmetic requires numeric operands",
        ),
        (
            "@main\n    1\n        yes ->\n            2 -> value\n",
            "expected bool, found int",
        ),
    ] {
        assert!(
            check_source(source).unwrap_err().contains(message),
            "source should fail with {message:?}"
        );
    }
}

#[test]
fn checks_value_copy_example_and_rejects_mismatched_copied_arguments() {
    let example = include_str!("../examples/phase2/28-value-copy.flow");
    assert_eq!(check_source(example), Ok(()));

    let mismatched = "@consume values:list<int>\n    values -> back\n@main\n    \"not a list\" -> consume -> result\n";
    assert!(
        check_source(mismatched)
            .unwrap_err()
            .contains("type mismatch: expected list<int>, found string")
    );
}

#[test]
fn restricts_ordering_to_supported_types_and_requires_matching_equality_types() {
    let supported_ordering = "use collections\n#Point\n    x:int\n    label:string\n@main\n    Point 1 \"a\" < Point 2 \"b\" -> result\n    [Point 2 \"b\", Point 1 \"a\"] -> collections.sort -> ordered\n";
    assert_eq!(check_source(supported_ordering), Ok(()));

    let unsupported_ordering =
        "#Flag\n    value:bool\n@main\n    Flag true < Flag false -> result\n";
    assert!(
        check_source(unsupported_ordering)
            .unwrap_err()
            .contains("ordering comparison does not support #Flag")
    );

    let mismatched_equality = "@main\n    1 == \"1\" -> result\n";
    assert!(
        check_source(mismatched_equality)
            .unwrap_err()
            .contains("type mismatch: expected int, found string")
    );
}

#[test]
fn debug_format_accepts_any_single_value_and_checks_arity() {
    assert_eq!(
        check_source("use debug\n@main\n    [1, 2] -> debug.format -> value\n"),
        Ok(())
    );
    assert!(
        check_source("use debug\n@main\n    debug.format -> value\n")
            .unwrap_err()
            .contains("expected 1 argument(s), found 0")
    );
}

#[test]
fn debug_assert_requires_one_boolean_argument() {
    assert_eq!(
        check_source("use debug\n@main\n    true -> debug.assert\n"),
        Ok(())
    );
    let invalid_type = check_source("use debug\n@main\n    1 -> debug.assert\n").unwrap_err();
    assert!(
        invalid_type.contains("type mismatch: expected bool, found int"),
        "{invalid_type}"
    );
    let invalid_arity =
        check_source("use debug\n@main\n    true -> debug.assert false\n").unwrap_err();
    assert!(
        invalid_arity.contains("expected 1 argument(s), found 2"),
        "{invalid_arity}"
    );
    let module = parse("use debug\n@main\n    true -> debug.assert\n").unwrap();
    assert!(check_with_warnings(&module).unwrap().is_empty());
}

#[test]
fn debug_fail_requires_one_string_argument_without_unused_result_warning() {
    assert_eq!(
        check_source("use debug\n@main\n    \"not ready\" -> debug.fail\n"),
        Ok(())
    );
    let invalid_type = check_source("use debug\n@main\n    42 -> debug.fail\n").unwrap_err();
    assert!(
        invalid_type.contains("type mismatch: expected string, found int"),
        "{invalid_type}"
    );
    let invalid_arity =
        check_source("use debug\n@main\n    \"first\" -> debug.fail \"second\"\n").unwrap_err();
    assert!(
        invalid_arity.contains("expected 1 argument, found 2"),
        "{invalid_arity}"
    );
    let module = parse("use debug\n@main\n    \"stop\" -> debug.fail\n").unwrap();
    assert!(check_with_warnings(&module).unwrap().is_empty());
}

#[test]
fn debug_runtime_markers_are_zero_argument_unit_calls() {
    for (name, invalid_argument) in [
        ("todo", "debug.todo \"message\""),
        ("unimplemented", "debug.unimplemented \"message\""),
        ("unreachable", "debug.unreachable \"message\""),
    ] {
        let valid = format!("use debug\n@main\n    debug.{name}\n");
        assert_eq!(check_source(&valid), Ok(()), "{name}");
        let invalid = format!("use debug\n@main\n    {invalid_argument}\n");
        assert!(
            check_source(&invalid)
                .unwrap_err()
                .contains("expected 0 argument(s), found 1"),
            "{name}"
        );
        let module = parse(&valid).unwrap();
        assert!(check_with_warnings(&module).unwrap().is_empty(), "{name}");
    }
}

#[test]
fn checks_owned_list_slice_algorithm_signatures() {
    assert_eq!(
        check_source(
            "use collections\n@main\n    [1, 2, 3] -> collections.chunks 2 -> chunks\n    [1, 2, 3] -> collections.windows 2 -> windows\n    [1, 2, 3] -> collections.split_at 1 -> split\n    [1, 2, 3] -> collections.binary_search 2 -> index\n    [1, 2, 3] -> collections.copy -> copy\n    [1, 2, 3] -> collections.fill 0 -> filled\n"
        ),
        Ok(())
    );
    for (source, message) in [
        (
            "use collections\n@main\n    [1, 2] -> collections.chunks \"2\" -> result\n",
            "type mismatch: expected int, found string",
        ),
        (
            "use collections\n@main\n    [1, 2] -> collections.binary_search \"1\" -> result\n",
            "type mismatch: expected int, found string",
        ),
        (
            "use collections\n@main\n    [1, 2] -> collections.fill \"x\" -> result\n",
            "type mismatch: expected int, found string",
        ),
        (
            "use collections\n@main\n    1 -> collections.copy -> result\n",
            "collections.copy expects list<T>",
        ),
    ] {
        assert!(
            check_source(source).unwrap_err().contains(message),
            "source should fail with {message:?}"
        );
    }
}

#[test]
fn rejects_constant_integer_overflow_and_division_by_zero() {
    for (source, message) in [
        (
            "@main\n    9223372036854775807 + 1 -> value\n",
            "integer overflow in constant expression",
        ),
        (
            "@main\n    1 / 0 -> value\n",
            "integer division by zero in constant expression",
        ),
        (
            "@main\n    1 % 0 -> value\n",
            "integer division by zero in constant expression",
        ),
    ] {
        assert!(
            check_source(source).unwrap_err().contains(message),
            "source should fail with {message:?}"
        );
    }
}

#[test]
fn checks_numeric_math_function_signatures() {
    assert_eq!(
        check_source("use math\n@main\n    2 -> math.pow 3 | 0 -> result\n"),
        Ok(())
    );
    assert_eq!(
        check_source("use math\n@main\n    2.0 -> math.pow 3.0 -> result\n"),
        Ok(())
    );
    for (source, message) in [
        (
            "use math\n@main\n    2 -> math.pow 3.0 -> result\n",
            "type mismatch: expected int, found float",
        ),
        (
            "use math\n@main\n    2 -> math.sqrt -> result\n",
            "type mismatch: expected float, found int",
        ),
        (
            "use math\n@main\n    2 -> math.clamp 0 3.0 -> result\n",
            "type mismatch: expected int, found float",
        ),
        (
            "use math\n@main\n    true -> math.is_nan -> result\n",
            "type mismatch: expected float, found bool",
        ),
    ] {
        assert!(
            check_source(source).unwrap_err().contains(message),
            "source should fail with {message:?}"
        );
    }
}

#[test]
fn checks_integer_overflow_function_signatures() {
    assert_eq!(
        check_source(
            "use math\n@main\n    1 -> math.checked_add 2 | 0 -> value\n    1 -> math.saturating_div 0 | 0 -> quotient\n"
        ),
        Ok(())
    );
    for (source, message) in [
        (
            "use math\n@main\n    1.0 -> math.checked_add 2.0 | 0 -> value\n",
            "type mismatch: expected int, found float",
        ),
        (
            "use math\n@main\n    1 -> math.wrapping_mul 2.0 -> value\n",
            "type mismatch: expected int, found float",
        ),
        (
            "use math\n@main\n    1 -> math.checked_add | 0 -> value\n",
            "expected 2 argument(s), found 1",
        ),
    ] {
        assert!(
            check_source(source).unwrap_err().contains(message),
            "source should fail with {message:?}"
        );
    }
}

#[test]
fn checks_character_function_signatures() {
    assert_eq!(
        check_source("use char\n@main\n    \"A\" -> char.is_alphabetic -> value\n"),
        Ok(())
    );
    assert_eq!(
        check_source("use char\n@main\n    \"8\" -> char.digit_value | 0 -> value\n"),
        Ok(())
    );
    for (source, message) in [
        (
            "use char\n@main\n    8 -> char.is_numeric -> value\n",
            "type mismatch: expected string, found int",
        ),
        (
            "use char\n@main\n    true -> char.digit_value -> value\n",
            "type mismatch: expected string, found bool",
        ),
    ] {
        assert!(
            check_source(source).unwrap_err().contains(message),
            "source should fail with {message:?}"
        );
    }
}

#[test]
fn checks_collections_results_and_module_imports() {
    for (source, message) in [
        (
            "use io\n@main\n    [1, \"two\"] -> values\n",
            "type mismatch",
        ),
        (
            "use io\n@main\n    \"text\" -> io.trim\n",
            "unknown standard function `io.trim`",
        ),
        (
            "@main\n    \"hello\" -> io.show\n",
            "must be imported with `use io`",
        ),
        (
            "use fs\nuse io\n@main\n    \"data.txt\" -> fs.read -> io.show\n",
            "does not implement Display",
        ),
    ] {
        assert!(
            check_source(source).unwrap_err().contains(message),
            "source should fail with {message:?}"
        );
    }
}

#[test]
fn rejects_pairwise_collection_apis_until_tuple_types_exist() {
    for source in [
        "use collections\n@main\n    [1, 2] -> collections.enumerate -> indexed\n",
        "use collections\n@main\n    [1] -> left\n    [2] -> collections.zip left -> pairs\n",
    ] {
        assert!(
            check_source(source)
                .unwrap_err()
                .contains("unknown standard function"),
            "unsupported pairwise collection API should be rejected: {source}"
        );
    }
}

#[test]
fn rejects_unimplemented_format_and_iterator_apis() {
    for source in [
        "use io\n@main\n    \"value\" -> io.format -> formatted\n",
        "use collections\n@main\n    [1, 2] -> collections.peek -> item\n",
        "use collections\n@main\n    [1, 2] -> collections.collect -> items\n",
    ] {
        assert!(
            check_source(source)
                .unwrap_err()
                .contains("unknown standard function"),
            "unsupported formatting/iterator API should fail clearly: {source}"
        );
    }
}

#[test]
fn allows_result_fallback_when_types_match() {
    let source = "use fs\nuse io\n@main\n    \"data.txt\" -> fs.read | \"missing\" -> io.show\n";
    assert_eq!(check_source(source), Ok(()));
}

#[test]
fn checks_option_and_result_fallback_types() {
    let source = "use collections\nuse math\n@main\n    [1, 2] -> collections.find 2 | 99 -> found\n    5 -> math.clamp 0 10 | 99 -> valid\n    10 -> math.clamp 5 0 | 99 -> invalid\n";
    assert_eq!(check_source(source), Ok(()));

    let invalid_option =
        "use collections\n@main\n    [1] -> collections.find 1 | \"missing\" -> invalid\n";
    assert!(
        check_source(invalid_option)
            .unwrap_err()
            .contains("type mismatch: expected int, found string")
    );

    let invalid_result = "use math\n@main\n    5 -> math.clamp 0 10 | \"invalid\" -> invalid\n";
    assert!(
        check_source(invalid_result)
            .unwrap_err()
            .contains("type mismatch: expected int, found string")
    );
}

#[test]
fn checks_option_and_result_function_fallbacks() {
    let source = "use collections\nuse math\n@recover label:string\n    99 -> back\n@main\n    [1, 2] -> collections.find 2 | call recover \"option\" -> found\n    5 -> math.clamp 0 10 | call recover \"result\" -> valid\n";
    assert_eq!(check_source(source), Ok(()));

    let mismatched_return = "use collections\n@recover\n    \"missing\" -> back\n@main\n    [1] -> collections.find 2 | call recover -> invalid\n";
    assert!(
        check_source(mismatched_return)
            .unwrap_err()
            .contains("type mismatch: expected int, found string")
    );

    let invalid_arguments = "use collections\n@recover value:int\n    value -> back\n@main\n    [1] -> collections.find 2 | call recover \"wrong type\" -> invalid\n";
    assert!(
        check_source(invalid_arguments)
            .unwrap_err()
            .contains("type mismatch: expected int, found string")
    );
}

#[test]
fn checks_option_result_combinators_and_propagation() {
    let source = "use collections\nuse math\nuse option\nuse result\n@double n:int\n    n * 2 -> back\n@next_option n:int\n    [3] -> collections.find n -> back\n@clamp n:int\n    n -> math.clamp 0 10 -> back\n@error_message error:#RangeError\n    error.message -> back\n@find_or_second values:list<int>\n    values -> collections.find 1 | propagate\n    values -> collections.find 2 -> back\n@main\n    [2] -> collections.find 2 | map call double -> mapped\n    [2] -> collections.find 2 | and_then call next_option -> chained\n    5 -> math.clamp 0 10 | map call double -> mapped_result\n    5 -> math.clamp 0 10 | and_then call clamp -> chained_result\n    10 -> math.clamp 5 0 | map_err call error_message -> mapped_error\n    [1, 2] -> find_or_second -> found\n";
    assert_eq!(check_source(source), Ok(()));

    let mismatched_map = "use collections\n@to_text value:string\n    value -> back\n@main\n    [1] -> collections.find 1 | map call to_text -> invalid\n";
    assert!(
        check_source(mismatched_map)
            .unwrap_err()
            .contains("type mismatch: expected string, found int")
    );

    let invalid_and_then = "use collections\n@to_int n:int\n    n -> back\n@main\n    [1] -> collections.find 1 | and_then call to_int -> invalid\n";
    assert!(
        check_source(invalid_and_then)
            .unwrap_err()
            .contains("option.and_then callback must return Option<T>")
    );

    let invalid_result_error = "use fs\nuse math\n@read_file path:string\n    path -> fs.read -> back\n@main\n    1 -> math.clamp 0 2 | and_then call read_file -> invalid\n";
    assert!(
        check_source(invalid_result_error)
            .unwrap_err()
            .contains("type mismatch")
    );

    let invalid_propagation = "use option\n@main\n    1 | propagate -> invalid\n";
    assert!(
        check_source(invalid_propagation)
            .unwrap_err()
            .contains("`propagate` cannot be used in `main`")
    );
}

#[test]
fn checks_default_status_conversion_and_byte_read_apis() {
    let source = "use collections\nuse fs\nuse math\nuse option\nuse result\n@main\n    [1] -> collections.find 2 -> option.unwrap_or_default_int -> value\n    [true] -> collections.find false -> option.unwrap_or_default_bool -> flag\n    \"file.bin\" -> fs.read_bytes | [0] -> bytes\n    bytes -> collections.count -> length\n    [1] -> collections.find 1 -> option.is_some -> present\n    1 -> math.clamp 0 2 -> result.to_option | 0 -> found\n    [1] -> collections.find 2 -> option.ok_or \"missing\" | 0 -> checked\n";
    assert_eq!(check_source(source), Ok(()));

    let invalid_default = "use collections\nuse option\n@main\n    [\"x\"] -> collections.find \"y\" -> option.unwrap_or_default_int -> invalid\n";
    assert!(
        check_source(invalid_default)
            .unwrap_err()
            .contains("option.unwrap_or_default_int expects the matching typed wrapper")
    );
}

#[test]
fn checks_numeric_conversion_signatures_and_rejects_wrong_input_types() {
    let source = "use convert\nuse io\nuse result\n@main\n    42 -> convert.int_to_float -> float_value\n    float_value -> io.show\n    2.75 -> convert.float_to_int -> integer_result\n    integer_result -> result.unwrap -> io.show\n";
    assert_eq!(check_source(source), Ok(()));

    let wrong_float_input = "use convert\n@main\n    42 -> convert.float_to_int -> invalid\n";
    assert!(
        check_source(wrong_float_input)
            .unwrap_err()
            .contains("type mismatch: expected float, found int")
    );

    let wrong_integer_input = "use convert\n@main\n    2.5 -> convert.int_to_float -> invalid\n";
    assert!(
        check_source(wrong_integer_input)
            .unwrap_err()
            .contains("type mismatch: expected int, found float")
    );
}

#[test]
fn checks_expanded_filesystem_signatures_and_metadata_fields() {
    let source = "use fs\nuse result\n@main\n    \"input.txt\" -> fs.copy \"copy.txt\" -> copied\n    \"copy.txt\" -> fs.rename \"renamed.txt\" -> renamed\n    \"nested/dir\" -> fs.create_dir_all -> created\n    \"nested\" -> fs.read_dir -> entries\n    \"renamed.txt\" -> fs.metadata -> result.unwrap -> metadata\n    metadata.is_file -> is_file\n    metadata.is_dir -> is_dir\n    metadata.is_readonly -> is_readonly\n    metadata.size_bytes -> size\n    metadata.modified_ms -> modified\n    \"nested\" -> fs.remove_dir_all -> removed\n";
    assert_eq!(check_source(source), Ok(()));

    let invalid_field = "use fs\nuse result\n@main\n    \"input.txt\" -> fs.metadata -> result.unwrap -> metadata\n    metadata.unknown -> invalid\n";
    assert!(
        check_source(invalid_field)
            .unwrap_err()
            .contains("FileMetadata has no field `unknown`")
    );

    let invalid_argument = "use fs\n@main\n    1 -> fs.read_dir -> invalid\n";
    assert!(
        check_source(invalid_argument)
            .unwrap_err()
            .contains("type mismatch: expected string, found int")
    );
}

#[test]
fn checks_filesystem_kind_path_and_io_apis() {
    let source = "use fs\nuse io\nuse option\n@main\n    \"dir/file.txt\" -> fs.join \"base\" -> joined\n    \"dir/file.txt\" -> fs.parent -> option.unwrap_or_default_string -> parent\n    \"dir/file.txt\" -> fs.file_name -> option.unwrap_or_default_string -> file\n    \"dir/file.txt\" -> fs.extension -> option.unwrap_or_default_string -> extension\n    \"dir/file.txt\" -> fs.is_file -> checked_file\n    \"dir\" -> fs.is_dir -> checked_dir\n    io.flush\n";
    assert_eq!(check_source(source), Ok(()));

    let invalid_kind = "use fs\n@main\n    1 -> fs.is_file -> invalid\n";
    assert!(
        check_source(invalid_kind)
            .unwrap_err()
            .contains("type mismatch: expected string, found int")
    );
    let invalid_flush = check_source("use io\n@main\n    io.flush 1\n").unwrap_err();
    assert!(
        invalid_flush.contains("expected 0 argument(s), found 1"),
        "{invalid_flush}"
    );
    assert_eq!(
        check_source("use io\n@main\n    \"raw\" -> io.write\n"),
        Ok(())
    );
    let invalid_write = check_source("use io\n@main\n    42 -> io.write\n").unwrap_err();
    assert!(
        invalid_write.contains("type mismatch: expected string, found int"),
        "{invalid_write}"
    );
    let invalid_write_arity =
        check_source("use io\n@main\n    \"a\" -> io.write \"b\"\n").unwrap_err();
    assert!(
        invalid_write_arity.contains("expected 1 argument, found 2"),
        "{invalid_write_arity}"
    );
    assert_eq!(
        check_source("use io\n@main\n    \"problem\" -> io.show_error\n"),
        Ok(())
    );
    let invalid_error_output =
        check_source("use io\n@main\n    42 -> io.show_error\n").unwrap_err();
    assert!(
        invalid_error_output.contains("type mismatch: expected string, found int"),
        "{invalid_error_output}"
    );
}

#[test]
fn checks_text_mutation_and_search_signatures() {
    assert_eq!(
        check_source(
            "use text\n@main\n    \"é\" -> text.append \"!\" -> appended\n    appended -> text.insert 1 \"x\" | \"\" -> inserted\n    inserted -> text.remove 1 | \"\" -> removed\n    removed -> text.find \"x\" | 0 -> index\n    removed -> text.is_empty -> empty\n    removed -> text.bytes -> byte_values\n"
        ),
        Ok(())
    );
    for (source, message) in [
        (
            "use text\n@main\n    \"text\" -> text.insert \"1\" \"x\" | \"\" -> value\n",
            "type mismatch: expected int, found string",
        ),
        (
            "use text\n@main\n    \"text\" -> text.contains 1 -> value\n",
            "type mismatch: expected string, found int",
        ),
        (
            "use text\n@main\n    \"text\" -> text.find | 0 -> value\n",
            "expected 2 argument(s), found 1",
        ),
        (
            "use text\n@main\n    42 -> text.bytes -> value\n",
            "type mismatch: expected string, found int",
        ),
    ] {
        assert!(
            check_source(source).unwrap_err().contains(message),
            "source should fail with {message:?}"
        );
    }
}

#[test]
fn checks_list_editing_and_query_signatures() {
    assert_eq!(
        check_source(
            "use collections\n@main\n    [1, 2] -> collections.insert 1 3 | [0] -> inserted\n    inserted -> collections.swap_remove 0 | [0] -> swapped\n    swapped -> collections.contains 3 -> found\n    swapped -> collections.last | 0 -> last\n    swapped -> collections.remove_last -> shortened\n    shortened -> collections.reverse -> reversed\n    reversed -> collections.dedup -> unique\n    unique -> collections.extend [4, 5] -> extended\n    extended -> collections.clear -> cleared\n"
        ),
        Ok(())
    );
    for (source, message) in [
        (
            "use collections\n@main\n    [1] -> collections.insert 0 \"text\" | [] -> values\n",
            "type mismatch: expected int, found string",
        ),
        (
            "use collections\n@main\n    [1] -> collections.swap_remove \"0\" | [] -> values\n",
            "type mismatch: expected int, found string",
        ),
        (
            "use collections\n@main\n    [1] -> collections.contains \"1\" -> found\n",
            "type mismatch: expected int, found string",
        ),
        (
            "use collections\n@main\n    [1] -> collections.extend [\"text\"] -> values\n",
            "type mismatch: expected int, found string",
        ),
        (
            "use collections\n@main\n    1 -> collections.clear -> values\n",
            "collections.clear expects list, set, priority queue, or map",
        ),
        (
            "use collections\n@main\n    \"text\" -> collections.reverse -> values\n",
            "collections.reverse expects list<T>",
        ),
    ] {
        assert!(
            check_source(source).unwrap_err().contains(message),
            "source should fail with {message:?}"
        );
    }
}

#[test]
fn checks_list_take_and_skip_signatures() {
    let source = "use collections\n@main\n    [1, 2, 3] -> collections.take 2 | [0] -> first_two\n    first_two -> collections.skip 1 | [0] -> after_first\n";
    assert_eq!(check_source(source), Ok(()));

    for (source, message) in [
        (
            "use collections\n@main\n    [1, 2] -> collections.take \"1\" | [0] -> values\n",
            "type mismatch: expected int, found string",
        ),
        (
            "use collections\n@main\n    1 -> collections.skip 1 | [0] -> values\n",
            "collections.skip expects list<T> and int",
        ),
    ] {
        assert!(
            check_source(source).unwrap_err().contains(message),
            "source should fail with {message:?}"
        );
    }
}

#[test]
fn checks_numeric_list_reductions_and_overflow_result_types() {
    let source = "use collections\n@main\n    [1, 2, 3] -> collections.sum | 0 -> total\n    [2, 3, 4] -> collections.product | 0 -> product\n";
    assert_eq!(check_source(source), Ok(()));

    for (source, message) in [
        (
            "use collections\n@main\n    [1.0, 2.0] -> collections.sum | 0.0 -> total\n",
            "collections.sum expects list<int>",
        ),
        (
            "use collections\n@main\n    [true, false] -> collections.product | 0 -> product\n",
            "collections.product expects list<int>",
        ),
        (
            "use collections\n@main\n    1 -> collections.sum | 0 -> total\n",
            "collections.sum expects list<int>",
        ),
    ] {
        assert!(
            check_source(source).unwrap_err().contains(message),
            "source should fail with {message:?}"
        );
    }
}

#[test]
fn checks_minimum_and_maximum_list_signatures() {
    let source = "use collections\n@main\n    [3, 1, 2] -> collections.min | 0 -> minimum\n    [3, 1, 2] -> collections.max | 0 -> maximum\n    [\"pear\", \"apple\"] -> collections.min | \"\" -> first\n";
    assert_eq!(check_source(source), Ok(()));

    for (source, message) in [
        (
            "use collections\n@main\n    [1.0, 2.0] -> collections.min | 0.0 -> minimum\n",
            "collections.min expects list<int> or list<string>",
        ),
        (
            "use collections\n@main\n    [true, false] -> collections.max | false -> maximum\n",
            "collections.max expects list<int> or list<string>",
        ),
        (
            "use collections\n@main\n    1 -> collections.min | 0 -> minimum\n",
            "collections.min expects list<int> or list<string>",
        ),
    ] {
        assert!(
            check_source(source).unwrap_err().contains(message),
            "source should fail with {message:?}"
        );
    }
}

#[test]
fn checks_value_search_and_index_signatures() {
    let source = "use collections\n@main\n    [4, 7, 7, 9] -> collections.find 7 | 0 -> found\n    [4, 7, 7, 9] -> collections.index_of 7 | 99 -> position\n";
    assert_eq!(check_source(source), Ok(()));

    for (source, message) in [
        (
            "use collections\n@main\n    [1, 2] -> collections.find \"1\" | 0 -> found\n",
            "type mismatch: expected int, found string",
        ),
        (
            "use collections\n@main\n    1 -> collections.index_of 1 | 99 -> position\n",
            "collections.index_of expects list<T> and T",
        ),
    ] {
        assert!(
            check_source(source).unwrap_err().contains(message),
            "source should fail with {message:?}"
        );
    }
}

#[test]
fn checks_any_all_boolean_list_signatures() {
    let source = "use collections\n@main\n    [false, true] -> collections.any -> has_true\n    [true, true] -> collections.all -> all_true\n    collections.list_new -> collections.add false -> seeded\n    seeded -> collections.clear -> empty\n    empty -> collections.any -> empty_any\n    empty -> collections.all -> empty_all\n";
    assert_eq!(check_source(source), Ok(()));

    for (source, message) in [
        (
            "use collections\n@main\n    [1, 2] -> collections.any -> found\n",
            "collections.any expects list<bool>",
        ),
        (
            "use collections\n@main\n    true -> collections.all -> result\n",
            "collections.all expects list<bool>",
        ),
    ] {
        assert!(
            check_source(source).unwrap_err().contains(message),
            "source should fail with {message:?}"
        );
    }
}

#[test]
fn checks_filter_callbacks_and_list_types() {
    let source = "use collections\n@is_even value:int\n    value % 2 == 0 -> back\n@above value:int minimum:int\n    value > minimum -> back\n@main\n    [1, 2, 3, 4] | filter call is_even -> evens\n    evens | filter call above 2 -> selected\n";
    assert_eq!(check_source(source), Ok(()));

    for (source, message) in [
        (
            "use collections\n@keep value:int\n    value > 0 -> back\n@main\n    1 | filter call keep -> invalid\n",
            "filter callback requires list<T>",
        ),
        (
            "use collections\n@not_predicate value:int\n    value -> back\n@main\n    [1, 2] | filter call not_predicate -> invalid\n",
            "type mismatch: expected bool, found int",
        ),
        (
            "use collections\n@keep value:int threshold:int\n    value > threshold -> back\n@main\n    [1, 2] | filter call keep \"x\" -> invalid\n",
            "type mismatch: expected int, found string",
        ),
    ] {
        let error = check_source(source).unwrap_err();
        assert!(
            error.contains(message),
            "source should fail with {message:?}; received {error:?}"
        );
    }
}

#[test]
fn checks_for_each_callbacks_require_list_and_unit_actions() {
    let source = "use io\n@announce value:int label:string\n    \"$label$value\" -> io.show\n@main\n    [1, 2] | for_each call announce \"item=\"\n";
    assert_eq!(check_source(source), Ok(()));
    let variable_argument = parse(
        "use io\n@announce value:int label:string\n    \"$label$value\" -> io.show\n@main\n    \"item=\" -> label\n    [1, 2] | for_each call announce label\n",
    )
    .unwrap();
    assert!(check_with_warnings(&variable_argument).unwrap().is_empty());

    for (source, message) in [
        (
            "use io\n@announce value:int\n    value -> io.show\n@main\n    1 | for_each call announce\n",
            "for_each callback requires list<T>",
        ),
        (
            "@not_unit value:int\n    value -> back\n@main\n    [1, 2] | for_each call not_unit\n",
            "type mismatch: expected unit, found int",
        ),
        (
            "use io\n@announce value:int label:int\n    value -> io.show\n@main\n    [1, 2] | for_each call announce \"item=\"\n",
            "type mismatch: expected int, found string",
        ),
    ] {
        let error = check_source(source).unwrap_err();
        assert!(
            error.contains(message),
            "source should fail with {message:?}; received {error:?}"
        );
    }
}

#[test]
fn checks_fold_callbacks_and_accumulator_types() {
    let source = "use io\n@add total:int value:int\n    total + value -> back\n@main\n    [1, 2, 3] | fold call add 0 -> total\n    total -> io.show\n    [] | fold call add 10 -> empty\n";
    assert_eq!(check_source(source), Ok(()));
    let variable_argument = parse(
        "use io\n@combine total:int value:int factor:int\n    total + value * factor -> back\n@main\n    2 -> factor\n    [1, 2] | fold call combine 10 factor -> total\n    total -> io.show\n",
    )
    .unwrap();
    assert!(check_with_warnings(&variable_argument).unwrap().is_empty());

    for (source, message) in [
        (
            "@add total:int value:int\n    total + value -> back\n@main\n    1 | fold call add 0 -> total\n",
            "fold callback requires list<T>",
        ),
        (
            "@add total:int value:int\n    total + value -> back\n@main\n    [1, 2] | fold call add \"seed\" -> total\n",
            "type mismatch: expected int, found string",
        ),
        (
            "@wrong total:int value:int\n    \"$total$value\" -> back\n@main\n    [1, 2] | fold call wrong 0 -> total\n",
            "type mismatch: expected int, found string",
        ),
        (
            "@add total:int value:int\n    total + value -> back\n@main\n    [1, 2] | fold call add -> total\n",
            "expected an initial accumulator after the reducer",
        ),
    ] {
        let error = check_source(source).unwrap_err();
        assert!(
            error.contains(message),
            "source should fail with {message:?}; received {error:?}"
        );
    }
}

#[test]
fn checks_list_map_callbacks_and_result_types() {
    let source = "use collections\n@scale value:int factor:int\n    value * factor -> back\n@main\n    [1, 2, 3] | map call scale 2 -> scaled\n    scaled | map call scale 3 -> scaled_again\n";
    assert_eq!(check_source(source), Ok(()));

    for (source, message) in [
        (
            "use collections\n@identity value:int\n    value -> back\n@main\n    1 | map call identity -> invalid\n",
            "map callback requires list, Option, or Result",
        ),
        (
            "use collections\n@scale value:int factor:int\n    value * factor -> back\n@main\n    [1, 2] | map call scale \"x\" -> invalid\n",
            "type mismatch: expected int, found string",
        ),
    ] {
        assert!(
            check_source(source).unwrap_err().contains(message),
            "source should fail with {message:?}"
        );
    }
}

#[test]
fn checks_flatten_nested_list_types() {
    let source = "use collections\n@empty values:list<int>\n    values -> back\n@main\n    [] -> empty -> empty_inner\n    [[1, 2], empty_inner, [3]] -> collections.flatten -> flat\n";
    assert_eq!(check_source(source), Ok(()));
    assert!(
        check_source("use collections\n@main\n    [1, 2] -> collections.flatten -> flat\n")
            .unwrap_err()
            .contains("collections.flatten expects list<list<T>>")
    );
}

#[test]
fn checks_list_concatenation_types() {
    let source = "use collections\n@main\n    [1, 2] -> collections.extend [3, 4] -> joined\n";
    assert_eq!(check_source(source), Ok(()));
    assert!(
        check_source(
            "use collections\n@main\n    [1] -> collections.extend [\"two\"] -> invalid\n"
        )
        .unwrap_err()
        .contains("type mismatch: expected int, found string")
    );
    assert!(
        check_source("use collections\n@main\n    1 -> collections.extend [2] -> invalid\n")
            .unwrap_err()
            .contains("collections.extend expects two lists with matching element types")
    );
}

#[test]
fn checks_filter_map_requires_option_callback_results() {
    let source = "use collections\n@lookup value:int\n    [2, 4] -> collections.find value -> back\n@main\n    [1, 2, 3, 4] | filter_map call lookup -> selected\n";
    assert_eq!(check_source(source), Ok(()));

    for (source, message) in [
        (
            "use collections\n@identity value:int\n    value -> back\n@main\n    [1, 2] | filter_map call identity -> invalid\n",
            "filter_map callback must return Option<T>",
        ),
        (
            "use collections\n@identity value:int\n    [value] -> collections.find value -> back\n@main\n    1 | filter_map call identity -> invalid\n",
            "filter_map callback requires list<T>",
        ),
    ] {
        assert!(
            check_source(source).unwrap_err().contains(message),
            "source should fail with {message:?}"
        );
    }
}

#[test]
fn checks_double_ended_list_queue_signatures() {
    assert_eq!(
        check_source(
            "use collections\n@main\n    [2, 3] -> collections.prepend 1 -> front\n    front -> collections.add 4 -> back_added\n    back_added -> collections.remove_first -> without_front\n    back_added -> collections.remove_last -> without_back\n"
        ),
        Ok(())
    );
    for (source, message) in [
        (
            "use collections\n@main\n    [1] -> collections.prepend \"text\" -> values\n",
            "type mismatch: expected int, found string",
        ),
        (
            "use collections\n@main\n    1 -> collections.prepend 2 -> values\n",
            "collections.prepend expects list<T> and T",
        ),
        (
            "use collections\n@main\n    1 -> collections.remove_first -> values\n",
            "collections.remove_first expects list<T>",
        ),
        (
            "use collections\n@main\n    [] -> collections.prepend -> values\n",
            "expected 2 argument(s), found 1",
        ),
    ] {
        assert!(
            check_source(source).unwrap_err().contains(message),
            "source should fail with {message:?}"
        );
    }
}

#[test]
fn checks_dynamic_list_construction() {
    assert_eq!(
        check_source(
            "use collections\n@main\n    collections.list_new -> collections.add 1 -> values\n    8 -> collections.list_with_capacity | [0] -> reserved\n    reserved -> collections.add 2 -> values2\n"
        ),
        Ok(())
    );
    for (source, message) in [
        (
            "use collections\n@main\n    collections.list_with_capacity \"4\" | [] -> values\n",
            "type mismatch: expected int, found string",
        ),
        (
            "use collections\n@main\n    collections.list_with_capacity | [] -> values\n",
            "expected 1 argument(s), found 0",
        ),
    ] {
        assert!(
            check_source(source).unwrap_err().contains(message),
            "source should fail with {message:?}"
        );
    }
}

#[test]
fn checks_map_existence_and_default_signatures() {
    assert_eq!(
        check_source(
            "use collections\n@main\n    [\"count\": 2] -> values\n    values -> collections.contains_key \"count\" -> exists\n    values -> collections.get_or \"missing\" 0 -> count\n"
        ),
        Ok(())
    );
    for (source, message) in [
        (
            "use collections\n@main\n    [\"count\": 2] -> values\n    values -> collections.contains_key 2 -> exists\n",
            "type mismatch: expected string, found int",
        ),
        (
            "use collections\n@main\n    [\"count\": 2] -> values\n    values -> collections.get_or \"missing\" \"none\" -> count\n",
            "type mismatch: expected int, found string",
        ),
        (
            "use collections\n@main\n    [\"count\": 2] -> values\n    values -> collections.get_or \"missing\" -> count\n",
            "expected 3 argument(s), found 2",
        ),
    ] {
        assert!(
            check_source(source).unwrap_err().contains(message),
            "source should fail with {message:?}"
        );
    }
}

#[test]
fn checks_map_iteration_signatures() {
    assert_eq!(
        check_source(
            "use collections\n@main\n    [\"count\": 2] -> values\n    values -> collections.keys -> keys\n    values -> collections.values -> entries\n"
        ),
        Ok(())
    );
    for (source, message) in [
        (
            "use collections\n@main\n    [1, 2] -> values\n    values -> collections.keys -> keys\n",
            "collections.keys expects map<string, T>",
        ),
        (
            "use collections\n@main\n    [1, 2] -> values\n    values -> collections.values -> entries\n",
            "collections.values expects map<string, T>",
        ),
        (
            "use collections\n@main\n    [\"count\": 2] -> values\n    values -> collections.keys 1 -> keys\n",
            "expected 1 argument(s), found 2",
        ),
    ] {
        assert!(
            check_source(source).unwrap_err().contains(message),
            "source should fail with {message:?}"
        );
    }
}

#[test]
fn checks_result_failure_handlers_and_error_binding_scope() {
    let source = "use fs\nuse io\n@main\n    \"data.txt\" -> fs.read | fail error\n        error -> io.show\n        \"missing\" -> back\n";
    assert_eq!(check_source(source), Ok(()));
}

#[test]
fn checks_user_structure_types_and_fields() {
    let source = "use io\n#User\n    name:string\n@show user:#User\n    user.name -> io.show\n@main\n    User \"Mira\" -> show\n";
    assert_eq!(check_source(source), Ok(()));
    assert!(
        check_source("use io\n@main user:#Missing\n    user -> io.show\n")
            .unwrap_err()
            .contains("unknown structure type")
    );
}

#[test]
fn reports_declared_type_errors_at_the_type_source_position() {
    let parameter_module = parse("@main value:#Missing\n    value -> io.show\n").unwrap();
    let parameter_error = check(&parameter_module).unwrap_err();
    assert!(parameter_error.message.contains("unknown structure type"));
    assert_eq!(
        (
            parameter_error.position.line,
            parameter_error.position.column
        ),
        (1, 13)
    );

    let nested_module =
        parse("use io\n@main values:list<#Missing>\n    values -> io.show\n").unwrap();
    let nested_error = check(&nested_module).unwrap_err();
    assert!(nested_error.message.contains("unknown structure type"));
    assert_eq!(
        (nested_error.position.line, nested_error.position.column),
        (2, 19)
    );
}

#[test]
fn reports_unused_bindings_and_near_miss_variable_names_as_warnings() {
    let source = "use io\n@consume unused:int\n    1 -> back\n@main\n    1 -> value\n    2 -> valu\n    \"used=$value\" -> io.show\n";
    let module = parse(source).unwrap();
    let warnings = check_with_warnings(&module).unwrap();
    let messages = warnings
        .iter()
        .map(|warning| warning.message.as_str())
        .collect::<Vec<_>>();
    assert!(messages.contains(&"variable `unused` is never read"));
    assert!(messages.contains(&"variable `valu` is never read"));
    assert!(
        messages
            .iter()
            .any(|message| message.contains("`valu` is similar to `value`"))
    );
    assert!(
        warnings
            .iter()
            .all(|warning| warning.position.line > 0 && warning.position.column > 0)
    );
}

#[test]
fn does_not_warn_for_reassigned_or_used_loop_bindings() {
    let source = "use io\n@main\n    1 -> set count\n    count + 1 -> count\n    [count] -> loop item\n        item -> io.show\n";
    let module = parse(source).unwrap();
    assert!(check_with_warnings(&module).unwrap().is_empty());
}

#[test]
fn warns_when_user_or_standard_function_results_are_discarded() {
    let source = "use io\nuse math\nuse sys\n@compute x:int\n    x + 1 -> back\n@display x:int\n    x -> io.show\n@main\n    1 -> compute\n    2 -> display\n    3 -> compute -> result\n    result -> io.show\n    4 -> math.abs\n    0 -> sys.wait\n";
    let module = parse(source).unwrap();
    let warnings = check_with_warnings(&module).unwrap();
    let messages: Vec<_> = warnings
        .iter()
        .map(|warning| warning.message.as_str())
        .collect();
    assert_eq!(
        messages
            .iter()
            .filter(|message| **message == "return value of function `compute` is ignored")
            .count(),
        1
    );
    assert_eq!(
        messages
            .iter()
            .filter(|message| **message == "return value of function `math.abs` is ignored")
            .count(),
        1
    );
    assert!(!messages.contains(&"return value of function `display` is ignored"));
    assert!(warnings.iter().all(|warning| warning.position.line > 0));
}

#[test]
fn checks_sys_target_os_as_zero_argument_string() {
    assert_eq!(
        check_source(
            "use sys\nuse text\n@main\n    sys.target_os -> text.contains \"linux\" -> matches\n"
        ),
        Ok(())
    );
    assert!(
        check_source("use sys\n@main\n    sys.target_os \"linux\" -> target\n")
            .unwrap_err()
            .contains("expected 0 argument(s), found 1")
    );
}

#[test]
fn function_callee_names_do_not_count_as_variable_reads() {
    let source = "@consume value:int\n    value -> back\n@helper consume:int\n    2 -> consume -> back\n@main\n    1 -> helper -> result\n";
    let module = parse(source).unwrap();
    let warnings = check_with_warnings(&module).unwrap();
    assert!(
        warnings
            .iter()
            .any(|warning| warning.message == "variable `consume` is never read")
    );
}

#[test]
fn rejects_unresolved_collection_types_in_nested_scopes() {
    let source = "@main\n    true\n        yes ->\n            [] -> values\n";
    assert!(
        check_source(source)
            .unwrap_err()
            .contains("cannot infer the type of variable")
    );
}

#[test]
fn validates_string_interpolation_bindings_and_rejects_interpolated_map_keys() {
    assert!(
        check_source("use io\n@main\n    \"Hello, $missing\" -> io.show\n")
            .unwrap_err()
            .contains("unknown variable `missing`")
    );
    assert!(
        parse("@main\n    [\"$key\": 1] -> values\n")
            .unwrap_err()
            .message
            .contains("map keys cannot contain interpolation")
    );
}

#[test]
fn checks_debug_print_accepts_values_and_requires_one_argument() {
    assert_eq!(
        check_source("use debug\n@main\n    [1, 2] -> debug.print\n"),
        Ok(())
    );
    let error = check_source("use debug\n@main\n    [1] -> debug.print \"extra\"\n").unwrap_err();
    assert!(
        error.contains("expected 1 argument(s), found 2"),
        "unexpected checker error: {error}"
    );
}

#[test]
fn rejects_loop_control_outside_loops_and_requires_valid_main() {
    assert!(
        check_source("@main\n    stop\n")
            .unwrap_err()
            .contains("require a loop")
    );
    assert!(
        check_source("use io\n@main value:int\n    value -> io.show\n")
            .unwrap_err()
            .contains("must not have parameters")
    );
}

#[test]
fn checks_typed_set_construction_and_algebra_signatures() {
    let source = "use collections\n@has_value values:Set<int> value:int\n    values -> collections.set_contains value -> back\n@main\n    collections.set_new -> collections.set_add 1 -> values\n    values -> has_value 1 -> result\n    values -> collections.set_union values -> union\n    union -> collections.set_values -> values_list\n";
    assert_eq!(check_source(source), Ok(()));

    let struct_elements = "use collections\n#Point\n    x:int\n    label:string\n@contains values:Set<#Point> target:#Point\n    values -> collections.set_contains target -> back\n@main\n    Point 2 \"b\" -> high\n    Point 1 \"a\" -> low\n    collections.set_new -> collections.set_add high -> collections.set_add low -> points\n    points -> contains low -> result\n";
    assert_eq!(check_source(struct_elements), Ok(()));
}

#[test]
fn rejects_unsupported_and_mixed_set_element_types() {
    let bool_element =
        "use collections\n@main\n    collections.set_new -> collections.set_add true -> values\n";
    assert!(
        check_source(bool_element)
            .unwrap_err()
            .contains("Set elements must be int, string, or orderable user structs")
    );

    let mixed_elements = "use collections\n@main\n    collections.set_new -> collections.set_add 1 -> values\n    values -> collections.set_add \"text\" -> invalid\n";
    assert!(
        check_source(mixed_elements)
            .unwrap_err()
            .contains("type mismatch: expected int, found string")
    );

    let mixed_sets = "use collections\n@main\n    collections.set_new -> collections.set_add 1 -> integers\n    collections.set_new -> collections.set_add \"text\" -> strings\n    integers -> collections.set_union strings -> invalid\n";
    assert!(
        check_source(mixed_sets)
            .unwrap_err()
            .contains("type mismatch: expected int, found string")
    );

    let invalid_annotation = "@accept values:Set<bool>\n    values -> back\n@main\n    1 -> done\n";
    assert!(
        check_source(invalid_annotation)
            .unwrap_err()
            .contains("Set element type must be int, string, or an orderable user struct")
    );
}

#[test]
fn checks_typed_priority_queue_signatures_and_rejects_mixed_elements() {
    let source = "use collections\n@main\n    collections.priority_queue_new -> collections.priority_queue_push 4 -> first\n    first -> collections.priority_queue_push 9 -> queue\n    queue -> collections.priority_queue_peek -> maximum\n    queue -> collections.priority_queue_remove_max -> remaining\n    remaining -> collections.priority_queue_values -> values\n    collections.count queue -> size\n    collections.clear queue -> empty\n";
    assert_eq!(check_source(source), Ok(()));

    let bool_element = "use collections\n@main\n    collections.priority_queue_new -> collections.priority_queue_push true -> queue\n";
    assert!(
        check_source(bool_element)
            .unwrap_err()
            .contains("PriorityQueue elements must be int or string")
    );

    let mixed_elements = "use collections\n@main\n    collections.priority_queue_new -> collections.priority_queue_push 4 -> queue\n    queue -> collections.priority_queue_push \"text\" -> invalid\n";
    assert!(
        check_source(mixed_elements)
            .unwrap_err()
            .contains("type mismatch: expected int, found string")
    );

    let invalid_annotation =
        "@accept values:PriorityQueue<bool>\n    values -> back\n@main\n    1 -> done\n";
    assert!(
        check_source(invalid_annotation)
            .unwrap_err()
            .contains("PriorityQueue element type must be int or string")
    );
}

#[test]
fn checks_option_and_result_unwrap_signatures() {
    let source = "use collections\nuse math\nuse option\nuse result\n@main\n    [7] -> collections.find 7 -> option.unwrap -> found\n    1 -> math.clamp 0 2 -> result.unwrap -> total\n";
    assert_eq!(check_source(source), Ok(()));

    let invalid_option = "use option\n@main\n    7 -> option.unwrap -> invalid\n";
    assert!(
        check_source(invalid_option)
            .unwrap_err()
            .contains("option.unwrap expects Option<T>")
    );

    let invalid_result = "use result\n@main\n    [7] -> result.unwrap -> invalid\n";
    assert!(
        check_source(invalid_result)
            .unwrap_err()
            .contains("result.unwrap expects Result<T, E>")
    );
}

#[test]
fn checks_option_and_result_expect_signatures() {
    let source = "use collections\nuse math\nuse option\nuse result\n@main\n    [7] -> collections.find 7 -> option.expect \"value missing\" -> found\n    1 -> math.clamp 0 2 -> result.expect \"invalid range\" -> total\n";
    assert_eq!(check_source(source), Ok(()));

    let invalid_value = "use option\n@main\n    7 -> option.expect \"missing\" -> invalid\n";
    assert!(
        check_source(invalid_value)
            .unwrap_err()
            .contains("option.expect expects Option<T> and string")
    );

    let invalid_message = "use collections\nuse option\n@main\n    [7] -> collections.find 7 -> option.expect 7 -> invalid\n";
    assert!(
        check_source(invalid_message)
            .unwrap_err()
            .contains("expected string, found int")
    );

    let invalid_result = "use result\n@main\n    [7] -> result.expect \"failed\" -> invalid\n";
    assert!(
        check_source(invalid_result)
            .unwrap_err()
            .contains("result.expect expects Result<T, E> and string")
    );
}
