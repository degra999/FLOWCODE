use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::fs;
use std::io::{BufRead, Cursor, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::artifact::{self, BytecodeProgram};
use crate::compiler::{self, Backend, CheckedProject, FrontendError};
use crate::debugger::DebugSession;
use crate::ir::CapabilitySet;
use crate::runtime::Value;
use crate::vm::{self, DebugExecutionError, VmEmbedFailure};

/// Version of the FlowCode embedding API contract.
/// Exposes only opaque handles and stable DTO values (no AST, internal `Value`, or compiler structs).
pub const EMBED_API_VERSION: u16 = 1;

const DEFAULT_EMBED_STEP_BUDGET: usize = 1_000_000;

/// Thread-safe cooperative cancellation token for GUI/host event handlers.
#[derive(Debug, Clone, Default)]
pub struct CancelHandle(Arc<AtomicBool>);

impl CancelHandle {
    pub fn new() -> Self {
        Self(Arc::new(AtomicBool::new(false)))
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// Default-deny capability policy granted by a host application (e.g., Flowork OS / Slint GUI).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostCapabilities {
    pub filesystem: bool,
    pub process: bool,
    pub stdin: bool,
    pub stdout: bool,
    pub stderr: bool,
    pub clock: bool,
    pub cli_args: bool,
    pub step_budget: usize,
}

impl Default for HostCapabilities {
    fn default() -> Self {
        Self {
            filesystem: false,
            process: false,
            stdin: false,
            stdout: false,
            stderr: false,
            clock: false,
            cli_args: false,
            step_budget: DEFAULT_EMBED_STEP_BUDGET,
        }
    }
}

impl HostCapabilities {
    pub fn deny_all() -> Self {
        Self::default()
    }

    pub fn allow_safe_io() -> Self {
        Self {
            stdout: true,
            stderr: true,
            clock: true,
            ..Self::default()
        }
    }

    pub fn allow_filesystem(mut self, allow: bool) -> Self {
        self.filesystem = allow;
        self
    }

    pub fn allow_process(mut self, allow: bool) -> Self {
        self.process = allow;
        self
    }

    pub fn allow_stdin(mut self, allow: bool) -> Self {
        self.stdin = allow;
        self
    }

    pub fn allow_stdout(mut self, allow: bool) -> Self {
        self.stdout = allow;
        self
    }

    pub fn allow_stderr(mut self, allow: bool) -> Self {
        self.stderr = allow;
        self
    }

    pub fn allow_clock(mut self, allow: bool) -> Self {
        self.clock = allow;
        self
    }

    pub fn allow_cli_args(mut self, allow: bool) -> Self {
        self.cli_args = allow;
        self
    }

    pub fn with_step_budget(mut self, budget: usize) -> Self {
        self.step_budget = budget;
        self
    }

    fn intersect(&self, manifest_caps: &CapabilitySet) -> Self {
        Self {
            filesystem: self.filesystem && manifest_caps.filesystem,
            process: self.process && manifest_caps.process,
            stdin: self.stdin && manifest_caps.stdin,
            stdout: self.stdout && manifest_caps.stdout,
            stderr: self.stderr && manifest_caps.stderr,
            clock: self.clock && manifest_caps.clock,
            cli_args: self.cli_args && manifest_caps.cli_args,
            step_budget: self.step_budget,
        }
    }

    fn check_required(&self, required: &CapabilitySet) -> Result<(), EmbedError> {
        let checks = [
            ("filesystem", required.filesystem, self.filesystem),
            ("process", required.process, self.process),
            ("stdin", required.stdin, self.stdin),
            ("stdout", required.stdout, self.stdout),
            ("stderr", required.stderr, self.stderr),
            ("clock", required.clock, self.clock),
            ("cli_args", required.cli_args, self.cli_args),
        ];
        for (name, needed, granted) in checks {
            if needed && !granted {
                return Err(EmbedError::CapabilityDenied {
                    capability: name,
                    message: format!(
                        "FlowCode module requires `{name}` capability, which was denied by host"
                    ),
                });
            }
        }
        Ok(())
    }
}

/// Stable DTO value exchanged between a host (e.g. Slint GUI) and embedded FlowCode logic.
#[derive(Debug, Clone, PartialEq)]
pub enum EmbedValue {
    Unit,
    Int(i64),
    Float(f64),
    Bool(bool),
    String(String),
    List(Vec<EmbedValue>),
    Map(BTreeMap<String, EmbedValue>),
    Struct {
        name: String,
        fields: Vec<(String, EmbedValue)>,
    },
    Enum {
        name: String,
        variant: String,
        tag: usize,
        payload: Vec<EmbedValue>,
    },
    Option(Option<Box<EmbedValue>>),
    Result(Result<Box<EmbedValue>, Box<EmbedValue>>),
}

impl EmbedValue {
    fn into_runtime(self) -> Result<Value, EmbedError> {
        Ok(match self {
            Self::Unit => Value::Unit,
            Self::Int(v) => Value::Int(v),
            Self::Float(v) => Value::Float(v),
            Self::Bool(v) => Value::Bool(v),
            Self::String(s) => Value::String(s),
            Self::List(items) => Value::List(
                items
                    .into_iter()
                    .map(Self::into_runtime)
                    .collect::<Result<Vec<_>, _>>()?,
            ),
            Self::Map(entries) => {
                let mut map = BTreeMap::new();
                for (k, v) in entries {
                    map.insert(k, v.into_runtime()?);
                }
                Value::Map(Arc::new(map))
            }
            Self::Enum {
                name,
                variant,
                tag,
                payload,
            } => Value::Enum {
                name,
                variant,
                tag,
                payload: payload
                    .into_iter()
                    .map(Self::into_runtime)
                    .collect::<Result<Vec<_>, _>>()?,
            },
            Self::Struct { name, fields } => Value::Struct {
                name,
                fields: fields
                    .into_iter()
                    .map(|(k, v)| Ok((k, v.into_runtime()?)))
                    .collect::<Result<Vec<_>, EmbedError>>()?,
            },
            Self::Option(opt) => Value::Option(match opt {
                Some(v) => Some(Box::new(v.into_runtime()?)),
                None => None,
            }),
            Self::Result(res) => Value::Result(match res {
                Ok(v) => Ok(Box::new(v.into_runtime()?)),
                Err(e) => Err(Box::new(e.into_runtime()?)),
            }),
        })
    }

    fn from_runtime(value: Value) -> Result<Self, EmbedError> {
        Ok(match value {
            Value::Unit => Self::Unit,
            Value::Int(v) => Self::Int(v),
            Value::Float(v) => Self::Float(v),
            Value::Bool(v) => Self::Bool(v),
            Value::String(s) => Self::String(s),
            Value::List(items) | Value::Set(items) | Value::PriorityQueue(items) => Self::List(
                items
                    .into_iter()
                    .map(Self::from_runtime)
                    .collect::<Result<Vec<_>, _>>()?,
            ),
            Value::Map(map) => {
                let mut out = BTreeMap::new();
                for (k, v) in map.iter() {
                    out.insert(k.clone(), Self::from_runtime(v.clone())?);
                }
                Self::Map(out)
            }
            Value::Enum {
                name,
                variant,
                tag,
                payload,
            } => Self::Enum {
                name,
                variant,
                tag,
                payload: payload
                    .into_iter()
                    .map(Self::from_runtime)
                    .collect::<Result<Vec<_>, _>>()?,
            },
            Value::Struct { name, fields } => Self::Struct {
                name,
                fields: fields
                    .into_iter()
                    .map(|(k, v)| Ok((k, Self::from_runtime(v)?)))
                    .collect::<Result<Vec<_>, EmbedError>>()?,
            },
            Value::Option(opt) => Self::Option(match opt {
                Some(v) => Some(Box::new(Self::from_runtime(*v)?)),
                None => None,
            }),
            Value::Result(res) => Self::Result(match res {
                Ok(v) => Ok(Box::new(Self::from_runtime(*v)?)),
                Err(e) => Err(Box::new(Self::from_runtime(*e)?)),
            }),
            Value::Back(inner) => Self::from_runtime(*inner)?,
            Value::TailCall { .. } => {
                return Err(EmbedError::Runtime {
                    message: "internal tail-call marker escaped VM boundary".to_owned(),
                    line: 0,
                    column: 0,
                    stack_trace: Vec::new(),
                });
            }
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmbedStackFrame {
    pub function: String,
    pub file: String,
    pub line: usize,
    pub column: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostOutput {
    pub stdout: String,
    pub stderr: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EmbedError {
    CapabilityDenied {
        capability: &'static str,
        message: String,
    },
    Cancelled,
    BudgetExceeded {
        limit: usize,
    },
    InvalidArtifact(String),
    CompileError(String),
    FunctionNotFound(String),
    InvalidArguments(String),
    ManifestError(String),
    Runtime {
        message: String,
        line: usize,
        column: usize,
        stack_trace: Vec<EmbedStackFrame>,
    },
    Io(String),
}

impl fmt::Display for EmbedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CapabilityDenied { message, .. } => write!(f, "capability denied: {message}"),
            Self::Cancelled => write!(f, "execution cancelled by host"),
            Self::BudgetExceeded { limit } => {
                write!(f, "execution exceeded step budget ({limit})")
            }
            Self::InvalidArtifact(msg) => write!(f, "invalid artifact: {msg}"),
            Self::CompileError(msg) => write!(f, "compile error: {msg}"),
            Self::FunctionNotFound(name) => write!(f, "function not found: @{name}"),
            Self::InvalidArguments(msg) => write!(f, "invalid arguments: {msg}"),
            Self::ManifestError(msg) => write!(f, "manifest error: {msg}"),
            Self::Runtime {
                message,
                line,
                column,
                ..
            } => write!(f, "{message} at {line}:{column}"),
            Self::Io(msg) => write!(f, "I/O error: {msg}"),
        }
    }
}

impl Error for EmbedError {}

/// Flowork OS application manifest connecting a FlowCode logic module to an optional Slint UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppManifest {
    pub name: String,
    pub version: String,
    pub entry: PathBuf,
    pub ui: Option<PathBuf>,
    pub capabilities: CapabilitySet,
}

impl AppManifest {
    /// Parses a strict `key = value` Flowork OS manifest (`flowapp.toml` subset) and confines
    /// relative `entry` and `ui` paths to `manifest_dir`.
    pub fn parse(content: &str, manifest_dir: &Path) -> Result<Self, EmbedError> {
        let mut name: Option<String> = None;
        let mut version: Option<String> = None;
        let mut entry: Option<String> = None;
        let mut ui: Option<String> = None;
        let mut capabilities = CapabilitySet::default();

        for (idx, raw) in content.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((raw_key, raw_val)) = line.split_once('=') else {
                return Err(EmbedError::ManifestError(format!(
                    "line {}: expected `key = value`",
                    idx + 1
                )));
            };
            let key = raw_key.trim();
            let val = raw_val.trim().trim_matches('"');
            match key {
                "name" => name = Some(val.to_owned()),
                "version" => version = Some(val.to_owned()),
                "entry" => entry = Some(val.to_owned()),
                "ui" => {
                    if !val.is_empty() {
                        ui = Some(val.to_owned());
                    }
                }
                "capabilities" => {
                    let trimmed = val.trim_start_matches('[').trim_end_matches(']');
                    for item in trimmed.split(',') {
                        let cap = item.trim().trim_matches('"');
                        if cap.is_empty() {
                            continue;
                        }
                        match cap {
                            "filesystem" => capabilities.filesystem = true,
                            "process" => capabilities.process = true,
                            "stdin" => capabilities.stdin = true,
                            "stdout" => capabilities.stdout = true,
                            "stderr" => capabilities.stderr = true,
                            "clock" => capabilities.clock = true,
                            "cli_args" => capabilities.cli_args = true,
                            other => {
                                return Err(EmbedError::ManifestError(format!(
                                    "unknown capability `{other}` on line {}",
                                    idx + 1
                                )));
                            }
                        }
                    }
                }
                other => {
                    return Err(EmbedError::ManifestError(format!(
                        "unknown manifest key `{other}` on line {}",
                        idx + 1
                    )));
                }
            }
        }

        let name = name
            .filter(|s| !s.is_empty())
            .ok_or_else(|| EmbedError::ManifestError("missing required `name`".to_owned()))?;
        let version = version
            .filter(|s| !s.is_empty())
            .ok_or_else(|| EmbedError::ManifestError("missing required `version`".to_owned()))?;
        let entry_raw = entry
            .filter(|s| !s.is_empty())
            .ok_or_else(|| EmbedError::ManifestError("missing required `entry`".to_owned()))?;
        let entry_path = confine_manifest_path(manifest_dir, &entry_raw, "entry")?;
        let ui_path = match ui {
            Some(ref u) => Some(confine_manifest_path(manifest_dir, u, "ui")?),
            None => None,
        };

        Ok(Self {
            name,
            version,
            entry: entry_path,
            ui: ui_path,
            capabilities,
        })
    }

    pub fn load(manifest_path: &Path) -> Result<Self, EmbedError> {
        let content = fs::read_to_string(manifest_path).map_err(|e| {
            EmbedError::Io(format!(
                "cannot read manifest {}: {e}",
                manifest_path.display()
            ))
        })?;
        let dir = manifest_path.parent().unwrap_or_else(|| Path::new("."));
        Self::parse(&content, dir)
    }
}

fn confine_manifest_path(base: &Path, raw: &str, field: &str) -> Result<PathBuf, EmbedError> {
    let rel = Path::new(raw);
    if rel.is_absolute()
        || rel
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::Prefix(_)))
    {
        return Err(EmbedError::ManifestError(format!(
            "`{field}` path must be relative and stay inside the app directory: {raw}"
        )));
    }
    Ok(base.join(rel))
}

/// Opaque, `Send`-safe handle to a loaded and capability-checked FlowCode program.
pub struct FlowEngine {
    program: BytecodeProgram,
    project_root: PathBuf,
    capabilities: HostCapabilities,
    source_paths: Vec<PathBuf>,
}

impl FlowEngine {
    pub fn api_version() -> u16 {
        EMBED_API_VERSION
    }

    /// Loads a compiled `.flowc` artifact and validates requested capabilities against `capabilities`.
    pub fn from_artifact_bytes(
        bytes: &[u8],
        project_root: PathBuf,
        capabilities: HostCapabilities,
    ) -> Result<Self, EmbedError> {
        let program =
            artifact::decode(bytes).map_err(|e| EmbedError::InvalidArtifact(e.to_string()))?;
        capabilities.check_required(&program.capabilities)?;
        Ok(Self {
            program,
            project_root,
            capabilities,
            source_paths: Vec::new(),
        })
    }

    /// Compiles an already type-checked project via `BytecodeV1` and enforces `capabilities`.
    /// Shared entry point for CLI (`flow run`), REPL, test runner, and embedding hosts.
    pub fn from_checked_project(
        project: &CheckedProject,
        project_root: PathBuf,
        capabilities: HostCapabilities,
    ) -> Result<Self, EmbedError> {
        let source_paths: Vec<PathBuf> = project.sources().iter().map(|s| s.path.clone()).collect();
        let built = compiler::compile(project, Backend::BytecodeV1)
            .map_err(|e| EmbedError::CompileError(e.message))?;
        let bytes = built
            .as_bytes()
            .ok_or_else(|| EmbedError::CompileError("no bytecode artifact produced".to_owned()))?;
        let program =
            artifact::decode(bytes).map_err(|e| EmbedError::InvalidArtifact(e.to_string()))?;
        capabilities.check_required(&program.capabilities)?;
        Ok(Self {
            program,
            project_root,
            capabilities,
            source_paths,
        })
    }

    /// Compiles a checked project via `BytecodeV1`, enforcing all static host
    /// capabilities while deferring `process` denial to runtime so FlowCode
    /// `| fail err` handlers can observe `CapabilityDenied`.
    pub fn from_checked_project_with_runtime_process_gate(
        project: &CheckedProject,
        project_root: PathBuf,
        capabilities: HostCapabilities,
    ) -> Result<Self, EmbedError> {
        let source_paths: Vec<PathBuf> = project.sources().iter().map(|s| s.path.clone()).collect();
        let built = compiler::compile(project, Backend::BytecodeV1)
            .map_err(|e| EmbedError::CompileError(e.message))?;
        let bytes = built
            .as_bytes()
            .ok_or_else(|| EmbedError::CompileError("no bytecode artifact produced".to_owned()))?;
        let program =
            artifact::decode(bytes).map_err(|e| EmbedError::InvalidArtifact(e.to_string()))?;
        let mut required_without_process = program.capabilities;
        required_without_process.process = false;
        capabilities.check_required(&required_without_process)?;
        Ok(Self {
            program,
            project_root,
            capabilities,
            source_paths,
        })
    }

    /// Runs a checked project using the AST interpreter backend behind the same
    /// `HostCapabilities` boundary (used by differential test harnesses).
    pub fn run_checked_interpreter<R: BufRead, W: Write, E: Write>(
        project: &CheckedProject,
        project_root: &Path,
        input: R,
        output: W,
        error_output: E,
        capabilities: &HostCapabilities,
        cli_args: Vec<String>,
    ) -> Result<(), crate::runtime::RuntimeError> {
        crate::runtime::run_in_with_process_and_args_and_stderr(
            project.module(),
            input,
            output,
            error_output,
            project_root,
            capabilities.process,
            cli_args,
        )
    }

    /// Compiles a `.flow` source entry point via `BytecodeV1` and enforces `capabilities`.
    pub fn from_source_file(
        entry: &Path,
        capabilities: HostCapabilities,
    ) -> Result<Self, EmbedError> {
        let project = compiler::check_project(entry).map_err(|err| match err {
            FrontendError::Load(e) => EmbedError::CompileError(e.to_string()),
            FrontendError::Type { error, .. } => EmbedError::CompileError(format!(
                "{} at {}:{}",
                error.message, error.position.line, error.position.column
            )),
        })?;
        let project_root = fs::canonicalize(entry)
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| PathBuf::from("."));
        Self::from_checked_project(&project, project_root, capabilities)
    }

    /// Loads a Flowork OS app manifest and intersects manifest permissions with `host_capabilities`.
    pub fn from_manifest(
        manifest_path: &Path,
        host_capabilities: HostCapabilities,
    ) -> Result<(AppManifest, Self), EmbedError> {
        let manifest = AppManifest::load(manifest_path)?;
        let effective = host_capabilities.intersect(&manifest.capabilities);
        let engine = if manifest.entry.extension().and_then(|e| e.to_str()) == Some("flowc") {
            let bytes = fs::read(&manifest.entry).map_err(|e| {
                EmbedError::Io(format!(
                    "cannot read artifact {}: {e}",
                    manifest.entry.display()
                ))
            })?;
            let root = manifest
                .entry
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| PathBuf::from("."));
            Self::from_artifact_bytes(&bytes, root, effective)?
        } else {
            Self::from_source_file(&manifest.entry, effective)?
        };
        Ok((manifest, engine))
    }

    pub fn required_capabilities(&self) -> Vec<&'static str> {
        let c = &self.program.capabilities;
        let mut list = Vec::new();
        if c.filesystem {
            list.push("filesystem");
        }
        if c.process {
            list.push("process");
        }
        if c.stdin {
            list.push("stdin");
        }
        if c.stdout {
            list.push("stdout");
        }
        if c.stderr {
            list.push("stderr");
        }
        if c.clock {
            list.push("clock");
        }
        if c.cli_args {
            list.push("cli_args");
        }
        list
    }

    pub fn exported_functions(&self) -> Vec<String> {
        self.program
            .functions
            .iter()
            .filter(|f| !f.name.starts_with('_'))
            .map(|f| f.name.clone())
            .collect()
    }

    /// Calls a public FlowCode function with typed DTO arguments and captures isolated I/O streams.
    pub fn call(
        &self,
        function: &str,
        args: Vec<EmbedValue>,
        cancel: Option<&CancelHandle>,
    ) -> Result<(EmbedValue, HostOutput), EmbedError> {
        if function.starts_with('_') {
            return Err(EmbedError::FunctionNotFound(function.to_owned()));
        }
        let Some((func_idx, meta)) = self
            .program
            .functions
            .iter()
            .enumerate()
            .find(|(_, f)| f.name == function)
        else {
            return Err(EmbedError::FunctionNotFound(function.to_owned()));
        };
        if args.len() != meta.param_count as usize {
            return Err(EmbedError::InvalidArguments(format!(
                "@{function} expects {} arguments, found {}",
                meta.param_count,
                args.len()
            )));
        }
        let runtime_args = args
            .into_iter()
            .map(EmbedValue::into_runtime)
            .collect::<Result<Vec<_>, _>>()?;

        self.invoke_idx(func_idx, runtime_args, Vec::new(), cancel)
    }

    /// Runs the program entry point `@main` with optional explicit CLI arguments, buffering I/O.
    pub fn call_main(
        &self,
        cli_args: Vec<String>,
        cancel: Option<&CancelHandle>,
    ) -> Result<HostOutput, EmbedError> {
        let (_, output) =
            self.invoke_idx(self.program.entry as usize, Vec::new(), cli_args, cancel)?;
        Ok(output)
    }

    /// Runs `@main` with caller-supplied streaming `stdin`, `stdout`, and `stderr`.
    /// Used by CLI hosts (`flow exec`, `flow app run`) sharing the same `FlowEngine` boundary.
    pub fn run_main_with_io<R: BufRead, W: Write, E: Write>(
        &self,
        input: R,
        output: W,
        error_output: E,
        cli_args: Vec<String>,
        cancel: Option<&CancelHandle>,
    ) -> Result<(), EmbedError> {
        let res = vm::invoke_value_with_limits(
            &self.program,
            self.program.entry as usize,
            Vec::new(),
            input,
            output,
            error_output,
            &self.project_root,
            self.capabilities.process,
            cli_args,
            self.source_paths.clone(),
            self.capabilities.step_budget,
            cancel.map(|c| Arc::clone(&c.0)),
        );
        match res {
            Ok(_) => Ok(()),
            Err(VmEmbedFailure::Cancelled) => Err(EmbedError::Cancelled),
            Err(VmEmbedFailure::BudgetExceeded { limit }) => {
                Err(EmbedError::BudgetExceeded { limit })
            }
            Err(VmEmbedFailure::Runtime(exec_err)) => Err(self.map_runtime_error(exec_err)),
        }
    }

    /// Runs `@main` under an interactive or JSON-protocol `DebugSession` without exposing
    /// internal `BytecodeProgram` types.
    pub fn debug_main_with_io<DR, DW, R, W, E>(
        &self,
        session: &mut DebugSession<DR, DW>,
        input: R,
        output: W,
        error_output: E,
        cli_args: Vec<String>,
    ) -> Result<(), EmbedError>
    where
        DR: BufRead,
        DW: Write,
        R: BufRead,
        W: Write,
        E: Write,
    {
        crate::debugger::run_program(
            &self.program,
            session,
            input,
            output,
            error_output,
            &self.project_root,
            self.capabilities.process,
            cli_args,
            self.source_paths.clone(),
        )
        .map_err(|exec_err| self.map_runtime_error(exec_err))
    }

    /// Returns source file paths tracked for diagnostics (empty for standalone `.flowc` loads).
    /// Resolves an `EmbedError::Runtime` back to a `Position` for caret diagnostics
    /// against the project's `SourceFile` list (no API break to `EmbedError`).
    pub fn runtime_error_position(&self, error: &EmbedError) -> Option<crate::lexer::Position> {
        let EmbedError::Runtime {
            line,
            column,
            stack_trace,
            ..
        } = error
        else {
            return None;
        };
        let source_id = stack_trace
            .first()
            .and_then(|frame| {
                self.source_paths.iter().position(|p| {
                    p.file_name().and_then(|n| n.to_str()) == Some(frame.file.as_str())
                })
            })
            .unwrap_or(0);
        Some(crate::lexer::Position {
            source_id,
            line: *line,
            column: *column,
        })
    }

    pub fn source_paths(&self) -> &[PathBuf] {
        &self.source_paths
    }

    /// Returns a copy of the loaded artifact encoded deterministically, optionally stripping
    /// local variable debug symbol names (`--release` / `--strip-debug`).
    pub fn artifact_bytes(&self, strip_debug: bool) -> Vec<u8> {
        if strip_debug {
            let mut stripped = self.program.clone();
            artifact::strip_debug_info(&mut stripped);
            artifact::encode(&stripped)
        } else {
            artifact::encode(&self.program)
        }
    }

    fn map_runtime_error(&self, exec_err: DebugExecutionError) -> EmbedError {
        EmbedError::Runtime {
            message: exec_err.error.message,
            line: exec_err.error.position.line,
            column: exec_err.error.position.column,
            stack_trace: exec_err
                .frames
                .into_iter()
                .map(|f| {
                    let file = self
                        .source_paths
                        .get(f.position.source_id)
                        .and_then(|p| p.file_name().and_then(|n| n.to_str()))
                        .map(str::to_owned)
                        .unwrap_or_else(|| format!("<source:{}>", f.position.source_id));
                    EmbedStackFrame {
                        function: f.function,
                        file,
                        line: f.position.line,
                        column: f.position.column,
                    }
                })
                .collect(),
        }
    }

    fn invoke_idx(
        &self,
        func_idx: usize,
        runtime_args: Vec<Value>,
        cli_args: Vec<String>,
        cancel: Option<&CancelHandle>,
    ) -> Result<(EmbedValue, HostOutput), EmbedError> {
        let mut stdout_buf = Vec::new();
        let mut stderr_buf = Vec::new();
        let res = vm::invoke_value_with_limits(
            &self.program,
            func_idx,
            runtime_args,
            Cursor::new(Vec::<u8>::new()),
            &mut stdout_buf,
            &mut stderr_buf,
            &self.project_root,
            self.capabilities.process,
            cli_args,
            self.source_paths.clone(),
            self.capabilities.step_budget,
            cancel.map(|c| Arc::clone(&c.0)),
        );
        match res {
            Ok(value) => Ok((
                EmbedValue::from_runtime(value)?,
                HostOutput {
                    stdout: String::from_utf8_lossy(&stdout_buf).into_owned(),
                    stderr: String::from_utf8_lossy(&stderr_buf).into_owned(),
                },
            )),
            Err(VmEmbedFailure::Cancelled) => Err(EmbedError::Cancelled),
            Err(VmEmbedFailure::BudgetExceeded { limit }) => {
                Err(EmbedError::BudgetExceeded { limit })
            }
            Err(VmEmbedFailure::Runtime(exec_err)) => Err(self.map_runtime_error(exec_err)),
        }
    }
}
