use std::fs;
use std::path::PathBuf;

use flowcode::checker::check;
use flowcode::parser::parse;

#[test]
fn all_phase_one_examples_parse_and_type_check() {
    let examples = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/phase1");
    let mut files = fs::read_dir(&examples)
        .expect("phase 1 example directory should exist")
        .map(|entry| entry.expect("directory entry").path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "flow")
        })
        .collect::<Vec<_>>();
    files.sort();

    assert_eq!(files.len(), 11, "phase 1 requires eleven starter examples");
    for path in files {
        let source = fs::read_to_string(&path).expect("example should be readable");
        let module = parse(&source).unwrap_or_else(|error| {
            panic!("{} failed to parse: {error}", path.display());
        });
        assert!(
            !module.functions.is_empty(),
            "{} should contain a function",
            path.display()
        );
        check(&module).unwrap_or_else(|error| {
            panic!("{} failed type checking: {error}", path.display());
        });
    }
}

#[test]
fn all_phase_two_examples_parse_and_type_check() {
    let examples = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/phase2");
    let mut files = fs::read_dir(&examples)
        .expect("phase 2 example directory should exist")
        .map(|entry| entry.expect("directory entry").path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "flow")
        })
        .collect::<Vec<_>>();
    files.sort();

    assert_eq!(
        files.len(),
        48,
        "phase 2 should contain 48 top-level examples"
    );
    for path in files {
        let source = fs::read_to_string(&path).expect("example should be readable");
        let module = parse(&source).unwrap_or_else(|error| {
            panic!("{} failed to parse: {error}", path.display());
        });
        check(&module).unwrap_or_else(|error| {
            panic!("{} failed type checking: {error}", path.display());
        });
    }

    let alias_entry = examples.join("50-module-import-alias/main.flow");
    flowcode::compiler::check_project(&alias_entry).unwrap_or_else(|error| {
        panic!("{} failed project checking: {error}", alias_entry.display());
    });
}

#[test]
fn deferred_standard_library_apis_are_rejected_by_checker() {
    let cases = [
        (
            "use collections\n@main\n    [1, 2] -> collections.enumerate\n",
            "enumerate",
        ),
        (
            "use collections\n@main\n    collections.zip [1] [2]\n",
            "zip",
        ),
        ("use fs\n@main\n    \"a.txt\" -> fs.open\n", "open"),
        ("use sys\n@main\n    \"PATH\" -> sys.env\n", "env"),
        ("use net\n@main\n    8080 -> net.tcp_listen\n", "tcp_listen"),
        ("use thread\n@main\n    thread.spawn\n", "thread"),
    ];
    for (source, label) in cases {
        let module = parse(source).unwrap_or_else(|error| {
            panic!("deferred case `{label}` should parse so checker rejects it cleanly: {error}");
        });
        assert!(
            check(&module).is_err(),
            "deferred API `{label}` must be rejected by the type checker"
        );
    }
}
