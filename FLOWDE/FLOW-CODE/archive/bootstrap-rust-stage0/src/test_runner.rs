use std::fmt::Write as _;
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use crate::compiler::{self, FrontendError};
use crate::diagnostics::SourceFile;
use crate::parser::{Expression, FunctionDecl, Module, Statement};

static TEST_DIR_COUNTER: AtomicUsize = AtomicUsize::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TestBackend {
    Interpreter,
    BytecodeV1,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExpectedOutcome {
    Pass,
    CompileError(Option<String>),
    RuntimeError(Option<String>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestOptions {
    pub filter: Option<String>,
    pub backend: TestBackend,
    pub allow_process: bool,
    pub json: bool,
}

impl Default for TestOptions {
    fn default() -> Self {
        Self {
            filter: None,
            backend: TestBackend::BytecodeV1,
            allow_process: false,
            json: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TestStatus {
    Passed,
    Failed,
    Skipped,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestCaseResult {
    pub file: PathBuf,
    pub name: String,
    pub status: TestStatus,
    pub duration_ms: u64,
    pub message: Option<String>,
    pub stdout: String,
    pub stderr: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestSuiteReport {
    pub passed: usize,
    pub failed: usize,
    pub skipped: usize,
    pub results: Vec<TestCaseResult>,
}

impl TestSuiteReport {
    pub fn is_ok(&self) -> bool {
        self.failed == 0
    }
}

struct TempSandbox {
    path: PathBuf,
}

impl TempSandbox {
    fn new(label: &str) -> Result<Self, String> {
        let id = TEST_DIR_COUNTER.fetch_add(1, Ordering::Relaxed);
        let safe_label: String = label
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let path = std::env::temp_dir().join(format!(
            "flowcode_test_{}_{}_{}",
            std::process::id(),
            id,
            safe_label
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path)
            .map_err(|err| format!("failed to create isolated test dir {path:?}: {err}"))?;
        Ok(Self { path })
    }
}

impl Drop for TempSandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn is_test_filename(path: &Path) -> bool {
    if path.extension().and_then(|e| e.to_str()) != Some("flow") {
        return false;
    }
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    stem.starts_with("test_") || stem.ends_with("_test")
}

/// Discovers FlowCode test files (`test_*.flow` / `*_test.flow`, or a single explicit `.flow` file)
/// in deterministic sorted order.
pub fn discover_test_files(path: &Path) -> Result<Vec<PathBuf>, String> {
    if !path.exists() {
        return Err(format!("test path does not exist: {}", path.display()));
    }
    if path.is_file() {
        if path.extension().and_then(|e| e.to_str()) != Some("flow") {
            return Err(format!(
                "expected a .flow test file, got {}",
                path.display()
            ));
        }
        return Ok(vec![path.to_path_buf()]);
    }
    let mut files = Vec::new();
    collect_test_files(path, &mut files)?;
    files.sort();
    Ok(files)
}

fn collect_test_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .map_err(|err| format!("cannot read directory {}: {err}", dir.display()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| format!("cannot list directory {}: {err}", dir.display()))?;
    entries.sort_by_key(|e| e.path());
    for entry in entries {
        let path = entry.path();
        if path.is_dir() {
            let name = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or_default();
            if name == ".git" || name == "target" || name == "node_modules" {
                continue;
            }
            collect_test_files(&path, out)?;
        } else if is_test_filename(&path) {
            out.push(path);
        }
    }
    Ok(())
}

/// Runs all discovered zero-argument `#[test]` or `@test_*` functions in deterministic sorted order.
pub fn run_suite(path: &Path, options: &TestOptions) -> Result<TestSuiteReport, String> {
    let files = discover_test_files(path)?;
    let mut report = TestSuiteReport {
        passed: 0,
        failed: 0,
        skipped: 0,
        results: Vec::new(),
    };

    for file in files {
        let loaded = match crate::modules::load_project(&file) {
            Ok(loaded) => loaded,
            Err(err) => {
                report.failed += 1;
                report.results.push(TestCaseResult {
                    file,
                    name: "<load>".to_owned(),
                    status: TestStatus::Failed,
                    duration_ms: 0,
                    message: Some(err.to_string()),
                    stdout: String::new(),
                    stderr: String::new(),
                });
                continue;
            }
        };

        let mut test_fns: Vec<_> = loaded
            .module
            .functions
            .iter()
            .filter(|f| f.is_test || f.name.starts_with("test_"))
            .map(|f| (f.name.clone(), f.parameters.len()))
            .collect();
        test_fns.sort_by(|a, b| a.0.cmp(&b.0));

        for (fn_name, param_count) in test_fns {
            if let Some(ref filter) = options.filter {
                let full = format!("{}::{fn_name}", file.display());
                if !full.contains(filter.as_str()) && !fn_name.contains(filter.as_str()) {
                    report.skipped += 1;
                    report.results.push(TestCaseResult {
                        file: file.clone(),
                        name: fn_name,
                        status: TestStatus::Skipped,
                        duration_ms: 0,
                        message: None,
                        stdout: String::new(),
                        stderr: String::new(),
                    });
                    continue;
                }
            }

            if param_count != 0 {
                report.failed += 1;
                report.results.push(TestCaseResult {
                    file: file.clone(),
                    name: fn_name,
                    status: TestStatus::Failed,
                    duration_ms: 0,
                    message: Some(format!(
                        "test function must take 0 arguments (found {param_count})"
                    )),
                    stdout: String::new(),
                    stderr: String::new(),
                });
                continue;
            }

            let wrapped = wrap_module_with_main(&loaded.module, &fn_name);
            let sources = loaded.sources.clone();
            let result = execute_module(
                &file,
                &fn_name,
                wrapped,
                sources,
                options.backend,
                options.allow_process,
                ExpectedOutcome::Pass,
            );
            match result.status {
                TestStatus::Passed => report.passed += 1,
                TestStatus::Failed => report.failed += 1,
                TestStatus::Skipped => report.skipped += 1,
            }
            report.results.push(result);
        }
    }

    Ok(report)
}

/// Runs a single inline FlowCode source string with an explicit expected outcome.
/// Useful for verifying expected compile errors, runtime errors, and passing assertions.
pub fn run_source_with_expectation(
    source: &str,
    test_name: &str,
    backend: TestBackend,
    allow_process: bool,
    expected: ExpectedOutcome,
) -> TestCaseResult {
    let start = Instant::now();
    let file = PathBuf::from(format!("{test_name}.flow"));
    let module = match crate::parser::parse(source) {
        Ok(m) => m,
        Err(err) => {
            return match_compile_error(
                file,
                test_name.to_owned(),
                err.message,
                start.elapsed().as_millis() as u64,
                expected,
            );
        }
    };
    let sources = vec![SourceFile {
        path: file.clone(),
        text: source.to_owned(),
    }];
    execute_module(
        &file,
        test_name,
        module,
        sources,
        backend,
        allow_process,
        expected,
    )
}

fn wrap_module_with_main(module: &Module, target_fn: &str) -> Module {
    let mut wrapped = module.clone();
    wrapped.functions.retain(|f| f.name != "main");
    let pos = crate::lexer::Position {
        source_id: 0,
        line: 1,
        column: 1,
    };
    wrapped.functions.push(FunctionDecl {
        name: "main".to_owned(),
        parameters: Vec::new(),
        is_test: false,
        body: vec![Statement::Expression {
            expression: Expression::Call {
                callee: Box::new(Expression::Name(target_fn.to_owned())),
                arguments: Vec::new(),
            },
            position: pos,
        }],
    });
    wrapped
}

fn execute_module(
    file: &Path,
    name: &str,
    module: Module,
    sources: Vec<SourceFile>,
    backend: TestBackend,
    allow_process: bool,
    expected: ExpectedOutcome,
) -> TestCaseResult {
    let start = Instant::now();
    let checked = match compiler::check_module(module, sources) {
        Ok(checked) => checked,
        Err(FrontendError::Load(err)) => {
            return match_compile_error(
                file.to_path_buf(),
                name.to_owned(),
                err.to_string(),
                start.elapsed().as_millis() as u64,
                expected,
            );
        }
        Err(FrontendError::Type { error, .. }) => {
            return match_compile_error(
                file.to_path_buf(),
                name.to_owned(),
                format!(
                    "{} at {}:{}",
                    error.message, error.position.line, error.position.column
                ),
                start.elapsed().as_millis() as u64,
                expected,
            );
        }
    };

    let sandbox = match TempSandbox::new(name) {
        Ok(s) => s,
        Err(err) => {
            return TestCaseResult {
                file: file.to_path_buf(),
                name: name.to_owned(),
                status: TestStatus::Failed,
                duration_ms: start.elapsed().as_millis() as u64,
                message: Some(err),
                stdout: String::new(),
                stderr: String::new(),
            };
        }
    };

    let mut stdout_buf = Vec::new();
    let mut stderr_buf = Vec::new();

    let host_caps = crate::embed::HostCapabilities::deny_all()
        .allow_filesystem(true)
        .allow_stdin(true)
        .allow_stdout(true)
        .allow_stderr(true)
        .allow_clock(true)
        .allow_cli_args(true)
        .allow_process(allow_process);

    let run_res = match backend {
        TestBackend::Interpreter => crate::embed::FlowEngine::run_checked_interpreter(
            &checked,
            &sandbox.path,
            Cursor::new(Vec::<u8>::new()),
            &mut stdout_buf,
            &mut stderr_buf,
            &host_caps,
            Vec::new(),
        )
        .map_err(|err| {
            format!(
                "{} at {}:{}",
                err.message, err.position.line, err.position.column
            )
        }),
        TestBackend::BytecodeV1 => {
            let engine =
                match crate::embed::FlowEngine::from_checked_project_with_runtime_process_gate(
                    &checked,
                    sandbox.path.clone(),
                    host_caps,
                ) {
                    Ok(engine) => engine,
                    Err(err) => {
                        return match_compile_error(
                            file.to_path_buf(),
                            name.to_owned(),
                            err.to_string(),
                            start.elapsed().as_millis() as u64,
                            expected,
                        );
                    }
                };
            engine
                .run_main_with_io(
                    Cursor::new(Vec::<u8>::new()),
                    &mut stdout_buf,
                    &mut stderr_buf,
                    Vec::new(),
                    None,
                )
                .map_err(|err| err.to_string())
        }
    };

    let stdout = String::from_utf8_lossy(&stdout_buf).into_owned();
    let stderr = String::from_utf8_lossy(&stderr_buf).into_owned();
    let duration_ms = start.elapsed().as_millis() as u64;

    match (run_res, expected) {
        (Ok(()), ExpectedOutcome::Pass) => TestCaseResult {
            file: file.to_path_buf(),
            name: name.to_owned(),
            status: TestStatus::Passed,
            duration_ms,
            message: None,
            stdout,
            stderr,
        },
        (Err(msg), ExpectedOutcome::Pass) => TestCaseResult {
            file: file.to_path_buf(),
            name: name.to_owned(),
            status: TestStatus::Failed,
            duration_ms,
            message: Some(msg),
            stdout,
            stderr,
        },
        (Err(msg), ExpectedOutcome::RuntimeError(needle)) => {
            if let Some(ref want) = needle
                && !msg.contains(want.as_str())
            {
                TestCaseResult {
                    file: file.to_path_buf(),
                    name: name.to_owned(),
                    status: TestStatus::Failed,
                    duration_ms,
                    message: Some(format!(
                        "expected runtime error containing {want:?}, got {msg:?}"
                    )),
                    stdout,
                    stderr,
                }
            } else {
                TestCaseResult {
                    file: file.to_path_buf(),
                    name: name.to_owned(),
                    status: TestStatus::Passed,
                    duration_ms,
                    message: Some(msg),
                    stdout,
                    stderr,
                }
            }
        }
        (Ok(()), ExpectedOutcome::RuntimeError(needle)) => TestCaseResult {
            file: file.to_path_buf(),
            name: name.to_owned(),
            status: TestStatus::Failed,
            duration_ms,
            message: Some(format!(
                "expected runtime error ({needle:?}), but test passed"
            )),
            stdout,
            stderr,
        },
        (Ok(()), ExpectedOutcome::CompileError(needle)) => TestCaseResult {
            file: file.to_path_buf(),
            name: name.to_owned(),
            status: TestStatus::Failed,
            duration_ms,
            message: Some(format!(
                "expected compile error ({needle:?}), but test compiled and passed"
            )),
            stdout,
            stderr,
        },
        (Err(msg), ExpectedOutcome::CompileError(needle)) => TestCaseResult {
            file: file.to_path_buf(),
            name: name.to_owned(),
            status: TestStatus::Failed,
            duration_ms,
            message: Some(format!(
                "expected compile error ({needle:?}), got runtime error: {msg}"
            )),
            stdout,
            stderr,
        },
    }
}

fn match_compile_error(
    file: PathBuf,
    name: String,
    message: String,
    duration_ms: u64,
    expected: ExpectedOutcome,
) -> TestCaseResult {
    match expected {
        ExpectedOutcome::CompileError(needle) => {
            if let Some(ref want) = needle
                && !message.contains(want.as_str())
            {
                TestCaseResult {
                    file,
                    name,
                    status: TestStatus::Failed,
                    duration_ms,
                    message: Some(format!(
                        "expected compile error containing {want:?}, got {message:?}"
                    )),
                    stdout: String::new(),
                    stderr: String::new(),
                }
            } else {
                TestCaseResult {
                    file,
                    name,
                    status: TestStatus::Passed,
                    duration_ms,
                    message: Some(message),
                    stdout: String::new(),
                    stderr: String::new(),
                }
            }
        }
        _ => TestCaseResult {
            file,
            name,
            status: TestStatus::Failed,
            duration_ms,
            message: Some(message),
            stdout: String::new(),
            stderr: String::new(),
        },
    }
}

pub fn format_human(report: &TestSuiteReport) -> String {
    let mut out = String::new();
    for res in &report.results {
        let label = match res.status {
            TestStatus::Passed => "PASS",
            TestStatus::Failed => "FAIL",
            TestStatus::Skipped => "SKIP",
        };
        let _ = writeln!(
            out,
            "[{label}] {}::{} ({} ms)",
            res.file.display(),
            res.name,
            res.duration_ms
        );
        if res.status == TestStatus::Failed {
            if let Some(ref msg) = res.message {
                let _ = writeln!(out, "  error: {msg}");
            }
            if !res.stderr.is_empty() {
                let _ = writeln!(out, "  stderr: {}", res.stderr.trim_end());
            }
        }
    }
    let _ = writeln!(
        out,
        "summary: {} passed, {} failed, {} skipped",
        report.passed, report.failed, report.skipped
    );
    out
}

pub fn format_json(report: &TestSuiteReport) -> String {
    let mut out = String::new();
    let _ = write!(
        out,
        "{{\"passed\":{},\"failed\":{},\"skipped\":{},\"results\":[",
        report.passed, report.failed, report.skipped
    );
    for (idx, res) in report.results.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        let status = match res.status {
            TestStatus::Passed => "passed",
            TestStatus::Failed => "failed",
            TestStatus::Skipped => "skipped",
        };
        let message = match &res.message {
            Some(m) => json_string(m),
            None => "null".to_owned(),
        };
        let _ = write!(
            out,
            "{{\"file\":{},\"name\":{},\"status\":\"{}\",\"duration_ms\":{},\"message\":{}}}",
            json_string(&res.file.display().to_string()),
            json_string(&res.name),
            status,
            res.duration_ms,
            message
        );
    }
    out.push_str("]}");
    out
}

fn json_string(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 2);
    out.push('"');
    for ch in input.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
