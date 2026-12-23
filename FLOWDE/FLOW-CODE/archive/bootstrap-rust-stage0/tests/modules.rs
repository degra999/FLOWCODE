use std::fs;
use std::io::Cursor;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use flowcode::checker::{check, check_with_warnings};
use flowcode::modules::load_project;
use flowcode::runtime::run_in;

static NEXT_DIRECTORY: AtomicUsize = AtomicUsize::new(0);

struct Project(PathBuf);

impl Project {
    fn new() -> Self {
        let id = NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("flowcode-modules-{}-{id}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn write(&self, name: &str, source: &str) {
        fs::write(self.0.join(name), source).unwrap();
    }

    fn entry(&self) -> PathBuf {
        self.0.join("main.flow")
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn links_local_functions_and_module_scoped_standard_imports() {
    let project = Project::new();
    project.write(
        "main.flow",
        "use helpers\nuse io\n@main\n    4 -> helpers.twice -> io.show\n",
    );
    project.write(
        "helpers.flow",
        "use io\n@twice n:int\n    n * 2 -> back\n@announce value:int\n    value -> io.show\n",
    );

    let loaded = load_project(project.entry()).unwrap();
    check(&loaded.module).unwrap();
    let mut output = Vec::new();
    run_in(&loaded.module, Cursor::new([]), &mut output, &project.0).unwrap();
    assert_eq!(output, b"8\n");
}

#[test]
fn links_aliased_local_and_standard_module_imports() {
    let project = Project::new();
    project.write(
        "main.flow",
        "use helpers as h\nuse io as console\n@main\n    4 -> h.twice -> console.show\n",
    );
    project.write(
        "helpers.flow",
        "use io as console\n@twice n:int\n    n * 2 -> back\n@announce value:int\n    value -> console.show\n",
    );

    let loaded = load_project(project.entry()).unwrap();
    check(&loaded.module).unwrap();
    let mut output = Vec::new();
    run_in(&loaded.module, Cursor::new([]), &mut output, &project.0).unwrap();
    assert_eq!(output, b"8\n");
}

#[test]
fn does_not_warn_when_namespaced_unit_function_returns() {
    let project = Project::new();
    project.write(
        "main.flow",
        "use helpers\n@main\n    4 -> helpers.announce\n",
    );
    project.write(
        "helpers.flow",
        "use io\n@announce value:int\n    value -> io.show\n",
    );

    let loaded = load_project(project.entry()).unwrap();
    assert!(check_with_warnings(&loaded.module).unwrap().is_empty());
}

#[test]
fn links_imported_functions_used_as_lazy_fallbacks() {
    let project = Project::new();
    project.write(
        "main.flow",
        "use collections\nuse helpers\nuse io\n@main\n    [] -> collections.add 1 -> collections.find 2 | call helpers.recover -> io.show\n",
    );
    project.write("helpers.flow", "@recover\n    77 -> back\n");

    let loaded = load_project(project.entry()).unwrap();
    check(&loaded.module).unwrap();
    let mut output = Vec::new();
    run_in(&loaded.module, Cursor::new([]), &mut output, &project.0).unwrap();
    assert_eq!(output, b"77\n");
}

#[test]
fn links_imported_functions_used_as_filter_predicates() {
    let project = Project::new();
    project.write(
        "main.flow",
        "use helpers\nuse io\n@main\n    [1, 2, 3] | filter call helpers.above 1 -> selected\n    selected | map call helpers.scale 2 -> scaled\n    scaled | filter_map call helpers.lookup -> found\n    found -> io.show\n",
    );
    project.write(
        "helpers.flow",
        "use collections\n@above value:int minimum:int\n    value > minimum -> back\n@scale value:int factor:int\n    value * factor -> back\n@lookup value:int\n    [4] -> collections.find value -> back\n",
    );

    let loaded = load_project(project.entry()).unwrap();
    check(&loaded.module).unwrap();
    let mut output = Vec::new();
    run_in(&loaded.module, Cursor::new([]), &mut output, &project.0).unwrap();
    assert_eq!(output, b"[4]\n");
}

#[test]
fn links_imported_functions_used_as_for_each_actions() {
    let project = Project::new();
    project.write(
        "main.flow",
        "use helpers\n@main\n    [3, 1, 2] | for_each call helpers.announce \"item=\"\n",
    );
    project.write(
        "helpers.flow",
        "use io\n@announce value:int label:string\n    \"$label$value\" -> io.show\n",
    );

    let loaded = load_project(project.entry()).unwrap();
    assert!(check_with_warnings(&loaded.module).unwrap().is_empty());
    let mut output = Vec::new();
    run_in(&loaded.module, Cursor::new([]), &mut output, &project.0).unwrap();
    assert_eq!(output, b"item=3\nitem=1\nitem=2\n");
}

#[test]
fn links_imported_functions_used_as_fold_reducers() {
    let project = Project::new();
    project.write(
        "main.flow",
        "use helpers\nuse io\n@main\n    [3, 1, 2] | fold call helpers.add 0 -> total\n    total -> io.show\n",
    );
    project.write(
        "helpers.flow",
        "@add total:int value:int\n    total + value -> back\n",
    );

    let loaded = load_project(project.entry()).unwrap();
    assert!(check_with_warnings(&loaded.module).unwrap().is_empty());
    let mut output = Vec::new();
    run_in(&loaded.module, Cursor::new([]), &mut output, &project.0).unwrap();
    assert_eq!(output, b"6\n");
}

#[test]
fn cli_runs_a_project_with_local_modules() {
    let project = Project::new();
    project.write(
        "main.flow",
        "use helpers\nuse io\n@main\n    5 -> helpers.double -> io.show\n",
    );
    project.write("helpers.flow", "@double n:int\n    n * 2 -> back\n");

    let output = Command::new(env!("CARGO_BIN_EXE_flowcode"))
        .arg("run")
        .arg(project.entry())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.stdout, b"10\n");
}

#[test]
fn cli_points_type_errors_to_the_imported_source_file() {
    let project = Project::new();
    project.write(
        "main.flow",
        "use helpers\n@main\n    2 -> helpers.bad -> value\n",
    );
    project.write("helpers.flow", "@bad value:int\n    value + true -> back\n");

    let output = Command::new(env!("CARGO_BIN_EXE_flowcode"))
        .arg("check")
        .arg(project.entry())
        .output()
        .unwrap();
    assert!(!output.status.success());
    let diagnostics = String::from_utf8(output.stderr).unwrap();
    assert!(diagnostics.contains("helpers.flow:2:5"), "{diagnostics}");
    assert!(
        diagnostics.contains("2 |     value + true -> back"),
        "{diagnostics}"
    );
    assert!(diagnostics.contains("  |     ^"), "{diagnostics}");
}

#[test]
fn cli_points_runtime_errors_to_the_imported_source_file() {
    let project = Project::new();
    project.write(
        "main.flow",
        "use helpers\n@main\n    0 -> helpers.divide -> value\n",
    );
    project.write(
        "helpers.flow",
        "@divide divisor:int\n    10 / divisor -> back\n",
    );

    let output = Command::new(env!("CARGO_BIN_EXE_flowcode"))
        .arg("run")
        .arg(project.entry())
        .output()
        .unwrap();
    assert!(!output.status.success());
    let diagnostics = String::from_utf8(output.stderr).unwrap();
    assert!(diagnostics.contains("helpers.flow:2:5"), "{diagnostics}");
    assert!(
        diagnostics.contains("2 |     10 / divisor -> back"),
        "{diagnostics}"
    );
    assert!(diagnostics.contains("  |     ^"), "{diagnostics}");
}

#[test]
fn cli_renders_parser_errors_with_a_source_snippet() {
    let project = Project::new();
    project.write("main.flow", "@main\n    1 -> value\n  invalid\n");

    let output = Command::new(env!("CARGO_BIN_EXE_flowcode"))
        .arg("check")
        .arg(project.entry())
        .output()
        .unwrap();
    assert!(!output.status.success());
    let diagnostics = String::from_utf8(output.stderr).unwrap();
    assert!(diagnostics.contains("main.flow:3:1"), "{diagnostics}");
    assert!(diagnostics.contains("3 |   invalid"), "{diagnostics}");
    assert!(diagnostics.contains("  | ^"), "{diagnostics}");
}

#[test]
fn links_public_struct_constructors_and_local_struct_types() {
    let project = Project::new();
    project.write(
        "main.flow",
        "use geometry\nuse io\n@main\n    geometry.Point 7 -> point\n    point.x -> io.show\n",
    );
    project.write(
        "geometry.flow",
        "#Point\n    x:int\n@make x:int\n    Point x -> back\n",
    );

    let loaded = load_project(project.entry()).unwrap();
    check(&loaded.module).unwrap();
    let mut output = Vec::new();
    run_in(&loaded.module, Cursor::new([]), &mut output, &project.0).unwrap();
    assert_eq!(output, b"7\n");
}

#[test]
fn module_main_names_are_qualified_and_do_not_conflict_with_the_entry_point() {
    let project = Project::new();
    project.write(
        "main.flow",
        "use helpers\nuse io\n@main\n    helpers.main -> io.show\n",
    );
    project.write("helpers.flow", "@main\n    42 -> back\n");

    let loaded = load_project(project.entry()).unwrap();
    check(&loaded.module).unwrap();
    let mut output = Vec::new();
    run_in(&loaded.module, Cursor::new([]), &mut output, &project.0).unwrap();
    assert_eq!(output, b"42\n");
}

#[test]
fn rejects_private_members_and_missing_local_modules() {
    let project = Project::new();
    project.write(
        "main.flow",
        "use helpers\n@main\n    helpers._hidden -> value\n",
    );
    project.write("helpers.flow", "@_hidden\n    1 -> back\n");

    let error = load_project(project.entry()).unwrap_err();
    assert!(error.contains("no public member `_hidden`"));

    project.write("main.flow", "use missing\n@main\n    1 -> value\n");
    let error = load_project(project.entry()).unwrap_err();
    assert!(error.contains("cannot resolve local module `missing`"));

    project.write("main.flow", "use helpers\n@main\n    1 -> io.show\n");
    project.write(
        "helpers.flow",
        "use io\n@print value:int\n    value -> io.show\n",
    );
    let error = load_project(project.entry()).unwrap_err();
    assert!(error.contains("module `io` must be imported with `use io`"));
}

#[test]
fn rejects_root_parent_and_current_module_paths() {
    let project = Project::new();
    for path in ["root", "parent", "self"] {
        project.write("main.flow", &format!("use {path}\n@main\n    1 -> value\n"));
        let error = load_project(project.entry()).unwrap_err();
        assert!(
            error.contains("cannot resolve local module"),
            "unsupported module path {path} should fail clearly: {error}"
        );
    }
}

#[test]
fn rejects_cycles_and_symlinks_that_escape_the_project_root() {
    let project = Project::new();
    project.write("main.flow", "use first\n@main\n    1 -> value\n");
    project.write("first.flow", "use main\n@first\n    1 -> back\n");
    let error = load_project(project.entry()).unwrap_err();
    assert!(error.contains("cyclic module import"));

    #[cfg(unix)]
    {
        let outside =
            std::env::temp_dir().join(format!("flowcode-outside-module-{}", std::process::id()));
        fs::write(&outside, "@outside\n    1 -> back\n").unwrap();
        std::os::unix::fs::symlink(&outside, project.0.join("escape.flow")).unwrap();
        project.write("main.flow", "use escape\n@main\n    1 -> value\n");
        let error = load_project(project.entry()).unwrap_err();
        assert!(error.contains("resolves outside the project root"));
        fs::remove_file(outside).unwrap();
    }
}
