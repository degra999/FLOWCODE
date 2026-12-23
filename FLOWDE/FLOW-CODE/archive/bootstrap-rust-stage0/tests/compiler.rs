use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use flowcode::compiler::{Backend, FrontendError, check_project, compile};

static NEXT_PROJECT: AtomicUsize = AtomicUsize::new(0);

struct Project(PathBuf);

impl Project {
    fn new() -> Self {
        let id = NEXT_PROJECT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "flowcode-compiler-test-{}-{id}",
            std::process::id()
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn write(&self, name: &str, source: &str) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, source).unwrap();
        path
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn shared_frontend_loads_modules_checks_types_and_retains_sources_and_warnings() {
    let project = Project::new();
    let entry = project.write(
        "main.flow",
        "use helpers\nuse io\n@main\n    2 -> helpers.double -> io.show\n    1 -> unused\n",
    );
    project.write("helpers.flow", "@double value:int\n    value * 2 -> back\n");

    let checked = check_project(entry).unwrap();
    assert_eq!(checked.sources().len(), 2);
    assert!(
        checked
            .warnings()
            .iter()
            .any(|warning| warning.message == "variable `unused` is never read")
    );
}

#[test]
fn shared_frontend_reports_type_errors_with_source_positions() {
    let project = Project::new();
    let entry = project.write("main.flow", "@main\n    true + 1 -> invalid\n");

    let FrontendError::Type { error, sources } = check_project(entry).unwrap_err() else {
        panic!("expected a type-check error");
    };
    assert!(
        error
            .message
            .contains("arithmetic requires numeric operands")
    );
    assert_eq!(error.position.line, 2);
    assert_eq!(sources.len(), 1);
}

#[test]
fn experimental_backend_compiles_checked_subset_and_runs_artifact() {
    let project = Project::new();
    let entry = project.write(
        "main.flow",
        "use io\n@main\n    0 -> set total\n    loop 128\n        total + 1 -> total\n    total -> io.show\n",
    );
    let checked = check_project(entry).unwrap();
    let artifact = compile(&checked, Backend::ExperimentalBytecode).unwrap();
    assert_eq!(artifact.backend(), Backend::ExperimentalBytecode);

    let mut output = Vec::new();
    artifact.run(&mut output).unwrap();
    assert_eq!(output, b"128\n");
}

#[test]
fn experimental_backend_rejects_unsupported_syntax_with_source_position() {
    let project = Project::new();
    let entry = project.write(
        "main.flow",
        "use io\n@main\n    true\n        yes ->\n            1 -> io.show\n",
    );
    let checked = check_project(entry).unwrap();

    let error = compile(&checked, Backend::ExperimentalBytecode).unwrap_err();
    assert_eq!(error.backend, Backend::ExperimentalBytecode);
    assert!(error.message.contains("does not support conditionals"));
    assert_eq!(error.position.line, 3);
}
