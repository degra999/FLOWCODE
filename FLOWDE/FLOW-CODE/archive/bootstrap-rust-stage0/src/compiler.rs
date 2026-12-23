use std::error::Error;
use std::fmt;
use std::io::Write;
use std::path::Path;

use crate::bytecode::{self, CompileError};
use crate::checker::{self, TypeError, TypeWarning};
use crate::diagnostics::SourceFile;
use crate::modules::{self, LoadedProject};
use crate::parser::Module;
use crate::runtime::RuntimeError;

#[derive(Debug)]
pub enum FrontendError {
    Load(String),
    Type {
        error: TypeError,
        sources: Vec<SourceFile>,
    },
}

impl fmt::Display for FrontendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Load(message) => f.write_str(message),
            Self::Type { error, .. } => error.fmt(f),
        }
    }
}

impl Error for FrontendError {}

impl FrontendError {
    pub fn sources(&self) -> Option<&[SourceFile]> {
        match self {
            Self::Load(_) => None,
            Self::Type { sources, .. } => Some(sources),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CheckedProject {
    project: LoadedProject,
    warnings: Vec<TypeWarning>,
}

impl CheckedProject {
    pub fn module(&self) -> &Module {
        &self.project.module
    }

    pub fn sources(&self) -> &[SourceFile] {
        &self.project.sources
    }

    pub fn warnings(&self) -> &[TypeWarning] {
        &self.warnings
    }

    pub fn loaded_project(&self) -> &LoadedProject {
        &self.project
    }
}

pub fn check_project(entry: impl AsRef<Path>) -> Result<CheckedProject, FrontendError> {
    let project = modules::load_project(entry).map_err(FrontendError::Load)?;
    check_module(project.module, project.sources)
}

pub fn check_module(
    module: Module,
    sources: Vec<SourceFile>,
) -> Result<CheckedProject, FrontendError> {
    let warnings = checker::check_with_warnings(&module).map_err(|error| FrontendError::Type {
        error,
        sources: sources.clone(),
    })?;
    Ok(CheckedProject {
        project: LoadedProject { module, sources },
        warnings,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    ExperimentalBytecode,
    BytecodeV1,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackendError {
    pub backend: Backend,
    pub message: String,
    pub position: crate::lexer::Position,
}

impl fmt::Display for BackendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} at {}:{}",
            self.message, self.position.line, self.position.column
        )
    }
}

impl Error for BackendError {}

#[derive(Debug)]
pub enum Artifact {
    ExperimentalBytecode(bytecode::Program),
    BytecodeV1(Vec<u8>),
}

impl Artifact {
    pub fn backend(&self) -> Backend {
        match self {
            Self::ExperimentalBytecode(_) => Backend::ExperimentalBytecode,
            Self::BytecodeV1(_) => Backend::BytecodeV1,
        }
    }

    pub fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            Self::ExperimentalBytecode(_) => None,
            Self::BytecodeV1(bytes) => Some(bytes),
        }
    }

    pub fn run<W: Write>(&self, output: &mut W) -> Result<(), RuntimeError> {
        match self {
            Self::ExperimentalBytecode(program) => bytecode::run(program, output),
            Self::BytecodeV1(bytes) => {
                let program = crate::artifact::decode(bytes).map_err(|error| RuntimeError {
                    message: error.message,
                    position: crate::lexer::Position {
                        source_id: 0,
                        line: 1,
                        column: 1,
                    },
                })?;
                crate::vm::run(
                    &program,
                    std::io::Cursor::new(Vec::<u8>::new()),
                    output,
                    std::io::stderr(),
                    std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from(".")),
                    false,
                    Vec::new(),
                    Vec::new(),
                )
            }
        }
    }
}

pub fn compile(project: &CheckedProject, backend: Backend) -> Result<Artifact, BackendError> {
    match backend {
        Backend::ExperimentalBytecode => bytecode::compile(project.module())
            .map(Artifact::ExperimentalBytecode)
            .map_err(|error: CompileError| BackendError {
                backend,
                message: error.message,
                position: error.position,
            }),
        Backend::BytecodeV1 => {
            let mut ir = crate::ir::lower_project(project).map_err(|error| BackendError {
                backend,
                message: error.message,
                position: error.span.into(),
            })?;
            crate::ir::optimize(&mut ir).map_err(|error| BackendError {
                backend,
                message: error.message,
                position: error.span.into(),
            })?;
            let program = crate::vm::compile_ir(&ir).map_err(|error| BackendError {
                backend,
                message: error.message,
                position: error.span.into(),
            })?;
            Ok(Artifact::BytecodeV1(crate::artifact::encode(&program)))
        }
    }
}
