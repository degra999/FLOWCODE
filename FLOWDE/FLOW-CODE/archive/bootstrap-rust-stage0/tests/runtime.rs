use std::io::{Cursor, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use flowcode::checker::check;
use flowcode::parser::parse;
use flowcode::runtime::{
    run_in, run_in_with_process, run_in_with_process_and_args,
    run_in_with_process_and_args_and_stderr,
};

static NEXT_PROJECT: AtomicUsize = AtomicUsize::new(0);

fn temporary_project_root() -> PathBuf {
    let id = NEXT_PROJECT.fetch_add(1, Ordering::Relaxed);
    let root =
        std::env::temp_dir().join(format!("flowcode-runtime-test-{}-{id}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    root
}

fn run_source(source: &str) -> (Result<(), String>, String) {
    run_source_with_input(source, "")
}

fn run_source_with_input(source: &str, input: &str) -> (Result<(), String>, String) {
    let module = parse(source).unwrap();
    check(&module).unwrap();
    let mut output = Vec::new();
    let root = temporary_project_root();
    let result = run_in(&module, Cursor::new(input.as_bytes()), &mut output, &root)
        .map_err(|error| error.to_string());
    std::fs::remove_dir_all(root).unwrap();
    (result, String::from_utf8(output).unwrap())
}

#[test]
fn runs_the_hello_world_example() {
    let source = include_str!("../examples/phase1/01-hello.flow");
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(output, "Halo FlowCode\n");
}

#[test]
fn runs_the_end_to_end_task_summary_example() {
    let source = include_str!("../examples/phase1/11-task-summary.flow");
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(output, "14\ntarget met\nmissing\n");
}

#[test]
fn runs_the_phase_two_math_example() {
    let source = include_str!("../examples/phase2/01-math.flow");
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(output, "1024\n0.125\n2\n0\n5\ntrue\n");
}

#[test]
fn runs_the_phase_two_character_example() {
    let source = include_str!("../examples/phase2/02-character.flow");
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(output, "true\ntrue\ntrue\ntrue\ntrue\n8\n");
}

#[test]
fn runs_the_phase_two_debug_format_example() {
    let source = include_str!("../examples/phase2/26-debug-format.flow");
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(
        output,
        "Task { title: \"first\\nitem\", score: 12 }\n[Task { title: \"first\\nitem\", score: 12 }, Task { title: \"second\", score: 8 }]\n"
    );
}

#[test]
fn runs_the_phase_two_list_algorithms_example() {
    let source = include_str!("../examples/phase2/27-list-algorithms.flow");
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(
        output,
        "Ok([[1, 2], [3, 4], [5]])\nOk([[1, 2, 3], [2, 3, 4], [3, 4, 5]])\nOk([[1, 2], [3, 4, 5]])\nSome(3)\n[0, 0, 0, 0, 0]\n"
    );
}

#[test]
fn evaluates_owned_list_slice_algorithms_and_boundaries() {
    let source = r#"use collections
use debug
use io
@main
    [1, 2, 3, 4, 5] -> values
    0 - 1 -> negative
    values -> collections.chunks 2 -> debug.format -> io.show
    values -> collections.windows 3 -> debug.format -> io.show
    values -> collections.windows 6 -> debug.format -> io.show
    values -> collections.windows 0 -> debug.format -> io.show
    values -> collections.split_at 0 -> debug.format -> io.show
    values -> collections.split_at 5 -> debug.format -> io.show
    values -> collections.split_at 6 -> debug.format -> io.show
    values -> collections.split_at negative -> debug.format -> io.show
    values -> collections.chunks 0 -> debug.format -> io.show
    values -> collections.chunks negative -> debug.format -> io.show
    [1, 2, 2, 3] -> collections.binary_search 2 -> debug.format -> io.show
    [1, 2, 3] -> collections.binary_search 8 -> debug.format -> io.show
    ["a", "b", "c"] -> collections.binary_search "b" -> debug.format -> io.show
    values -> collections.copy -> copy
    values -> collections.fill 9 -> io.show
    copy -> io.show
    values -> io.show
    [] -> collections.chunks 2 -> debug.format -> io.show
"#;
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(
        output,
        "Ok([[1, 2], [3, 4], [5]])\nOk([[1, 2, 3], [2, 3, 4], [3, 4, 5]])\nOk([])\nErr(BoundsError { message: \"collection chunk size must be positive\" })\nOk([[], [1, 2, 3, 4, 5]])\nOk([[1, 2, 3, 4, 5], []])\nErr(BoundsError { message: \"collection split index out of bounds\" })\nErr(BoundsError { message: \"collection split index out of bounds\" })\nErr(BoundsError { message: \"collection chunk size must be positive\" })\nErr(BoundsError { message: \"collection chunk size must be positive\" })\nSome(1)\nNone\nSome(1)\n[9, 9, 9, 9, 9]\n[1, 2, 3, 4, 5]\n[1, 2, 3, 4, 5]\nOk([])\n"
    );
}

#[test]
fn runs_the_phase_two_integer_overflow_example() {
    let source = include_str!("../examples/phase2/03-integer-overflow.flow");
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(
        output,
        "-1\n9223372036854775807\n-9223372036854775808\n-1\n9223372036854775807\n-9223372036854775808\n-1\n"
    );
}

#[test]
fn runs_the_phase_two_text_example() {
    let source = include_str!("../examples/phase2/04-text.flow");
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(
        output,
        "FLOWCODE É🙂!\ntrue\ntrue\ntrue\n3\nh!é🙂\nhé🙂\n🙂\nhé\n3\n[104, 195, 169]\n2\nfalse\n\nba!!\na|b\nflow\n42\n"
    );
}

#[test]
fn runs_the_remaining_phase_one_examples() {
    let examples = [
        (include_str!("../examples/phase1/02-function.flow"), "5\n"),
        (include_str!("../examples/phase1/03-branch.flow"), "yes\n"),
        (include_str!("../examples/phase1/04-loop.flow"), "1\n2\n3\n"),
        (include_str!("../examples/phase1/05-list.flow"), "tea\n"),
        (
            include_str!("../examples/phase1/07-read-fallback.flow"),
            "file unavailable\n",
        ),
        (
            include_str!("../examples/phase1/09-collection-loop.flow"),
            "red\ngreen\nblue\n",
        ),
        (include_str!("../examples/phase1/10-record.flow"), "Mira\n"),
    ];

    for (source, expected_output) in examples {
        let (result, output) = run_source(source);
        assert_eq!(result, Ok(()));
        assert_eq!(output, expected_output);
    }
}

#[test]
fn runs_the_map_example() {
    let source = include_str!("../examples/phase1/06-map.flow");
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(output, "Ayu\n");
}

#[test]
fn evaluates_map_lookup_update_removal_and_count() {
    let source = "use collections\nuse io\n@main\n    [\"name\": \"Ayu\", \"score\": \"90\"] -> profile\n    profile -> collections.get \"missing\" | \"absent\" -> io.show\n    profile -> collections.put \"score\" \"95\" -> updated\n    updated -> collections.get \"score\" | \"absent\" -> io.show\n    updated -> collections.drop \"missing\" -> unchanged\n    unchanged -> collections.count -> io.show\n    updated -> collections.drop \"name\" -> without_name\n    without_name -> collections.get \"name\" | \"removed\" -> io.show\n    without_name -> collections.count -> io.show\n    collections.map_new -> collections.put \"new\" \"map\" -> created\n    created -> collections.get \"new\" | \"missing\" -> io.show\n";
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(output, "absent\n95\n2\nremoved\n1\nmap\n");
}

#[test]
fn checks_map_keys_and_returns_defaults_without_mutation() {
    let source = r#"use collections
use io
@main
    ["b": 2, "a": 1] -> values
    values -> collections.contains_key "a" -> io.show
    values -> collections.contains_key "missing" -> io.show
    values -> collections.get_or "a" 99 -> io.show
    values -> collections.get_or "missing" 99 -> io.show
    values -> collections.count -> io.show
    values -> collections.get "missing" | 99 -> io.show
"#;
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(output, "true\nfalse\n1\n99\n2\n99\n");
}

#[test]
fn copy_on_write_map_edits_preserve_older_immutable_versions() {
    let source = r#"use collections
use io
@main
    ["key": "original"] -> original
    original -> collections.put "key" "first edit" -> first
    first -> collections.put "key" "second edit" -> second
    original -> collections.get "key" | "missing" -> io.show
    first -> collections.get "key" | "missing" -> io.show
    second -> collections.get "key" | "missing" -> io.show
"#;
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(output, "original\nfirst edit\nsecond edit\n");
}

#[test]
fn iterates_map_keys_and_values_in_sorted_key_order() {
    let source = r#"use collections
use io
@main
    ["b": 20, "a": 10] -> values
    values -> collections.keys -> keys
    keys -> loop key
        key -> io.show
    values -> collections.values -> entries
    entries -> loop entry
        entry -> io.show
    values -> collections.count -> io.show
    collections.map_new -> collections.keys -> empty_keys
    empty_keys -> collections.count -> io.show
"#;
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(output, "a\nb\n10\n20\n2\n0\n");
}

#[test]
fn runs_the_phase_two_maps_example() {
    let source = include_str!("../examples/phase2/06-maps.flow");
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(output, "true\nfalse\n3\n5\n1\n0\ncount\nother\n3\n4\n");
}

#[test]
fn runs_the_phase_two_sets_example() {
    let source = include_str!("../examples/phase2/07-sets.flow");
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(
        output,
        "set{1, 3}\ntrue\nfalse\nset{3}\nset{1, 3}\nset{1, 2, 3}\nset{3}\nset{1}\n1\n3\nset{a, z}\na\nz\nset{}\n2\n0\n"
    );
}

#[test]
fn counts_empty_list_and_map_at_runtime() {
    let source = "use collections\nuse io\n@main\n    [] -> collections.count -> io.show\n    collections.map_new -> collections.count -> io.show\n";
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(output, "0\n0\n");
}

#[test]
fn edits_and_queries_lists_with_safe_bounds() {
    let source = r#"use collections
use io
@main
    [1, 2, 2, 3] -> values
    values -> collections.last | 0 -> io.show
    values -> collections.remove_last -> io.show
    values -> collections.insert 2 9 | [0] -> inserted
    inserted -> io.show
    inserted -> collections.swap_remove 1 | [0] -> swapped
    swapped -> io.show
    swapped -> collections.contains 9 -> io.show
    swapped -> collections.contains 7 -> io.show
    values -> collections.reverse -> reversed
    reversed -> io.show
    [1, 1, 2, 2, 1, 1] -> collections.dedup -> io.show
    values -> collections.insert 4 5 | [0] -> inserted_at_end
    inserted_at_end -> io.show
    [] -> collections.add 1 -> collections.drop 0 | [0] -> empty
    empty -> collections.last | 99 -> io.show
    empty -> collections.remove_last -> io.show
    values -> collections.insert 5 0 | [0] -> io.show
    values -> collections.swap_remove 4 | [0] -> io.show
    values -> collections.insert 5 0 | fail bounds
        bounds.message -> io.show
        [0] -> back
    values -> collections.extend [4, 5] -> extended
    extended -> io.show
    extended -> collections.clear -> cleared
    cleared -> io.show
    ["one": "one"] -> collections.clear -> empty_map
    empty_map -> collections.count -> io.show
"#;
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(
        output,
        "3\n[1, 2, 2]\n[1, 2, 9, 2, 3]\n[1, 3, 9, 2]\ntrue\nfalse\n[3, 2, 2, 1]\n[1, 2, 1]\n[1, 2, 2, 3, 5]\n99\n[]\n[0]\n[0]\nlist index out of bounds\n[1, 2, 2, 3, 4, 5]\n[]\n0\n"
    );
}

#[test]
fn operates_on_both_ends_of_immutable_queues() {
    let source = r#"use collections
use io
@main
    [2, 3] -> original
    original -> collections.prepend 1 -> front_added
    front_added -> collections.add 4 -> both_ends_added
    both_ends_added -> collections.remove_first -> front_removed
    both_ends_added -> collections.remove_last -> back_removed
    original -> io.show
    front_added -> io.show
    both_ends_added -> io.show
    front_removed -> io.show
    back_removed -> io.show
    collections.list_new -> collections.add 0 -> typed_queue
    typed_queue -> collections.remove_first -> empty_front
    typed_queue -> collections.remove_last -> empty_back
    empty_front -> io.show
    empty_back -> io.show
"#;
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(
        output,
        "[2, 3]\n[1, 2, 3]\n[1, 2, 3, 4]\n[2, 3, 4]\n[1, 2, 3]\n[]\n[]\n"
    );
}

#[test]
fn takes_and_skips_list_prefixes_without_mutating_sources() {
    let source = r#"use collections
use io
@main
    [1, 2, 3, 4] -> original
    original -> collections.take 2 | [0] -> first_two
    original -> collections.skip 2 | [0] -> last_two
    original -> collections.take 0 | [0] -> none
    original -> collections.skip 0 | [0] -> all
    original -> collections.take 9 | [0] -> all_taken
    original -> collections.skip 9 | [0] -> none_skipped
    collections.list_new -> collections.add 0 -> seeded
    seeded -> collections.clear -> empty_list
    empty_list -> collections.take 0 | [0] -> empty_prefix
    empty_list -> collections.skip 0 | [0] -> empty_suffix
    -1 -> set negative
    original -> collections.take negative | [0] -> invalid_take
    original -> collections.skip negative | [0] -> invalid_skip
    original -> io.show
    first_two -> io.show
    last_two -> io.show
    none -> io.show
    all -> io.show
    all_taken -> io.show
    none_skipped -> io.show
    empty_prefix -> io.show
    empty_suffix -> io.show
    invalid_take -> io.show
    invalid_skip -> io.show
"#;
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(
        output,
        "[1, 2, 3, 4]\n[1, 2]\n[3, 4]\n[]\n[1, 2, 3, 4]\n[1, 2, 3, 4]\n[]\n[]\n[]\n[0]\n[0]\n"
    );
}

#[test]
fn sums_and_multiplies_integer_lists_with_checked_overflow() {
    let source = r#"use collections
use io
@main
    [1, 2, 3] -> collections.sum | 0 -> total
    [2, 3, 4] -> collections.product | 0 -> product
    collections.list_new -> collections.add 0 -> seeded
    seeded -> collections.clear -> empty
    empty -> collections.sum | 99 -> empty_sum
    empty -> collections.product | 99 -> empty_product
    [9223372036854775807, 1] -> collections.sum | 0 -> sum_overflow
    [9223372036854775807, 2] -> collections.product | 0 -> product_overflow
    total -> io.show
    product -> io.show
    empty_sum -> io.show
    empty_product -> io.show
    sum_overflow -> io.show
    product_overflow -> io.show
"#;
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(output, "6\n24\n0\n1\n0\n0\n");
}

#[test]
fn finds_minimum_and_maximum_values_in_lists() {
    let source = r#"use collections
use io
@main
    [3, -8, 10, 2, 0] -> collections.min | 99 -> minimum
    [3, -8, 10, 2, 0] -> collections.max | 99 -> maximum
    ["pear", "apple", "orange"] -> collections.min | "" -> first
    ["pear", "apple", "orange"] -> collections.max | "" -> last
    collections.list_new -> collections.add 0 -> seed
    seed -> collections.clear -> empty
    empty -> collections.min | 99 -> empty_minimum
    empty -> collections.max | 99 -> empty_maximum
    minimum -> io.show
    maximum -> io.show
    first -> io.show
    last -> io.show
    empty_minimum -> io.show
    empty_maximum -> io.show
"#;
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(output, "-8\n10\napple\npear\n99\n99\n");
}

#[test]
fn finds_first_matching_value_and_index() {
    let source = r#"use collections
use io
@main
    [4, 7, 7, 9] -> original
    original -> collections.find 7 | 0 -> found
    original -> collections.index_of 7 | 99 -> position
    original -> collections.find 8 | 0 -> missing
    original -> collections.index_of 8 | 99 -> missing_position
    ["red", "blue", "red"] -> collections.find "red" | "" -> word
    ["red", "blue", "red"] -> collections.index_of "red" | 99 -> word_position
    original -> io.show
    found -> io.show
    position -> io.show
    missing -> io.show
    missing_position -> io.show
    word -> io.show
    word_position -> io.show
"#;
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(output, "[4, 7, 7, 9]\n7\n1\n0\n99\nred\n0\n");
}

#[test]
fn evaluates_any_all_boolean_lists_and_empty_identities() {
    let source = r#"use collections
use io
@main
    [false, true, false] -> collections.any -> has_true
    [true, true, true] -> collections.all -> all_true
    [false, false] -> collections.any -> has_none
    [true, false] -> collections.all -> all_false
    collections.list_new -> collections.add false -> seeded
    seeded -> collections.clear -> empty
    empty -> collections.any -> empty_any
    empty -> collections.all -> empty_all
    has_true -> io.show
    all_true -> io.show
    has_none -> io.show
    all_false -> io.show
    empty_any -> io.show
    empty_all -> io.show
"#;
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(output, "true\ntrue\nfalse\nfalse\nfalse\ntrue\n");
}

#[test]
fn filters_lists_with_named_predicates_in_order() {
    let source = r#"use io
@above value:int threshold:int
    value -> io.show
    value > threshold -> back
@select values:list<int> threshold:int
    values | filter call above threshold -> back
@main
    [1, 2, 3, 4, 5] | filter call above 2 -> selected
    selected -> io.show
    [] -> select 2 -> empty
    empty -> io.show
"#;
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(output, "1\n2\n3\n4\n5\n[3, 4, 5]\n[]\n");
}

#[test]
fn maps_list_elements_with_named_functions() {
    let source = r#"use io
@scale value:int factor:int
    value * factor -> back
@transform values:list<int> factor:int
    values | map call scale factor -> back
@main
    [1, 2, 3] | map call scale 2 -> doubled
    doubled -> io.show
    [] -> transform 3 -> empty
    empty -> io.show
"#;
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(output, "[2, 4, 6]\n[]\n");
}

#[test]
fn runs_unit_actions_for_each_list_item_in_order() {
    let source = r#"use io
@announce value:int label:string
    "$label$value" -> io.show
@main
    [3, 1, 2] | for_each call announce "item="
    [] | for_each call announce "empty="
"#;
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(output, "item=3\nitem=1\nitem=2\n");
}

#[test]
fn folds_list_items_in_order_from_an_initial_accumulator() {
    let source = r#"use io
@add total:int value:int
    total + value -> back
@scale_add total:int value:int factor:int
    total + value * factor -> back
@main
    [3, 1, 2] | fold call add 0 -> total
    total -> io.show
    [] | fold call add 100 -> empty
    empty -> io.show
    [1, 2, 3] | fold call scale_add 10 2 -> scaled
    scaled -> io.show
"#;
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(output, "6\n100\n22\n");
}

#[test]
fn debug_print_writes_value_and_source_position_only_to_stderr() {
    let module = parse("use debug\n@main\n    [1, 2] -> debug.print\n").unwrap();
    check(&module).unwrap();
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let root = temporary_project_root();
    run_in_with_process_and_args_and_stderr(
        &module,
        Cursor::new([]),
        &mut stdout,
        &mut stderr,
        &root,
        false,
        Vec::new(),
    )
    .unwrap();
    std::fs::remove_dir_all(root).unwrap();
    assert!(stdout.is_empty());
    assert_eq!(stderr, b"<source:0>:3:5: [1, 2]\n");

    struct FailingWriter;

    impl Write for FailingWriter {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::other("stderr failed"))
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    let failing_root = temporary_project_root();
    let error = run_in_with_process_and_args_and_stderr(
        &module,
        Cursor::new([]),
        Vec::new(),
        FailingWriter,
        &failing_root,
        false,
        Vec::new(),
    )
    .unwrap_err();
    assert!(
        error
            .message
            .contains("cannot write debug output: stderr failed")
    );
    std::fs::remove_dir_all(failing_root).unwrap();
}

#[test]
fn flattens_nested_lists_without_reordering_items() {
    let source = r#"use collections
use io
@flatten values:list<list<int>>
    values -> collections.flatten -> back
@empty_ints values:list<int>
    values -> back
@main
    [] -> empty_ints -> empty_inner
    [[1, 2], empty_inner, [3, 4]] -> collections.flatten -> flattened
    flattened -> io.show
    [] -> flatten -> empty
    empty -> io.show
"#;
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(output, "[1, 2, 3, 4]\n[]\n");
}

#[test]
fn concatenates_lists_in_order_without_mutating_sources() {
    let source = r#"use collections
use io
@empty_ints values:list<int>
    values -> back
@main
    [] -> empty_ints -> empty
    [1, 2] -> left
    [3, 4] -> right
    left -> collections.extend right -> joined
    left -> io.show
    right -> io.show
    joined -> io.show
    empty -> collections.extend right -> right_only
    right_only -> io.show
    left -> collections.extend empty -> left_only
    left_only -> io.show
    empty -> collections.extend empty -> still_empty
    still_empty -> io.show
"#;
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(output, "[1, 2]\n[3, 4]\n[1, 2, 3, 4]\n[3, 4]\n[1, 2]\n[]\n");
}

#[test]
fn filter_maps_lists_by_unwrapping_some_results() {
    let source = r#"use collections
use io
@lookup value:int
    [2, 4, 6] -> collections.find value -> back
@select values:list<int>
    values | filter_map call lookup -> back
@main
    [1, 2, 3, 4, 5, 6] | filter_map call lookup -> selected
    selected -> io.show
    [] -> select -> empty
    empty -> io.show
"#;
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(output, "[2, 4, 6]\n[]\n");
}

#[test]
fn runs_the_phase_two_any_all_example() {
    let source = include_str!("../examples/phase2/14-any-all.flow");
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(output, "true\nfalse\nfalse\ntrue\n");
}

#[test]
fn runs_the_phase_two_search_example() {
    let source = include_str!("../examples/phase2/13-search.flow");
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(output, "7\n1\n0\n");
}

#[test]
fn runs_the_phase_two_min_max_example() {
    let source = include_str!("../examples/phase2/12-min-max.flow");
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(output, "-1\n9\n");
}

#[test]
fn runs_the_phase_two_reductions_example() {
    let source = include_str!("../examples/phase2/11-reductions.flow");
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(output, "10\n24\n");
}

#[test]
fn runs_the_phase_two_take_skip_example() {
    let source = include_str!("../examples/phase2/10-take-skip.flow");
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(output, "[1, 2, 3]\n[3, 4, 5]\n");
}

#[test]
fn runs_the_phase_two_queue_example() {
    let source = include_str!("../examples/phase2/08-queues.flow");
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(output, "[2]\n[1, 2, 3]\n[2, 3]\n[1, 2]\n");
}

#[test]
fn iterates_over_reversed_list_order() {
    let source = r#"use collections
use io
@main
    [1, 2, 3] -> original
    original -> collections.reverse -> reversed
    reversed -> loop value
        value -> io.show
    original -> io.show
"#;
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(output, "3\n2\n1\n[1, 2, 3]\n");
}

#[test]
fn runs_the_phase_two_reverse_iteration_example() {
    let source = include_str!("../examples/phase2/15-reverse-iteration.flow");
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(output, "4\n3\n2\n1\n");
}

#[test]
fn operates_on_immutable_max_priority_queues() {
    let source = r#"use collections
use io
@main
    collections.priority_queue_new -> collections.priority_queue_push 3 -> collections.priority_queue_push 9 -> collections.priority_queue_push 1 -> original
    original -> collections.priority_queue_peek | 0 -> io.show
    original -> collections.priority_queue_values -> io.show
    original -> collections.priority_queue_remove_max -> remaining
    remaining -> collections.priority_queue_values -> io.show
    original -> collections.priority_queue_values -> io.show
    original -> loop value
        value -> io.show
    collections.priority_queue_new -> collections.priority_queue_peek | 0 -> io.show
    collections.priority_queue_new -> collections.priority_queue_push 0 -> collections.clear -> collections.priority_queue_remove_max -> empty
    empty -> collections.count -> io.show
    original -> collections.clear -> cleared
    cleared -> collections.count -> io.show
    collections.priority_queue_new -> collections.priority_queue_push "pear" -> collections.priority_queue_push "apple" -> collections.priority_queue_push "orange" -> words
    words -> collections.priority_queue_values -> io.show
"#;
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(
        output,
        "9\n[9, 3, 1]\n[3, 1]\n[9, 3, 1]\n9\n3\n1\n0\n0\n0\n[pear, orange, apple]\n"
    );
}

#[test]
fn runs_the_phase_two_priority_queue_example() {
    let source = include_str!("../examples/phase2/09-priority-queue.flow");
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(output, "9\n[9, 6, 3, 1]\n[6, 3, 1]\n");
}

#[test]
fn creates_lists_with_optional_preallocated_capacity() {
    let source = r#"use collections
use io
@main
    collections.list_new -> collections.add "ready" -> values
    values -> io.show
    4 -> collections.list_with_capacity | ["failed"] -> collections.add "reserved" -> filled
    filled -> io.show
    collections.list_with_capacity 0 | ["failed"] -> collections.add "zero" -> empty
    empty -> io.show
    0 - 1 -> negative
    negative -> collections.list_with_capacity | ["capacity failed"] -> io.show
    9223372036854775807 -> collections.list_with_capacity | ["capacity failed"] -> io.show
"#;
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(
        output,
        "[ready]\n[reserved]\n[zero]\n[capacity failed]\n[capacity failed]\n"
    );
}

#[test]
fn runs_the_phase_two_collections_example() {
    let source = include_str!("../examples/phase2/05-collections.flow");
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(output, "[0, 1, 2, 3]\n3\ntrue\n[3, 2, 1, 0]\n4\n[]\n[5]\n");
}

#[test]
fn evaluates_arithmetic_functions_branches_and_interpolation() {
    let source = "use io\n@add left:int right:int\n    left + right -> back\n@main\n    8 - 3 - 1 -> io.show\n    add 2 3 -> total\n    total >= 5\n        yes ->\n            \"total=$total\" -> io.show\n        no ->\n            \"unexpected\" -> io.show\n";
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(output, "4\ntotal=5\n");
}

#[test]
fn evaluates_structural_equality_ordering_sort_and_value_display() {
    let source = r#"use collections
use convert
use io
#Point
    x:int
@main
    Point 7 -> left
    Point 7 -> same
    Point 8 -> different
    left == same -> io.show
    left != different -> io.show
    [1, 2] == [1, 2] -> io.show
    ["a": 1] == ["a": 1] -> io.show
    1 < 2 -> io.show
    "a" <= "b" -> io.show
    [3, 1, 2] -> collections.sort -> io.show
    ["b", "a"] -> collections.sort -> io.show
    left -> io.show
    42 -> convert.to_str -> io.show
"#;
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(
        output,
        "true\ntrue\ntrue\ntrue\ntrue\ntrue\n[1, 2, 3]\n[a, b]\nPoint { x: 7 }\n42\n"
    );
}

#[test]
fn copies_values_when_read_or_passed_to_functions() {
    let source = include_str!("../examples/phase2/28-value-copy.flow");
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(
        output,
        "[1, 2, 3]\n[1, 2]\n{\"before\": 1, \"inside\": 2}\n{\"before\": 1}\nPoint { x: 7 }\nPoint { x: 7 }\n"
    );
}

#[test]
fn orders_and_sorts_structs_lexicographically_by_declared_fields() {
    let source = r#"use collections
use debug
use io
#Point
    x:int
    label:string
@main
    Point 2 "b" -> high
    Point 1 "z" -> middle
    Point 1 "a" -> low
    low < middle -> io.show
    middle <= high -> io.show
    [high, middle, low] -> collections.sort -> debug.format -> io.show
"#;
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(
        output,
        "true\ntrue\n[Point { x: 1, label: \"a\" }, Point { x: 1, label: \"z\" }, Point { x: 2, label: \"b\" }]\n"
    );
}

#[test]
fn stores_orderable_structs_in_immutable_sets() {
    let source = r#"use collections
use debug
use io
#Point
    x:int
    label:string
@main
    Point 2 "b" -> high
    Point 1 "a" -> low
    Point 3 "c" -> third
    collections.set_new -> collections.set_add high -> collections.set_add low -> collections.set_add high -> points
    points -> collections.set_contains low -> io.show
    points -> collections.set_values -> debug.format -> io.show
    points -> collections.set_remove high -> collections.set_values -> debug.format -> io.show
    collections.set_new -> collections.set_add low -> collections.set_add high -> left
    collections.set_new -> collections.set_add high -> collections.set_add third -> right
    left -> collections.set_union right -> collections.set_values -> debug.format -> io.show
    left -> collections.set_intersection right -> collections.set_values -> debug.format -> io.show
    left -> collections.set_difference right -> collections.set_values -> debug.format -> io.show
"#;
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(
        output,
        "true\n[Point { x: 1, label: \"a\" }, Point { x: 2, label: \"b\" }]\n[Point { x: 1, label: \"a\" }]\n[Point { x: 1, label: \"a\" }, Point { x: 2, label: \"b\" }, Point { x: 3, label: \"c\" }]\n[Point { x: 2, label: \"b\" }]\n[Point { x: 1, label: \"a\" }]\n"
    );
}

#[test]
fn displays_user_structs_with_named_fields_and_unquoted_strings() {
    let source = r#"use io
#Profile
    name:string
    scores:list<int>
@main
    Profile "Mira" [90, 95] -> profile
    profile -> io.show
    [profile] -> io.show
"#;
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(
        output,
        "Profile { name: Mira, scores: [90, 95] }\n[Profile { name: Mira, scores: [90, 95] }]\n"
    );
}

#[test]
fn formats_values_in_debug_representation() {
    let source = r#"use debug
use collections
use convert
use io
#User
    name:string
    age:int
@main
    User "Ayu\n" 20 -> user
    user -> debug.format -> io.show
    [user, User "Bima" 30] -> debug.format -> io.show
    ["user": user] -> debug.format -> io.show
    [1] -> collections.at 8 -> debug.format -> io.show
    "42" -> convert.to_int -> debug.format -> io.show
"#;
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(
        output,
        "User { name: \"Ayu\\n\", age: 20 }\n[User { name: \"Ayu\\n\", age: 20 }, User { name: \"Bima\", age: 30 }]\n{\"user\": User { name: \"Ayu\\n\", age: 20 }}\nNone\nOk(42)\n"
    );
}

#[test]
fn debug_assert_continues_when_true_and_reports_false_with_position() {
    let (result, output) =
        run_source("use debug\nuse io\n@main\n    true -> debug.assert\n    7 -> io.show\n");
    assert_eq!(result, Ok(()));
    assert_eq!(output, "7\n");

    let module = parse("use debug\n@main\n    false -> debug.assert\n").unwrap();
    check(&module).unwrap();
    let root = temporary_project_root();
    let mut output = Vec::new();
    let error = run_in(&module, Cursor::new([]), &mut output, &root).unwrap_err();
    assert_eq!(error.message, "assertion failed");
    assert_eq!(error.position.line, 3);
    assert_eq!(error.position.column, 5);
    assert!(output.is_empty());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn debug_fail_stops_execution_with_message_and_source_position() {
    let module = parse(
        "use debug\nuse io\n@main\n    \"deliberate stop\" -> debug.fail\n    \"unreachable\" -> io.show\n",
    )
    .unwrap();
    check(&module).unwrap();
    let root = temporary_project_root();
    let mut output = Vec::new();
    let error = run_in(&module, Cursor::new([]), &mut output, &root).unwrap_err();
    assert_eq!(error.message, "deliberate stop");
    assert_eq!(error.position.line, 4);
    assert_eq!(error.position.column, 5);
    assert!(output.is_empty());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn debug_runtime_markers_stop_with_specific_messages_and_positions() {
    for (name, message) in [
        ("todo", "not yet implemented"),
        ("unimplemented", "unimplemented code executed"),
        ("unreachable", "unreachable code executed"),
    ] {
        let source = format!(
            "use debug\nuse io\n@main\n    debug.{name}\n    \"unreachable output\" -> io.show\n"
        );
        let module = parse(&source).unwrap();
        check(&module).unwrap();
        let root = temporary_project_root();
        let mut output = Vec::new();
        let error = run_in(&module, Cursor::new([]), &mut output, &root).unwrap_err();
        assert_eq!(error.message, message, "{name}");
        assert_eq!(error.position.line, 4, "{name}");
        assert_eq!(error.position.column, 5, "{name}");
        assert!(output.is_empty(), "{name}");
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn evaluates_float_nan_comparisons_and_boolean_precedence() {
    let source = "use io\n@main\n    0.0 / 0.0 -> not_a_number\n    not_a_number == not_a_number -> io.show\n    not_a_number != not_a_number -> io.show\n    not_a_number < 1.0 -> io.show\n    false or true and false -> io.show\n";
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(output, "false\ntrue\nfalse\nfalse\n");
}

#[test]
fn runs_the_tagged_string_fixture_and_preserves_escaped_dollar() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/phase1/08-string.flow");
    let source = std::fs::read_to_string(path).unwrap();
    let module = parse(&source).unwrap();
    check(&module).unwrap();
    let mut output = Vec::new();
    let root = temporary_project_root();
    let result = run_in(&module, Cursor::new(Vec::new()), &mut output, &root);
    std::fs::remove_dir_all(&root).unwrap();
    assert!(result.is_ok());
    assert_eq!(String::from_utf8(output).unwrap(), "Hello, FlowCode!\n");

    let source = r#"use io
@main
    "\$name" -> io.show
"#;
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(output, "$name\n");
}

#[test]
fn evaluates_count_condition_and_collection_loops() {
    let source = "use io\n@main\n    0 -> set count\n    loop count < 3\n        count + 1 -> count\n    2 -> set iterations\n    loop iterations\n        \"counted\" -> io.show\n    [\"red\", \"blue\"] -> loop color\n        color -> io.show\n        color -> item_copy\n        item_copy -> io.show\n    count -> io.show\n";
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(output, "counted\ncounted\nred\nred\nblue\nblue\n3\n");
}

#[test]
fn stops_unbounded_loops_at_the_execution_step_limit() {
    let source = "@main\n    loop true\n        next\n";
    let (result, output) = run_source(source);
    let error = result.expect_err("an unbounded loop must hit the execution limit");
    assert!(error.contains("maximum execution step limit (1000000) exceeded"));
    assert!(output.is_empty());
}

#[test]
fn handles_stop_next_and_short_circuits_boolean_operators() {
    let source = "use io\n@main\n    0 -> set count\n    loop count < 5\n        count + 1 -> count\n        count == 2\n            yes ->\n                next\n        count == 4\n            yes ->\n                stop\n        count -> io.show\n    false and 1 / 0 == 0 -> io.show\n    1 == 2 and 1 / 0 == 0 -> io.show\n    true or 1 / 0 == 0 -> io.show\n    1 < 2 or 1 / 0 == 0 -> io.show\n";
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(output, "1\n3\nfalse\nfalse\ntrue\ntrue\n");
}

#[test]
fn evaluates_option_result_fallbacks_and_error_handlers() {
    let source = "use collections\nuse fs\nuse io\n@main\n    [] -> collections.at 0 | \"empty\" -> io.show\n    \"not-present.txt\" -> fs.read | \"missing\" -> io.show\n    \"also-missing.txt\" -> fs.read | fail problem\n        problem -> io.show\n        \"recovered\" -> back\n";
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(output, "empty\nmissing\npath does not exist\n");
}

#[test]
fn evaluates_option_and_result_fallbacks_on_success_and_failure() {
    let (result, output) = run_source(include_str!(
        "../examples/phase2/18-option-result-fallbacks.flow"
    ));
    assert_eq!(result, Ok(()));
    assert_eq!(output, "2\n99\n5\n99\n");
}

#[test]
fn calls_option_and_result_fallback_functions_only_on_failure() {
    let (result, output) = run_source(include_str!(
        "../examples/phase2/19-option-result-fallback-functions.flow"
    ));
    assert_eq!(result, Ok(()));
    assert_eq!(
        output,
        "2\noption fallback called\n99\n5\nresult fallback called\n99\n"
    );
}

#[test]
fn runs_option_and_result_default_status_and_conversion_apis() {
    let source = "use collections\nuse io\nuse math\nuse option\nuse result\nuse text\n@main\n    [1] -> collections.find 9 -> option.unwrap_or_default_int -> io.show\n    \"\" -> text.last -> option.unwrap_or_default_string -> io.show\n    [true] -> collections.find false -> option.unwrap_or_default_bool -> io.show\n    1.5 -> math.clamp 2.0 0.0 -> result.unwrap_or_default_float -> io.show\n    [1] -> collections.find 1 -> option.is_some -> io.show\n    [1] -> collections.find 9 -> option.is_none -> io.show\n    1 -> math.clamp 0 2 -> result.is_ok -> io.show\n    1 -> math.clamp 2 0 -> result.is_err -> io.show\n    1 -> math.clamp 0 2 -> result.to_option | 0 -> io.show\n    [1] -> collections.find 9 -> option.ok_or \"missing\" | fail problem\n        problem -> io.show\n        0 -> back\n";
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(
        output,
        "0\n\nfalse\n0\ntrue\ntrue\ntrue\ntrue\n1\nmissing\n"
    );
}

#[test]
fn maps_chains_and_propagates_option_and_result_values() {
    let (result, output) = run_source(include_str!(
        "../examples/phase2/21-option-result-combinators.flow"
    ));
    assert_eq!(result, Ok(()));
    assert_eq!(
        output,
        "0\nfalse\n0\ntrue\ntrue\ntrue\ntrue\n4\n2\n10\n5\nminimum exceeds maximum\n1\nmissing\n2\ntrue\n5\ntrue\n"
    );
}

#[test]
fn skips_option_result_callbacks_on_non_matching_variants() {
    let source = "use collections\nuse io\nuse math\n@announce_int value:int\n    value -> io.show\n    value -> back\n@announce_option value:int\n    value -> io.show\n    [value] -> collections.find value -> back\n@announce_result value:int\n    value -> io.show\n    value -> math.clamp 0 10 -> back\n@announce_error error:#RangeError\n    error.message -> io.show\n    error -> back\n@main\n    [1] -> collections.find 2 | map call announce_int | 0 -> io.show\n    [1] -> collections.find 2 | and_then call announce_option | 0 -> io.show\n    1 -> math.clamp 2 0 | map call announce_int | 0 -> io.show\n    1 -> math.clamp 2 0 | and_then call announce_result | fail problem\n        7 -> io.show\n        0 -> back\n    1 -> math.clamp 0 2 | map_err call announce_error | 0 -> io.show\n    10 -> math.clamp 5 0 | map_err call announce_error | fail problem\n        7 -> io.show\n        0 -> back\n";
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(output, "0\n0\n0\n7\n1\nminimum exceeds maximum\n7\n");
}

#[test]
fn reads_arbitrary_file_bytes_without_utf8_decoding() {
    let root = temporary_project_root();
    std::fs::write(root.join("bytes.bin"), [0xff, 0x00, b'A']).unwrap();
    let source = "use fs\nuse io\n@main\n    \"bytes.bin\" -> fs.read_bytes | [0] -> io.show\n";
    let module = parse(source).unwrap();
    check(&module).unwrap();
    let mut output = Vec::new();
    let result =
        run_in(&module, Cursor::new([]), &mut output, &root).map_err(|error| error.to_string());
    std::fs::remove_dir_all(root).unwrap();
    assert_eq!(result, Ok(()));
    assert_eq!(String::from_utf8(output).unwrap(), "[255, 0, 65]\n");
}

#[test]
fn runs_option_result_combinator_example() {
    let (result, output) = run_source(include_str!(
        "../examples/phase2/21-option-result-combinators.flow"
    ));
    assert_eq!(result, Ok(()));
    assert_eq!(
        output,
        "0\nfalse\n0\ntrue\ntrue\ntrue\ntrue\n4\n2\n10\n5\nminimum exceeds maximum\n1\nmissing\n2\ntrue\n5\ntrue\n"
    );
}

#[test]
fn reads_bytes_with_the_documented_example() {
    let example_path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/phase2/22-read-bytes.flow");
    let module = parse(&std::fs::read_to_string(&example_path).unwrap()).unwrap();
    check(&module).unwrap();
    let root = example_path.parent().unwrap();
    let mut output = Vec::new();
    let result =
        run_in(&module, Cursor::new([]), &mut output, root).map_err(|error| error.to_string());
    assert_eq!(result, Ok(()));
    assert_eq!(
        String::from_utf8(output).unwrap(),
        std::fs::metadata(&example_path).unwrap().len().to_string() + "\n"
    );
}

#[test]
fn writes_and_reads_files_inside_the_project_root() {
    let source = "use fs\nuse io\n@main\n    \"saved\" -> fs.write \"runtime-test.txt\" | fail problem\n        problem -> io.show -> back\n    \"runtime-test.txt\" -> fs.read | \"read failed\" -> io.show\n";
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(output, "saved\n");
}

#[test]
fn evaluates_text_and_collection_standard_functions() {
    let source = "use collections\nuse io\nuse text\n@main\n    \" b,a \" -> text.trim -> cleaned\n    cleaned -> text.split \",\" -> pieces\n    pieces -> collections.sort -> sorted\n    sorted -> text.join \"+\" -> io.show\n";
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(output, "a+b\n");
}

#[test]
fn evaluates_remaining_text_and_list_operations() {
    let source = "use collections\nuse io\nuse text\n@main\n    \"  Flow  \" -> text.trim -> cleaned\n    cleaned -> text.upper -> io.show\n    cleaned -> text.lower -> io.show\n    \"banana\" -> text.replace \"na\" \"!\" -> io.show\n    \"unchanged\" -> text.replace \"\" \"x\" -> io.show\n    0 - 1 -> negative\n    [3, 1] -> collections.add 2 -> numbers\n    numbers -> collections.sort -> sorted\n    sorted -> collections.at 1 | 99 -> io.show\n    sorted -> collections.at negative | 99 -> io.show\n    sorted -> collections.at 9 | 99 -> io.show\n    sorted -> collections.drop 0 | [99] -> remaining\n    remaining -> collections.count -> io.show\n    sorted -> collections.drop negative | [99] -> fallback_list\n    fallback_list -> collections.count -> io.show\n    [\"\"] -> text.join \",\" -> io.show\n";
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(output, "FLOW\nflow\nba!!\nunchanged\n2\n99\n99\n2\n1\n\n");
}

#[test]
fn evaluates_conversion_and_math_standard_functions() {
    let source = "use convert\nuse io\nuse math\n@main\n    \"42\" -> convert.to_int | 99 -> io.show\n    \"not a number\" -> convert.to_int | 99 -> io.show\n    \"3.5\" -> convert.to_float | 0.0 -> io.show\n    6 -> math.abs | 99 -> io.show\n    2.6 -> math.round | 99 -> io.show\n    3 -> math.min 5 -> io.show\n    3 -> math.max 5 -> io.show\n    42 -> convert.to_str -> io.show\n    2.5 -> math.round | 99 -> io.show\n    0.0 - 2.5 -> math.round | 99 -> io.show\n    2.5 -> math.min 3.5 -> io.show\n    2.5 -> math.max 3.5 -> io.show\n    -0.0 -> math.min 0.0 -> io.show\n    -0.0 -> math.max 0.0 -> io.show\n";
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(
        output,
        "42\n99\n3.5\n6\n3\n3\n5\n42\n3\n-3\n2.5\n3.5\n-0\n0\n"
    );
}

#[test]
fn converts_between_integers_and_floats_with_checked_float_range() {
    let source = "use convert\nuse io\nuse math\nuse result\n@main\n    2.75 -> convert.float_to_int -> positive\n    positive -> result.unwrap -> io.show\n    0.0 - 2.75 -> convert.float_to_int -> negative\n    negative -> result.unwrap -> io.show\n    0.0 - 9223372036854775808.0 -> convert.float_to_int -> minimum\n    minimum -> result.unwrap -> io.show\n    9223372036854775807 -> convert.int_to_float -> rounded\n    rounded -> math.is_finite -> io.show\n    9223372036854775808.0 -> convert.float_to_int | fail error\n        error.message -> io.show\n        0 -> back\n    0.0 / 0.0 -> nan\n    nan -> convert.float_to_int | fail error\n        error.message -> io.show\n        0 -> back\n    1.0 / 0.0 -> infinity\n    infinity -> convert.float_to_int | fail error\n        error.message -> io.show\n        0 -> back\n";
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(
        output,
        "2\n-2\n-9223372036854775808\ntrue\nfloat-to-int value is outside int range\nfloat-to-int value is outside int range\nfloat-to-int value is outside int range\n"
    );
}

#[test]
fn evaluates_extended_math_standard_functions() {
    let source = "use io\nuse math\n@main\n    0 - 1 -> negative_int\n    0.0 - 1.0 -> negative_float\n    2 -> math.pow 10 | negative_int -> io.show\n    0.5 -> math.pow 3.0 -> io.show\n    0.5 -> math.pow 0.0 -> io.show\n    4.0 -> math.sqrt -> io.show\n    8.0 -> math.cbrt -> io.show\n    0.0 -> math.sin -> io.show\n    0.0 -> math.cos -> io.show\n    0.0 -> math.tan -> io.show\n    2.9 -> math.floor | negative_int -> io.show\n    2.1 -> math.ceil | negative_int -> io.show\n    2.9 -> math.trunc | negative_int -> io.show\n    0.0 - 2.9 -> math.floor | negative_int -> io.show\n    0.0 - 2.1 -> math.ceil | negative_int -> io.show\n    0.0 - 2.9 -> math.trunc | negative_int -> io.show\n    9 -> math.clamp 0 5 | negative_int -> io.show\n    0.0 - 9.0 -> math.clamp 0.0 5.0 | negative_float -> io.show\n    3 -> math.clamp 5 1 | negative_int -> io.show\n    0.0 / 0.0 -> nan\n    1.0 / 0.0 -> infinite\n    nan -> math.is_nan -> io.show\n    infinite -> math.is_infinite -> io.show\n    infinite -> math.is_finite -> io.show\n    2.0 -> math.is_finite -> io.show\n    1.0 / 0.0 -> math.floor | negative_int -> io.show\n    2 -> math.pow 63 | negative_int -> io.show\n    2 -> math.pow 0 | negative_int -> io.show\n";
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(
        output,
        "1024\n0.125\n1\n2\n2\n0\n1\n0\n2\n3\n2\n-3\n-2\n-2\n5\n0\n-1\ntrue\ntrue\nfalse\ntrue\n-1\n-1\n1\n"
    );
}

#[test]
fn handles_math_domain_and_non_finite_edges() {
    let source = "use io\nuse math\n@main\n    0 - 1 -> negative_int\n    0.0 - 1.0 -> negative_float\n    2 -> math.pow negative_int | negative_int -> io.show\n    2.0 -> math.pow negative_float -> io.show\n    negative_float -> math.sqrt -> sqrt_nan\n    sqrt_nan -> math.is_nan -> io.show\n    0.0 / 0.0 -> not_a_number\n    not_a_number -> math.clamp 0.0 1.0 | 0.0 -> clamped_nan\n    clamped_nan -> math.is_nan -> io.show\n    0.0 -> math.clamp not_a_number 1.0 | negative_float -> io.show\n    0.0 -> math.clamp 1.0 0.0 | negative_float -> io.show\n";
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(output, "-1\n0.5\ntrue\ntrue\n-1\n-1\n");
}

#[test]
fn math_abs_returns_its_declared_overflow_error_type() {
    let source = "use io\nuse math\n@main\n    0 - 9223372036854775807 - 1 -> minimum\n    minimum -> math.abs | fail failure\n        failure.message -> io.show\n        0 -> back\n";
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(output, "integer absolute value overflow\n");
}

#[test]
fn applies_checked_saturating_and_wrapping_integer_policies() {
    let source = r#"use io
use math
@main
    9223372036854775807 -> maximum
    0 - 9223372036854775807 - 1 -> minimum
    0 - 1 -> negative_one
    1 -> one
    0 -> zero
    maximum -> math.checked_add one | negative_one -> io.show
    minimum -> math.checked_sub one | negative_one -> io.show
    maximum -> math.checked_mul 2 | negative_one -> io.show
    minimum -> math.checked_div negative_one | negative_one -> io.show
    minimum -> math.checked_rem negative_one | negative_one -> io.show
    maximum -> math.checked_div zero | negative_one -> io.show
    minimum -> math.checked_neg | negative_one -> io.show
    maximum -> math.saturating_add one -> io.show
    minimum -> math.saturating_sub one -> io.show
    maximum -> math.saturating_mul 2 -> io.show
    minimum -> math.saturating_neg -> io.show
    minimum -> math.saturating_div negative_one | negative_one -> io.show
    minimum -> math.saturating_rem negative_one | negative_one -> io.show
    one -> math.saturating_div zero | negative_one -> io.show
    maximum -> math.wrapping_add one -> io.show
    minimum -> math.wrapping_sub one -> io.show
    maximum -> math.wrapping_mul 2 -> io.show
    minimum -> math.wrapping_neg -> io.show
    minimum -> math.wrapping_div negative_one | negative_one -> io.show
    minimum -> math.wrapping_rem negative_one | negative_one -> io.show
    one -> math.wrapping_div zero | negative_one -> io.show
    one -> math.saturating_div zero | fail failure
        failure.message -> io.show
        negative_one -> back
"#;
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(
        output,
        "-1\n-1\n-1\n-1\n-1\n-1\n-1\n9223372036854775807\n-9223372036854775808\n9223372036854775807\n9223372036854775807\n9223372036854775807\n0\n-1\n-9223372036854775808\n9223372036854775807\n-2\n-9223372036854775808\n-9223372036854775808\n0\n-1\ninteger division by zero\n"
    );
}

#[test]
fn classifies_unicode_characters_and_converts_ascii_digits() {
    let source = "use char\nuse io\n@main\n    0 - 1 -> missing\n    \"é\" -> char.is_alphabetic -> io.show\n    \"٧\" -> char.is_numeric -> io.show\n    \"é7\" -> char.is_alphanumeric -> io.show\n    \"　\" -> char.is_whitespace -> io.show\n    \"A\" -> char.is_uppercase -> io.show\n    \"ß\" -> char.is_lowercase -> io.show\n    \"8\" -> char.digit_value | 0 -> io.show\n    \"٣\" -> char.digit_value | missing -> io.show\n    \"12\" -> char.digit_value | missing -> io.show\n    \"\" -> char.is_alphabetic -> io.show\n";
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(
        output,
        "true\ntrue\nfalse\ntrue\ntrue\ntrue\n8\n-1\n-1\nfalse\n"
    );
}

#[test]
fn edits_and_searches_text_by_unicode_scalar_and_byte_index() {
    let source = r#"use collections
use io
use text
@main
    0 - 1 -> negative
    "hé🙂" -> text.append "!" -> appended
    appended -> io.show
    "hé🙂" -> text.last | "-" -> io.show
    "hé🙂" -> text.remove_last -> io.show
    "hé" -> text.insert 1 "🙂" | "insert failed" -> io.show
    "hé🙂" -> text.remove 1 | "remove failed" -> io.show
    "hé🙂" -> text.byte_length -> io.show
    "é🙂" -> text.bytes -> io.show
    "hé🙂" -> collections.count -> io.show
    "" -> text.is_empty -> io.show
    "x" -> text.is_empty -> io.show
    "hé🙂" -> text.contains "é🙂" -> io.show
    "hé🙂" -> text.starts_with "hé" -> io.show
    "hé🙂" -> text.ends_with "🙂" -> io.show
    "aé🙂é" -> text.find "é" | negative -> io.show
    "aé🙂é" -> text.find "🙂" | negative -> io.show
    "aé🙂é" -> text.find "missing" | negative -> io.show
    "aé🙂é" -> text.find "" | negative -> io.show
    "hé🙂" -> text.clear -> io.show
    "" -> text.last | "-" -> io.show
    "é" -> text.remove_last -> io.show
    "é" -> text.insert 1 "!" | "insert failed" -> io.show
    "é" -> text.remove 0 | "remove failed" -> io.show
    "é" -> text.remove 1 | "remove bounds" -> io.show
    "é" -> text.insert negative "!" | "insert bounds" -> io.show
"#;
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(
        output,
        "hé🙂!\n🙂\nhé\nh🙂é\nh🙂\n7\n[195, 169, 240, 159, 153, 130]\n3\ntrue\nfalse\ntrue\ntrue\ntrue\n1\n3\n-1\n0\n\n-\n\né!\n\nremove bounds\ninsert bounds\n"
    );
}

#[test]
fn reads_line_input_and_checks_file_exists_and_remove() {
    let source = "use fs\nuse io\n@main\n    io.ask | \"no input\" -> io.show\n    \"saved\" -> fs.write \"runtime-file.txt\" -> written\n    \"x\" -> fs.write \"runtime-file.txt\" -> overwritten\n    \"runtime-file.txt\" -> fs.read | \"read failed\" -> io.show\n    \"runtime-file.txt\" -> fs.exists | false -> io.show\n    \"runtime-file.txt\" -> fs.remove -> removed\n    \"runtime-file.txt\" -> fs.exists | false -> io.show\n";
    let (result, output) = run_source_with_input(source, "héllo from stdin\r\n");
    assert_eq!(result, Ok(()));
    assert_eq!(output, "héllo from stdin\nx\ntrue\nfalse\n");
}

#[test]
fn writes_stdout_without_newline_and_flushes_when_requested() {
    #[derive(Default)]
    struct FlushTrackingWriter {
        bytes: Vec<u8>,
        flushed: bool,
        fail_flush: bool,
        fail_write: bool,
    }

    impl Write for FlushTrackingWriter {
        fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
            if self.fail_write {
                return Err(std::io::Error::other("write failed"));
            }
            self.bytes.extend_from_slice(buffer);
            Ok(buffer.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            self.flushed = true;
            if self.fail_flush {
                Err(std::io::Error::other("flush failed"))
            } else {
                Ok(())
            }
        }
    }

    let source =
        "use io\n@main\n    \"ready\" -> io.write\n    \" now\" -> io.show\n    io.flush\n";
    let module = parse(source).unwrap();
    check(&module).unwrap();
    let root = temporary_project_root();
    let mut output = FlushTrackingWriter::default();
    run_in(&module, Cursor::new([]), &mut output, &root).unwrap();
    assert!(output.flushed);
    assert_eq!(output.bytes, b"ready now\n");

    let mut failing_output = FlushTrackingWriter {
        fail_flush: true,
        ..FlushTrackingWriter::default()
    };
    let error = run_in(&module, Cursor::new([]), &mut failing_output, &root).unwrap_err();
    assert!(error.message.contains("cannot flush stdout: flush failed"));

    let write_source = parse("use io\n@main\n    \"raw\" -> io.write\n").unwrap();
    check(&write_source).unwrap();
    let mut failing_writer = FlushTrackingWriter {
        fail_write: true,
        ..FlushTrackingWriter::default()
    };
    let error = run_in(&write_source, Cursor::new([]), &mut failing_writer, &root).unwrap_err();
    assert!(error.message.contains("cannot write stdout: write failed"));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn writes_errors_to_a_separate_stderr_stream() {
    let source = "use io\n@main\n    \"normal\" -> io.show\n    \"problem\" -> io.show_error\n";
    let module = parse(source).unwrap();
    check(&module).unwrap();
    let root = temporary_project_root();
    let mut output = Vec::new();
    let mut error_output = Vec::new();
    run_in_with_process_and_args_and_stderr(
        &module,
        Cursor::new([]),
        &mut output,
        &mut error_output,
        &root,
        false,
        Vec::new(),
    )
    .unwrap();
    assert_eq!(output, b"normal\n");
    assert_eq!(error_output, b"problem\n");

    struct FailingWriter;

    impl Write for FailingWriter {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::other("stderr failed"))
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    let error = run_in_with_process_and_args_and_stderr(
        &module,
        Cursor::new([]),
        Vec::new(),
        FailingWriter,
        &root,
        false,
        Vec::new(),
    )
    .unwrap_err();
    assert!(error.message.contains("cannot write stderr: stderr failed"));
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn checks_file_kind_and_path_component_apis() {
    let root = temporary_project_root();
    std::fs::create_dir(root.join("nested")).unwrap();
    std::fs::write(root.join("nested/file.tar.gz"), "data").unwrap();
    let source = "use fs\nuse io\nuse option\nuse result\n@main\n    \"nested\" -> fs.is_dir -> result.unwrap -> io.show\n    \"nested/file.tar.gz\" -> fs.is_file -> result.unwrap -> io.show\n    \"missing\" -> fs.is_file -> result.unwrap -> io.show\n    \"nested/file.tar.gz\" -> fs.parent -> option.unwrap -> io.show\n    \"nested/file.tar.gz\" -> fs.file_name -> option.unwrap -> io.show\n    \"nested/file.tar.gz\" -> fs.extension -> option.unwrap -> io.show\n    \"nested\" -> fs.join \"file.tar.gz\" -> io.show\n    \"/etc/passwd\" -> fs.is_file -> result.is_err -> io.show\n";
    let module = parse(source).unwrap();
    check(&module).unwrap();
    let mut output = Vec::new();
    run_in(&module, Cursor::new([]), &mut output, &root).unwrap();
    assert_eq!(
        String::from_utf8(output).unwrap(),
        format!(
            "true\ntrue\nfalse\nnested\nfile.tar.gz\ngz\n{}\ntrue\n",
            std::path::Path::new("nested").join("file.tar.gz").display()
        )
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn copies_renames_lists_and_removes_project_files_safely() {
    let source = "use fs\nuse io\nuse result\n@main\n    \"tree/branch\" -> fs.create_dir_all | fail error\n        error -> io.show -> back\n    \"hello\" -> fs.write \"tree/branch/a.txt\" | fail error\n        error -> io.show -> back\n    \"tree/branch/a.txt\" -> fs.copy \"tree/branch/b.txt\" | fail error\n        error -> io.show -> back\n    \"tree/branch/b.txt\" -> fs.rename \"tree/branch/c.txt\" | fail error\n        error -> io.show -> back\n    \"tree/branch/a.txt\" -> fs.metadata -> result.unwrap -> metadata\n    metadata.is_file -> io.show\n    metadata.is_dir -> io.show\n    metadata.size_bytes -> io.show\n    metadata.modified_ms -> modified\n    modified > 0 -> io.show\n    \"tree/branch\" -> fs.read_dir -> result.unwrap -> entries\n    entries -> io.show\n    \"tree/branch/a.txt\" -> fs.remove | fail error\n        error -> io.show -> back\n    \"tree\" -> fs.remove_dir_all | fail error\n        error -> io.show -> back\n    \"tree\" -> fs.exists | false -> io.show\n";
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(output, "true\nfalse\n5\ntrue\n[a.txt, c.txt]\nfalse\n");
}

#[test]
fn recursive_removal_and_directory_creation_cannot_escape_or_delete_root() {
    let root = temporary_project_root();
    let outside = temporary_project_root();
    std::fs::write(outside.join("preserve.txt"), "safe").unwrap();

    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        symlink(&outside, root.join("escape")).unwrap();
    }

    let escape_path = if cfg!(unix) {
        "escape/created"
    } else {
        "../escape/created"
    };
    let source = format!(
        "use fs\nuse io\n@main\n    \"{escape_path}\" -> fs.create_dir_all | fail problem\n        problem -> io.show -> back\n    \".\" -> fs.remove_dir_all | fail problem\n        problem -> io.show -> back\n"
    );
    let module = parse(&source).unwrap();
    check(&module).unwrap();
    let mut output = Vec::new();
    run_in(&module, Cursor::new([]), &mut output, &root).unwrap();
    assert_eq!(
        String::from_utf8(output).unwrap(),
        "file path must remain inside the project root\nrefusing to recursively remove the project root\n"
    );
    assert!(root.exists());
    assert_eq!(
        std::fs::read_to_string(outside.join("preserve.txt")).unwrap(),
        "safe"
    );
    std::fs::remove_dir_all(root).unwrap();
    std::fs::remove_dir_all(outside).unwrap();
}

#[cfg(unix)]
#[test]
fn directory_listing_reports_non_utf8_names_instead_of_lossy_values() {
    use std::os::unix::ffi::OsStringExt;

    let root = temporary_project_root();
    let invalid_name = std::ffi::OsString::from_vec(vec![b'f', 0xff]);
    std::fs::write(root.join(invalid_name), "data").unwrap();
    let source =
        "use fs\nuse io\nuse result\n@main\n    \".\" -> fs.read_dir -> result.is_err -> io.show\n";
    let module = parse(source).unwrap();
    check(&module).unwrap();
    let mut output = Vec::new();
    run_in(&module, Cursor::new([]), &mut output, &root).unwrap();
    assert_eq!(String::from_utf8(output).unwrap(), "true\n");
    std::fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn copy_rename_and_recursive_remove_reject_symlink_paths_outside_root() {
    use std::os::unix::fs::symlink;

    let root = temporary_project_root();
    let outside = temporary_project_root();
    let outside_file = outside.join("preserve.txt");
    std::fs::write(&outside_file, "safe").unwrap();
    std::fs::write(root.join("source.txt"), "source").unwrap();
    symlink(&outside, root.join("escape")).unwrap();

    let source = "use fs\nuse io\n@main\n    \"source.txt\" -> fs.copy \"escape/copied.txt\" | fail problem\n        problem -> io.show -> back\n    \"source.txt\" -> fs.rename \"escape/renamed.txt\" | fail problem\n        problem -> io.show -> back\n    \"escape\" -> fs.remove_dir_all | fail problem\n        problem -> io.show -> back\n";
    let module = parse(source).unwrap();
    check(&module).unwrap();
    let mut output = Vec::new();
    run_in(&module, Cursor::new([]), &mut output, &root).unwrap();
    assert_eq!(
        String::from_utf8(output).unwrap(),
        "file path must remain inside the project root\nfile path must remain inside the project root\nfile path must remain inside the project root\n"
    );
    assert_eq!(std::fs::read_to_string(outside_file).unwrap(), "safe");
    assert_eq!(
        std::fs::read_to_string(root.join("source.txt")).unwrap(),
        "source"
    );
    std::fs::remove_dir_all(root).unwrap();
    std::fs::remove_dir_all(outside).unwrap();
}

#[test]
fn runs_the_file_metadata_example() {
    let source = include_str!("../examples/phase2/23-file-metadata.flow");
    let module = parse(source).unwrap();
    check(&module).unwrap();
    let example_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("examples/phase2/23-file-metadata.flow");
    let root = example_path.parent().unwrap();
    let mut output = Vec::new();
    run_in(&module, Cursor::new([]), &mut output, root).unwrap();
    let output = String::from_utf8(output).unwrap();
    let lines = output.lines().collect::<Vec<_>>();
    assert_eq!(lines[0], "true");
    assert_eq!(
        lines[1].parse::<u64>().unwrap(),
        std::fs::metadata(example_path).unwrap().len()
    );
    assert!(lines[2].parse::<i64>().unwrap() > 0);
}

#[test]
fn returns_errors_for_non_utf8_stdin_and_files() {
    let source = "use fs\nuse io\n@main\n    io.ask | \"stdin is not UTF-8\" -> io.show\n    \"invalid-utf8.txt\" -> fs.read | \"file is not UTF-8\" -> io.show\n";
    let module = parse(source).unwrap();
    check(&module).unwrap();
    let root = temporary_project_root();
    std::fs::write(root.join("invalid-utf8.txt"), [0xff, 0xfe]).unwrap();
    let mut output = Vec::new();
    run_in(&module, Cursor::new([0xff, 0xfe]), &mut output, &root).unwrap();
    assert_eq!(
        String::from_utf8(output).unwrap(),
        "stdin is not UTF-8\nfile is not UTF-8\n"
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn handles_eof_and_unicode_split_semantics() {
    let source = "use collections\nuse io\nuse text\n@main\n    io.ask | \"eof\" -> io.show\n    \"a,,b,\" -> text.split \",\" -> pieces\n    pieces -> text.join \"|\" -> io.show\n    \"😀a\" -> text.split \"\" -> chars\n    chars -> text.join \"-\" -> io.show\n    \"😀a\" -> collections.count -> io.show\n    \"\" -> text.split \",\" -> empty\n    empty -> collections.count -> io.show\n";
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(output, "eof\na||b|\n😀-a\n2\n0\n");
}

#[test]
fn evaluates_system_clock_and_zero_duration_wait() {
    let source = "use io\nuse sys\n@main\n    0 -> sys.wait\n    sys.now -> io.show\n";
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    let timestamp = output.trim().parse::<i64>().unwrap();
    assert!(timestamp > 0);
}

#[test]
fn returns_the_compiled_target_os_name() {
    let source = "use io\nuse sys\n@main\n    sys.target_os -> io.show\n";
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(
        output,
        format!("{}\n", std::env::consts::OS),
        "sys.target_os must report the OS the FlowCode runtime was compiled for"
    );
}

#[test]
fn exposes_explicit_cli_arguments_as_strings() {
    let source = "use io\nuse sys\n@main\n    sys.args -> io.show\n";
    let module = parse(source).unwrap();
    check(&module).unwrap();
    let root = temporary_project_root();
    let mut output = Vec::new();
    run_in_with_process_and_args(
        &module,
        Cursor::new(Vec::new()),
        &mut output,
        &root,
        false,
        vec![
            "first".to_owned(),
            "two words".to_owned(),
            "--literal".to_owned(),
        ],
    )
    .unwrap();
    std::fs::remove_dir_all(root).unwrap();
    assert_eq!(
        String::from_utf8(output).unwrap(),
        "[first, two words, --literal]\n"
    );
}

#[test]
fn rejects_system_wait_outside_supported_duration_range() {
    for source in [
        "use sys\n@main\n    -1 -> sys.wait\n",
        "use sys\n@main\n    2147483648 -> sys.wait\n",
    ] {
        let module = parse(source).unwrap();
        check(&module).unwrap();
        let root = temporary_project_root();
        let error = run_in(&module, Cursor::new(Vec::new()), Vec::new(), &root).unwrap_err();
        std::fs::remove_dir_all(root).unwrap();
        assert!(
            error
                .message
                .contains("sys.wait duration is outside supported range")
        );
    }
}

#[test]
fn handles_conversion_and_math_errors_through_fallbacks() {
    let source = "use convert\nuse io\nuse math\n@main\n    \"not a float\" -> convert.to_float | 99.0 -> io.show\n    -9223372036854775807 - 1 -> math.abs | 99 -> io.show\n    1e30 -> math.round | 99 -> io.show\n";
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(output, "99\n99\n99\n");
}

#[test]
fn rejects_checked_integer_overflow_at_runtime() {
    let module =
        parse("@main\n    9223372036854775807 -> limit\n    limit + 1 -> value\n").unwrap();
    check(&module).unwrap();
    let root = temporary_project_root();
    let error = run_in(&module, Cursor::new(Vec::new()), Vec::new(), &root).unwrap_err();
    std::fs::remove_dir_all(root).unwrap();
    assert!(error.message.contains("integer overflow"));
    assert_eq!(error.position.line, 3);
}

#[test]
fn rejects_dynamic_integer_division_by_zero_at_runtime() {
    let module = parse("@main\n    0 -> denominator\n    1 / denominator -> value\n").unwrap();
    check(&module).unwrap();
    let root = temporary_project_root();
    let error = run_in(&module, Cursor::new(Vec::new()), Vec::new(), &root).unwrap_err();
    std::fs::remove_dir_all(root).unwrap();
    assert!(error.message.contains("integer division by zero"));
    assert_eq!(error.position.line, 3);
}

#[test]
fn enforces_the_function_recursion_limit() {
    let source = "@recur value:int\n    value == 0\n        yes ->\n            0 -> back\n        no ->\n            value - 1 -> recur -> back\n@main\n    300 -> recur -> result\n";
    let module = parse(source).unwrap();
    check(&module).unwrap();
    let root = temporary_project_root();
    let error = run_in(&module, Cursor::new(Vec::new()), Vec::new(), &root).unwrap_err();
    std::fs::remove_dir_all(root).unwrap();
    assert!(error.message.contains("maximum function call depth (256)"));
}

#[test]
fn prevents_file_access_outside_the_project_root() {
    let source = "use fs\nuse io\n@main\n    \"../Cargo.toml\" -> fs.read | fail problem\n        problem -> io.show\n        \"blocked\" -> back\n    -> io.show\n";
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(
        output,
        "file path must remain inside the project root\nblocked\n"
    );
}

#[test]
fn prevents_file_writes_outside_the_project_root() {
    let root = temporary_project_root();
    let outside_file = root.parent().unwrap().join(format!(
        "{}-outside.txt",
        root.file_name().unwrap().to_string_lossy()
    ));
    std::fs::write(&outside_file, "original").unwrap();

    let path = format!("../{}", outside_file.file_name().unwrap().to_string_lossy());
    let source = format!(
        "use fs\nuse io\n@main\n    \"changed\" -> fs.write \"{path}\" | fail problem\n        problem.message -> io.show -> back\n"
    );
    let module = parse(&source).unwrap();
    check(&module).unwrap();
    let mut output = Vec::new();
    run_in(&module, Cursor::new(Vec::new()), &mut output, &root).unwrap();

    assert_eq!(std::fs::read_to_string(&outside_file).unwrap(), "original");
    assert_eq!(
        String::from_utf8(output).unwrap(),
        "file path must remain inside the project root\n"
    );
    std::fs::remove_file(outside_file).unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn prevents_file_writes_through_symlinks_outside_the_project_root() {
    use std::os::unix::fs::symlink;

    let root = temporary_project_root();
    let outside = temporary_project_root();
    let outside_file = outside.join("outside.txt");
    std::fs::write(&outside_file, "original").unwrap();
    symlink(&outside_file, root.join("link.txt")).unwrap();

    let source = "use fs\n@main\n    \"changed\" -> fs.write \"link.txt\" -> result\n";
    let module = parse(source).unwrap();
    check(&module).unwrap();
    run_in(&module, Cursor::new(Vec::new()), Vec::new(), &root).unwrap();

    assert_eq!(std::fs::read_to_string(outside_file).unwrap(), "original");
    std::fs::remove_dir_all(root).unwrap();
    std::fs::remove_dir_all(outside).unwrap();
}

#[test]
fn sys_run_requires_capability_and_captures_output_without_a_shell() {
    let source = "use io\nuse sys\n@empty_output\n    ProcessOutput 0 \"\" \"\" -> back\n@main\n    [\"/usr/bin/printf\", \"%s\", \"literal; text\"] -> sys.run | fail problem\n        problem.message -> io.show\n        empty_output -> back\n    -> output\n    output.stdout -> io.show\n    output.status -> io.show\n";
    let module = parse(source).unwrap();
    check(&module).unwrap();

    let denied_root = temporary_project_root();
    let mut denied_output = Vec::new();
    run_in_with_process(
        &module,
        Cursor::new(Vec::new()),
        &mut denied_output,
        &denied_root,
        false,
    )
    .unwrap();
    std::fs::remove_dir_all(denied_root).unwrap();
    assert_eq!(
        String::from_utf8(denied_output).unwrap(),
        "run FlowCode with --allow-process to enable sys.run\n\n0\n"
    );

    let allowed_root = temporary_project_root();
    let mut allowed_output = Vec::new();
    run_in_with_process(
        &module,
        Cursor::new(Vec::new()),
        &mut allowed_output,
        &allowed_root,
        true,
    )
    .unwrap();
    std::fs::remove_dir_all(allowed_root).unwrap();
    assert_eq!(
        String::from_utf8(allowed_output).unwrap(),
        "literal; text\n0\n"
    );
}

#[test]
fn sys_run_reports_spawn_errors_through_the_failure_handler() {
    let source = "use io\nuse sys\n@empty_output\n    ProcessOutput 0 \"\" \"\" -> back\n@main\n    [\"/flowcode-test-command-that-does-not-exist\"] -> sys.run | fail problem\n        \"spawn failed\" -> io.show\n        empty_output -> back\n";
    let module = parse(source).unwrap();
    check(&module).unwrap();
    let root = temporary_project_root();
    let mut output = Vec::new();
    run_in_with_process(&module, Cursor::new(Vec::new()), &mut output, &root, true).unwrap();
    std::fs::remove_dir_all(root).unwrap();
    assert_eq!(String::from_utf8(output).unwrap(), "spawn failed\n");
}

#[test]
fn sys_run_returns_nonzero_exit_status_as_process_output() {
    let source = "use io\nuse sys\n@empty_output\n    ProcessOutput 0 \"\" \"\" -> back\n@main\n    [\"/usr/bin/false\"] -> sys.run | fail problem\n        \"spawn failed\" -> io.show\n        empty_output -> back\n    -> output\n    output.status -> io.show\n";
    let module = parse(source).unwrap();
    check(&module).unwrap();
    let root = temporary_project_root();
    let mut output = Vec::new();
    run_in_with_process(&module, Cursor::new(Vec::new()), &mut output, &root, true).unwrap();
    std::fs::remove_dir_all(root).unwrap();
    assert_eq!(String::from_utf8(output).unwrap(), "1\n");
}

#[test]
fn sys_run_captures_stderr_for_nonzero_exit_status() {
    let source = "use io\nuse sys\n@empty_output\n    ProcessOutput 0 \"\" \"\" -> back\n@main\n    [\"/usr/bin/ls\", \"flowcode-missing-file-for-stderr-test\"] -> sys.run | fail problem\n        \"spawn failed\" -> io.show\n        empty_output -> back\n    -> output\n    output.status -> io.show\n    output.stderr -> io.show\n";
    let module = parse(source).unwrap();
    check(&module).unwrap();
    let root = temporary_project_root();
    let mut output = Vec::new();
    run_in_with_process(&module, Cursor::new(Vec::new()), &mut output, &root, true).unwrap();
    std::fs::remove_dir_all(root).unwrap();
    let output = String::from_utf8(output).unwrap();
    assert!(output.starts_with("2\n"));
    assert!(output.contains("flowcode-missing-file-for-stderr-test"));
}

#[test]
fn unwraps_present_options_and_successful_results() {
    let (result, output) = run_source(include_str!(
        "../examples/phase2/16-option-result-unwrap.flow"
    ));
    assert_eq!(result, Ok(()));
    assert_eq!(output, "11\n5\n");
}

#[test]
fn option_unwrap_reports_a_positioned_error_for_none() {
    let source = "use collections\nuse option\n@main\n    [7] -> collections.find 9 -> option.unwrap -> unreachable\n";
    let (result, _) = run_source(source);
    let error = result.unwrap_err();
    assert!(error.contains("option.unwrap called on None"));
    assert!(error.contains("at 4:"));
}

#[test]
fn result_unwrap_reports_a_positioned_error_for_err() {
    let source = "use io\nuse math\nuse result\n@main\n    10 -> math.clamp 5 0 -> result.unwrap -> io.show\n";
    let (result, _) = run_source(source);
    let error = result.unwrap_err();
    assert!(error.contains("result.unwrap called on Err:"));
    assert!(error.contains("RangeError"));
    assert!(error.contains("at 5:"));
}

#[test]
fn option_and_result_expect_example_returns_success_values() {
    let (result, output) = run_source(include_str!(
        "../examples/phase2/17-option-result-custom-errors.flow"
    ));
    assert_eq!(result, Ok(()));
    assert_eq!(output, "17\n6\n");

    let source = "use collections\nuse option\n@main\n    [] -> collections.add 1 -> collections.find 2 -> option.expect \"user record missing\" -> unreachable\n";
    let (result, _) = run_source(source);
    let error = result.unwrap_err();
    assert!(error.contains("option.expect failed: user record missing"));
    assert!(error.contains("at 4:"));
}

#[test]
fn result_expect_returns_ok_value_and_uses_custom_failure_message() {
    let source = "use io\nuse math\nuse result\n@main\n    5 -> math.clamp 0 10 -> result.expect \"range invalid\" -> io.show\n";
    let (result, output) = run_source(source);
    assert_eq!(result, Ok(()));
    assert_eq!(output, "5\n");

    let source = "use math\nuse result\n@main\n    10 -> math.clamp 5 0 -> result.expect \"range configuration is invalid\" -> unreachable\n";
    let (result, _) = run_source(source);
    let error = result.unwrap_err();
    assert!(error.contains("result.expect failed: range configuration is invalid"));
    assert!(error.contains("RangeError"));
    assert!(error.contains("at 4:"));
}
