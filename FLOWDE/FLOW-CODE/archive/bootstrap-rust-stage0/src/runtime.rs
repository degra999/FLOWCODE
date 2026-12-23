use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap};
use std::error::Error;
use std::fmt;
use std::fs;
use std::io::{self, BufRead, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::lexer::Position;
use crate::lexer::StringPart;
use crate::parser::{
    BinaryOperator, Expression, FunctionDecl, LoopKind, Module, OptionResultOperation,
    PipelineStage, Statement, UnaryOperator,
};

const MAX_CALL_DEPTH: usize = 256;
const MAX_EXECUTION_STEPS: usize = 1_000_000;
const MAX_PROCESS_TIMEOUT_MS: u64 = 10_000;
const MAX_PROCESS_OUTPUT_BYTES: usize = 1_048_576;
pub const MAX_VALUE_MEMORY_BYTES: usize = 16 * 1024 * 1024;

fn estimate_value_bytes(root: &Value, cap: usize) -> usize {
    let mut total = 0usize;
    let mut stack = vec![root];
    while let Some(value) = stack.pop() {
        total = total.saturating_add(match value {
            Value::Unit | Value::Int(_) | Value::Float(_) | Value::Bool(_) => 16,
            Value::String(s) => 24usize.saturating_add(s.len()),
            Value::List(items) | Value::Set(items) | Value::PriorityQueue(items) => {
                stack.extend(items.iter());
                24usize.saturating_add(items.len().saturating_mul(8))
            }
            Value::Map(map) => {
                let mut map_bytes = 32usize;
                for (k, v) in map.iter() {
                    map_bytes = map_bytes.saturating_add(24 + k.len());
                    stack.push(v);
                }
                map_bytes
            }
            Value::Struct { name, fields } => {
                let mut sb = 24usize.saturating_add(name.len());
                for (k, v) in fields {
                    sb = sb.saturating_add(24 + k.len());
                    stack.push(v);
                }
                sb
            }
            Value::Enum {
                name,
                variant,
                payload,
                ..
            } => {
                stack.extend(payload.iter());
                24usize
                    .saturating_add(name.len())
                    .saturating_add(variant.len())
                    .saturating_add(payload.len().saturating_mul(8))
            }
            Value::Option(Some(inner)) => {
                stack.push(inner);
                16
            }
            Value::Option(None) => 8,
            Value::Result(Ok(inner)) | Value::Result(Err(inner)) => {
                stack.push(inner);
                16
            }
            Value::Back(inner) => {
                stack.push(inner);
                16
            }
            Value::TailCall {
                function,
                arguments,
            } => {
                stack.extend(arguments.iter());
                24usize
                    .saturating_add(function.len())
                    .saturating_add(arguments.len().saturating_mul(8))
            }
        });
        if total > cap {
            return total;
        }
    }
    total
}

fn write_file_no_follow(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // Linux O_NOFOLLOW constant prevents TOCTOU symlink swaps at open(2) time.
        const O_NOFOLLOW: i32 = 0x20000;
        options.custom_flags(O_NOFOLLOW);
    }
    let mut file = options.open(path)?;
    file.write_all(bytes)
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Unit,
    Int(i64),
    Float(f64),
    Bool(bool),
    String(String),
    List(Vec<Value>),
    Set(Vec<Value>),
    PriorityQueue(Vec<Value>),
    Map(Arc<BTreeMap<String, Value>>),
    Struct {
        name: String,
        fields: Vec<(String, Value)>,
    },
    Enum {
        name: String,
        variant: String,
        tag: usize,
        payload: Vec<Value>,
    },
    Option(Option<Box<Value>>),
    Result(Result<Box<Value>, Box<Value>>),
    Back(Box<Value>),
    TailCall {
        function: String,
        arguments: Vec<Value>,
    },
}

impl Value {
    pub(crate) fn display(&self) -> String {
        match self {
            Self::Unit => "unit".to_owned(),
            Self::Int(value) => value.to_string(),
            Self::Float(value) => value.to_string(),
            Self::Bool(value) => value.to_string(),
            Self::String(value) => value.clone(),
            Self::List(values) => format!(
                "[{}]",
                values
                    .iter()
                    .map(Self::display)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Self::Set(values) => format!(
                "set{{{}}}",
                values
                    .iter()
                    .map(Self::display)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Self::PriorityQueue(values) => format!(
                "priority_queue{{{}}}",
                values
                    .iter()
                    .map(Self::display)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Self::Map(values) => format!(
                "[{}]",
                values
                    .iter()
                    .map(|(key, value)| format!("{key:?}: {}", value.display()))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Self::Struct { name, fields } => format!(
                "{name} {{ {} }}",
                fields
                    .iter()
                    .map(|(field, value)| format!("{field}: {}", value.display()))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Self::Enum {
                name,
                variant,
                payload,
                ..
            } => {
                if payload.is_empty() {
                    format!("{name}.{variant}")
                } else {
                    format!(
                        "{name}.{variant}({})",
                        payload
                            .iter()
                            .map(Self::display)
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                }
            }
            Self::Option(Some(value)) => format!("Some({})", value.display()),
            Self::Option(None) => "None".to_owned(),
            Self::Result(Ok(value)) => format!("Ok({})", value.display()),
            Self::Result(Err(error)) => format!("Err({})", error.display()),
            Self::Back(value) => value.display(),
            Self::TailCall { function, .. } => format!("<tail call {function}>"),
        }
    }

    pub(crate) fn debug_format(&self) -> String {
        match self {
            Self::Unit => "unit".to_owned(),
            Self::Int(value) => value.to_string(),
            Self::Float(value) => value.to_string(),
            Self::Bool(value) => value.to_string(),
            Self::String(value) => format!("{value:?}"),
            Self::List(values) => format!(
                "[{}]",
                values
                    .iter()
                    .map(Self::debug_format)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Self::Set(values) => format!(
                "Set{{{}}}",
                values
                    .iter()
                    .map(Self::debug_format)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Self::PriorityQueue(values) => format!(
                "PriorityQueue{{{}}}",
                values
                    .iter()
                    .map(Self::debug_format)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Self::Map(values) => format!(
                "{{{}}}",
                values
                    .iter()
                    .map(|(key, value)| format!("{key:?}: {}", value.debug_format()))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Self::Struct { name, fields } => format!(
                "{name} {{ {} }}",
                fields
                    .iter()
                    .map(|(field, value)| format!("{field}: {}", value.debug_format()))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Self::Enum {
                name,
                variant,
                payload,
                ..
            } => {
                if payload.is_empty() {
                    format!("{name}.{variant}")
                } else {
                    format!(
                        "{name}.{variant}({})",
                        payload
                            .iter()
                            .map(Self::debug_format)
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                }
            }
            Self::Option(Some(value)) => format!("Some({})", value.debug_format()),
            Self::Option(None) => "None".to_owned(),
            Self::Result(Ok(value)) => format!("Ok({})", value.debug_format()),
            Self::Result(Err(error)) => format!("Err({})", error.debug_format()),
            Self::Back(value) => value.debug_format(),
            Self::TailCall {
                function,
                arguments,
            } => format!(
                "<tail call {function}({})>",
                arguments
                    .iter()
                    .map(Self::debug_format)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }
    }

    fn error_result(message: impl Into<String>) -> Self {
        Self::Result(Err(Box::new(Self::String(message.into()))))
    }

    fn named_error(name: &str, message: impl Into<String>) -> Self {
        Self::Result(Err(Box::new(Self::Struct {
            name: name.to_owned(),
            fields: vec![("message".to_owned(), Self::String(message.into()))],
        })))
    }
}

fn integer_division(name: &str, left: i64, right: i64) -> Result<i64, &'static str> {
    if right == 0 {
        return Err("integer division by zero");
    }

    if left == i64::MIN && right == -1 {
        return match name {
            "saturating_div" => Ok(i64::MAX),
            "wrapping_div" => Ok(i64::MIN),
            "saturating_rem" | "wrapping_rem" => Ok(0),
            _ => unreachable!("matched saturating or wrapping division"),
        };
    }

    match name {
        "saturating_div" | "wrapping_div" => Ok(left / right),
        "saturating_rem" | "wrapping_rem" => Ok(left % right),
        _ => unreachable!("matched saturating or wrapping division"),
    }
}

fn string_scalar_byte_index(value: &str, index: i64, allow_end: bool) -> Option<usize> {
    let index = usize::try_from(index).ok()?;
    let mut scalar_count = 0;
    for (byte_index, _) in value.char_indices() {
        if scalar_count == index {
            return Some(byte_index);
        }
        scalar_count += 1;
    }
    (allow_end && scalar_count == index).then_some(value.len())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeError {
    pub message: String,
    pub position: Position,
}

impl fmt::Display for RuntimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} at {}:{}",
            self.message, self.position.line, self.position.column
        )
    }
}

impl Error for RuntimeError {}

pub fn run<R: BufRead, W: Write>(module: &Module, input: R, output: W) -> Result<(), RuntimeError> {
    run_with_process(module, input, output, false)
}

pub fn run_with_process<R: BufRead, W: Write>(
    module: &Module,
    input: R,
    output: W,
    allow_process: bool,
) -> Result<(), RuntimeError> {
    let root = std::env::current_dir().map_err(|error| RuntimeError {
        message: format!("cannot determine project root: {error}"),
        position: Position {
            source_id: 0,
            line: 1,
            column: 1,
        },
    })?;
    run_in_with_process(module, input, output, root, allow_process)
}

pub fn run_in<R: BufRead, W: Write>(
    module: &Module,
    input: R,
    output: W,
    project_root: impl AsRef<Path>,
) -> Result<(), RuntimeError> {
    run_in_with_process(module, input, output, project_root, false)
}

pub fn run_in_with_process<R: BufRead, W: Write>(
    module: &Module,
    input: R,
    output: W,
    project_root: impl AsRef<Path>,
    allow_process: bool,
) -> Result<(), RuntimeError> {
    run_in_with_process_and_args(
        module,
        input,
        output,
        project_root,
        allow_process,
        Vec::new(),
    )
}

pub fn run_in_with_process_and_args<R: BufRead, W: Write>(
    module: &Module,
    input: R,
    output: W,
    project_root: impl AsRef<Path>,
    allow_process: bool,
    arguments: Vec<String>,
) -> Result<(), RuntimeError> {
    run_in_with_process_and_args_and_stderr(
        module,
        input,
        output,
        io::stderr(),
        project_root,
        allow_process,
        arguments,
    )
}

pub fn run_in_with_process_and_args_and_stderr<R: BufRead, W: Write, E: Write>(
    module: &Module,
    input: R,
    output: W,
    error_output: E,
    project_root: impl AsRef<Path>,
    allow_process: bool,
    arguments: Vec<String>,
) -> Result<(), RuntimeError> {
    run_in_with_source_paths(
        module,
        input,
        output,
        error_output,
        project_root,
        allow_process,
        arguments,
        Vec::new(),
    )
}

pub fn run_loaded_project_with_process_and_args_and_stderr<R: BufRead, W: Write, E: Write>(
    project: &crate::modules::LoadedProject,
    input: R,
    output: W,
    error_output: E,
    project_root: impl AsRef<Path>,
    allow_process: bool,
    arguments: Vec<String>,
) -> Result<(), RuntimeError> {
    run_in_with_source_paths(
        &project.module,
        input,
        output,
        error_output,
        project_root,
        allow_process,
        arguments,
        project
            .sources
            .iter()
            .map(|source| source.path.clone())
            .collect(),
    )
}

#[allow(clippy::too_many_arguments)]
fn run_in_with_source_paths<R: BufRead, W: Write, E: Write>(
    module: &Module,
    input: R,
    output: W,
    error_output: E,
    project_root: impl AsRef<Path>,
    allow_process: bool,
    arguments: Vec<String>,
    sources: Vec<PathBuf>,
) -> Result<(), RuntimeError> {
    let mut runtime = Runtime {
        module,
        input,
        output,
        error_output,
        root: project_root
            .as_ref()
            .canonicalize()
            .map_err(|error| RuntimeError {
                message: format!("cannot resolve project root: {error}"),
                position: Position {
                    source_id: 0,
                    line: 1,
                    column: 1,
                },
            })?,
        call_depth: 0,
        execution_steps: 0,
        scopes: Vec::new(),
        allow_process,
        arguments,
        sources,
        cancel_flag: None,
    };
    let main = module
        .functions
        .iter()
        .find(|function| function.name == "main")
        .ok_or_else(|| {
            runtime.error(
                Position {
                    source_id: 0,
                    line: 1,
                    column: 1,
                },
                "missing `@main`",
            )
        })?;
    match runtime.call_user(
        main,
        Vec::new(),
        Position {
            source_id: 0,
            line: 1,
            column: 1,
        },
    )? {
        Control::Normal(_) => Ok(()),
        Control::Return(_) => Ok(()),
        Control::TailCall { .. } => Err(runtime.error(
            Position {
                source_id: 0,
                line: 1,
                column: 1,
            },
            "tail call escaped the main function",
        )),
        Control::Break | Control::Continue => Err(runtime.error(
            Position {
                source_id: 0,
                line: 1,
                column: 1,
            },
            "loop control escaped the main function",
        )),
    }
}

enum Control {
    Normal(Value),
    Return(Value),
    TailCall {
        function: String,
        arguments: Vec<Value>,
        position: Position,
    },
    Break,
    Continue,
}

struct Runtime<'a, R, W, E> {
    module: &'a Module,
    input: R,
    output: W,
    error_output: E,
    root: PathBuf,
    call_depth: usize,
    execution_steps: usize,
    scopes: Vec<HashMap<String, Value>>,
    allow_process: bool,
    arguments: Vec<String>,
    sources: Vec<PathBuf>,
    cancel_flag: Option<Arc<AtomicBool>>,
}

pub(crate) struct VmHost<R, W, E> {
    runtime: Runtime<'static, R, W, E>,
}

static EMPTY_VM_MODULE: Module = Module {
    imports: Vec::new(),
    structs: Vec::new(),
    enums: Vec::new(),
    functions: Vec::new(),
};

impl<R: BufRead, W: Write, E: Write> VmHost<R, W, E> {
    pub(crate) fn new(
        input: R,
        output: W,
        error_output: E,
        project_root: PathBuf,
        allow_process: bool,
        arguments: Vec<String>,
        sources: Vec<PathBuf>,
    ) -> Self {
        let root = std::fs::canonicalize(&project_root).unwrap_or(project_root);
        Self {
            runtime: Runtime {
                module: &EMPTY_VM_MODULE,
                input,
                output,
                error_output,
                root,
                call_depth: 0,
                execution_steps: 0,
                scopes: Vec::new(),
                allow_process,
                arguments,
                sources,
                cancel_flag: None,
            },
        }
    }

    pub(crate) fn set_cancel_flag(&mut self, cancel_flag: Option<Arc<AtomicBool>>) {
        self.runtime.cancel_flag = cancel_flag;
    }

    pub(crate) fn call_standard(
        &mut self,
        module: &str,
        name: &str,
        args: Vec<Value>,
        position: Position,
    ) -> Result<Value, RuntimeError> {
        self.runtime.standard_call(module, name, args, position)
    }

    pub(crate) fn eval_binary(
        &self,
        left: Value,
        operator: BinaryOperator,
        right: Value,
        position: Position,
    ) -> Result<Value, RuntimeError> {
        match (left, operator, right) {
            (Value::Int(a), BinaryOperator::Add, Value::Int(b)) => {
                checked_int(a.checked_add(b), &self.runtime, position)
            }
            (Value::Int(a), BinaryOperator::Subtract, Value::Int(b)) => {
                checked_int(a.checked_sub(b), &self.runtime, position)
            }
            (Value::Int(a), BinaryOperator::Multiply, Value::Int(b)) => {
                checked_int(a.checked_mul(b), &self.runtime, position)
            }
            (Value::Int(_), BinaryOperator::Divide, Value::Int(0))
            | (Value::Int(_), BinaryOperator::Remainder, Value::Int(0)) => {
                Err(self.runtime.error(position, "integer division by zero"))
            }
            (Value::Int(a), BinaryOperator::Divide, Value::Int(b)) => {
                checked_int(a.checked_div(b), &self.runtime, position)
            }
            (Value::Int(a), BinaryOperator::Remainder, Value::Int(b)) => {
                checked_int(a.checked_rem(b), &self.runtime, position)
            }
            (Value::Float(a), BinaryOperator::Add, Value::Float(b)) => Ok(Value::Float(a + b)),
            (Value::Float(a), BinaryOperator::Subtract, Value::Float(b)) => Ok(Value::Float(a - b)),
            (Value::Float(a), BinaryOperator::Multiply, Value::Float(b)) => Ok(Value::Float(a * b)),
            (Value::Float(a), BinaryOperator::Divide, Value::Float(b)) => Ok(Value::Float(a / b)),
            (Value::String(a), BinaryOperator::Less, Value::String(b)) => Ok(Value::Bool(a < b)),
            (Value::String(a), BinaryOperator::LessEqual, Value::String(b)) => {
                Ok(Value::Bool(a <= b))
            }
            (Value::String(a), BinaryOperator::Greater, Value::String(b)) => Ok(Value::Bool(a > b)),
            (Value::String(a), BinaryOperator::GreaterEqual, Value::String(b)) => {
                Ok(Value::Bool(a >= b))
            }
            (a, BinaryOperator::Equal, b) => Ok(Value::Bool(a == b)),
            (a, BinaryOperator::NotEqual, b) => Ok(Value::Bool(a != b)),
            (Value::Int(a), BinaryOperator::Less, Value::Int(b)) => Ok(Value::Bool(a < b)),
            (Value::Int(a), BinaryOperator::LessEqual, Value::Int(b)) => Ok(Value::Bool(a <= b)),
            (Value::Int(a), BinaryOperator::Greater, Value::Int(b)) => Ok(Value::Bool(a > b)),
            (Value::Int(a), BinaryOperator::GreaterEqual, Value::Int(b)) => Ok(Value::Bool(a >= b)),
            (Value::Float(a), BinaryOperator::Less, Value::Float(b)) => Ok(Value::Bool(a < b)),
            (Value::Float(a), BinaryOperator::LessEqual, Value::Float(b)) => {
                Ok(Value::Bool(a <= b))
            }
            (Value::Float(a), BinaryOperator::Greater, Value::Float(b)) => Ok(Value::Bool(a > b)),
            (Value::Float(a), BinaryOperator::GreaterEqual, Value::Float(b)) => {
                Ok(Value::Bool(a >= b))
            }
            (left @ Value::Struct { .. }, operator, right @ Value::Struct { .. })
                if matches!(
                    operator,
                    BinaryOperator::Less
                        | BinaryOperator::LessEqual
                        | BinaryOperator::Greater
                        | BinaryOperator::GreaterEqual
                ) =>
            {
                let ordering = set_value_cmp(&left, &right).ok_or_else(|| {
                    self.runtime
                        .error(position, "struct fields do not support structural ordering")
                })?;
                Ok(Value::Bool(match operator {
                    BinaryOperator::Less => ordering == Ordering::Less,
                    BinaryOperator::LessEqual => ordering != Ordering::Greater,
                    BinaryOperator::Greater => ordering == Ordering::Greater,
                    BinaryOperator::GreaterEqual => ordering != Ordering::Less,
                    _ => unreachable!(),
                }))
            }
            _ => Err(self
                .runtime
                .error(position, "invalid operands for binary operator")),
        }
    }
}

impl<R: BufRead, W: Write, E: Write> Runtime<'_, R, W, E> {
    fn error(&self, position: Position, message: impl Into<String>) -> RuntimeError {
        RuntimeError {
            message: message.into(),
            position,
        }
    }

    fn consume_execution_step(&mut self, position: Position) -> Result<(), RuntimeError> {
        if self.execution_steps >= MAX_EXECUTION_STEPS {
            return Err(self.error(
                position,
                format!("maximum execution step limit ({MAX_EXECUTION_STEPS}) exceeded"),
            ));
        }
        self.execution_steps += 1;
        Ok(())
    }

    fn call_user(
        &mut self,
        function: &FunctionDecl,
        arguments: Vec<Value>,
        mut position: Position,
    ) -> Result<Control, RuntimeError> {
        let mut name = function.name.clone();
        let mut arguments = arguments;
        let mut active_frames = 0;
        let saved_scopes = std::mem::take(&mut self.scopes);
        loop {
            if self.call_depth >= MAX_CALL_DEPTH {
                self.call_depth -= active_frames;
                self.scopes = saved_scopes;
                return Err(self.error(
                    position,
                    format!("maximum function call depth ({MAX_CALL_DEPTH}) exceeded"),
                ));
            }
            let current = self
                .module
                .functions
                .iter()
                .find(|candidate| candidate.name == name)
                .expect("tail calls refer to declared functions");
            if current.parameters.len() != arguments.len() {
                self.call_depth -= active_frames;
                self.scopes = saved_scopes;
                return Err(self.error(
                    position,
                    format!(
                        "function `{}` expects {} argument(s), found {}",
                        current.name,
                        current.parameters.len(),
                        arguments.len()
                    ),
                ));
            }
            self.call_depth += 1;
            active_frames += 1;
            let scope = current
                .parameters
                .iter()
                .zip(arguments)
                .map(|(parameter, value)| (parameter.name.clone(), value))
                .collect();
            self.scopes.push(scope);
            let result = self.execute_statements(&current.body, position);
            self.scopes.pop();
            match result {
                Ok(Control::TailCall {
                    function,
                    arguments: next_arguments,
                    position: tail_position,
                }) => {
                    name = function;
                    arguments = next_arguments;
                    position = tail_position;
                }
                Ok(Control::Return(value) | Control::Normal(value)) => {
                    self.call_depth -= active_frames;
                    self.scopes = saved_scopes;
                    return Ok(Control::Normal(value));
                }
                Ok(Control::Break | Control::Continue) => {
                    self.call_depth -= active_frames;
                    self.scopes = saved_scopes;
                    return Err(self.error(position, "loop control escaped a function"));
                }
                Err(error) => {
                    self.call_depth -= active_frames;
                    self.scopes = saved_scopes;
                    return Err(error);
                }
            }
        }
    }

    fn execute_statements(
        &mut self,
        statements: &[Statement],
        _fallback_position: Position,
    ) -> Result<Control, RuntimeError> {
        for statement in statements {
            let position = match statement {
                Statement::Expression { position, .. }
                | Statement::If { position, .. }
                | Statement::Loop { position, .. }
                | Statement::Match { position, .. }
                | Statement::Stop { position }
                | Statement::Next { position } => *position,
            };
            self.consume_execution_step(position)?;
            let control = match statement {
                Statement::Expression {
                    expression,
                    position,
                } => match self.eval(expression, *position)? {
                    Value::Back(value) => match *value {
                        Value::TailCall {
                            function,
                            arguments,
                        } => Control::TailCall {
                            function,
                            arguments,
                            position: *position,
                        },
                        value => Control::Return(value),
                    },
                    value => Control::Normal(value),
                },
                Statement::If {
                    condition,
                    yes,
                    no,
                    position,
                } => {
                    let Value::Bool(test) = self.eval(condition, *position)? else {
                        return Err(self.error(*position, "conditional expression must be bool"));
                    };
                    self.scopes.push(HashMap::new());
                    let branch_result =
                        self.execute_statements(if test { yes } else { no }, *position);
                    self.scopes.pop();
                    branch_result?
                }
                Statement::Loop {
                    kind,
                    body,
                    position,
                } => self.execute_loop(kind, body, *position)?,
                Statement::Match {
                    target,
                    arms,
                    position,
                } => {
                    let value = self.eval(target, *position)?;
                    let Value::Enum {
                        variant: value_variant,
                        payload,
                        ..
                    } = value
                    else {
                        return Err(self.error(*position, "match target must be an enum value"));
                    };
                    let arm = arms
                        .iter()
                        .find(|arm| arm.variant.as_deref() == Some(value_variant.as_str()))
                        .or_else(|| arms.iter().find(|arm| arm.variant.is_none()));
                    let Some(arm) = arm else {
                        return Err(self.error(
                            *position,
                            format!("non-exhaustive match for variant `{value_variant}`"),
                        ));
                    };
                    let mut arm_scope = HashMap::new();
                    if arm.variant.is_some() {
                        if arm.bindings.len() != payload.len() {
                            return Err(self.error(
                                arm.position,
                                "match arm binding count does not match variant payload",
                            ));
                        }
                        for (binding, item) in arm.bindings.iter().zip(payload) {
                            arm_scope.insert(binding.clone(), item);
                        }
                    }
                    self.scopes.push(arm_scope);
                    let arm_result = self.execute_statements(&arm.body, *position);
                    self.scopes.pop();
                    arm_result?
                }
                Statement::Stop { .. } => Control::Break,
                Statement::Next { .. } => Control::Continue,
            };
            match control {
                Control::Normal(_) => {}
                other => return Ok(other),
            }
        }
        Ok(Control::Normal(Value::Unit))
    }

    fn execute_loop(
        &mut self,
        kind: &LoopKind,
        body: &[Statement],
        position: Position,
    ) -> Result<Control, RuntimeError> {
        match kind {
            LoopKind::Expression(expression) => {
                let loop_value = self.eval(expression, position)?;
                match loop_value {
                    Value::Int(count) => {
                        if count < 0 {
                            return Err(self.error(position, "loop count cannot be negative"));
                        }
                        for _ in 0..count {
                            self.consume_execution_step(position)?;
                            match self.execute_loop_body(body, position)? {
                                Control::Break => break,
                                Control::Return(value) => return Ok(Control::Return(value)),
                                Control::TailCall {
                                    function,
                                    arguments,
                                    position,
                                } => {
                                    return Ok(Control::TailCall {
                                        function,
                                        arguments,
                                        position,
                                    });
                                }
                                Control::Normal(_) | Control::Continue => {}
                            }
                        }
                    }
                    Value::Bool(_) => loop {
                        self.consume_execution_step(position)?;
                        let Value::Bool(test) = self.eval(expression, position)? else {
                            return Err(self.error(position, "loop condition must be bool"));
                        };
                        if !test {
                            break;
                        }
                        match self.execute_loop_body(body, position)? {
                            Control::Break => break,
                            Control::Return(value) => return Ok(Control::Return(value)),
                            Control::TailCall {
                                function,
                                arguments,
                                position,
                            } => {
                                return Ok(Control::TailCall {
                                    function,
                                    arguments,
                                    position,
                                });
                            }
                            Control::Normal(_) | Control::Continue => {}
                        }
                    },
                    _ => return Err(self.error(position, "loop condition must be bool or int")),
                }
            }
            LoopKind::Each { collection, item } => {
                let items = match self.eval(collection, position)? {
                    Value::List(items) | Value::Set(items) => items,
                    Value::PriorityQueue(items) => priority_queue_values(&items)
                        .map_err(|message| self.error(position, message))?,
                    _ => {
                        return Err(self.error(
                            position,
                            "collection loop requires a list, set, or priority queue",
                        ));
                    }
                };
                let mut loop_scope = HashMap::new();
                for value in items {
                    self.consume_execution_step(position)?;
                    loop_scope.clear();
                    loop_scope.insert(item.clone(), value);
                    self.scopes.push(loop_scope);
                    let result = self.execute_statements(body, position);
                    loop_scope = self.scopes.pop().expect("loop scope was just pushed");
                    match result? {
                        Control::Break => break,
                        Control::Return(value) => return Ok(Control::Return(value)),
                        Control::TailCall {
                            function,
                            arguments,
                            position,
                        } => {
                            return Ok(Control::TailCall {
                                function,
                                arguments,
                                position,
                            });
                        }
                        Control::Normal(_) | Control::Continue => {}
                    }
                }
            }
        }
        Ok(Control::Normal(Value::Unit))
    }

    fn execute_loop_body(
        &mut self,
        body: &[Statement],
        position: Position,
    ) -> Result<Control, RuntimeError> {
        self.scopes.push(HashMap::new());
        let result = self.execute_statements(body, position);
        self.scopes.pop();
        result
    }

    fn eval(&mut self, expression: &Expression, position: Position) -> Result<Value, RuntimeError> {
        self.consume_execution_step(position)?;
        match expression {
            Expression::Integer(value) => Ok(Value::Int(*value)),
            Expression::Float(value) => Ok(Value::Float(*value)),
            Expression::String(value) => self.interpolate(value, position),
            Expression::Boolean(value) => Ok(Value::Bool(*value)),
            Expression::Name(name) => self
                .lookup(name)
                .ok_or_else(|| self.error(position, format!("unknown variable `{name}`"))),
            Expression::Field { target, name } => {
                if let Expression::Name(enum_name) = target.as_ref()
                    && let Some(enum_decl) = self.module.enums.iter().find(|e| e.name == *enum_name)
                {
                    let Some((tag, variant)) = enum_decl
                        .variants
                        .iter()
                        .enumerate()
                        .find(|(_, v)| v.name == *name)
                    else {
                        return Err(self.error(
                            position,
                            format!("enum `#{enum_name}` has no variant `{name}`"),
                        ));
                    };
                    if !variant.fields.is_empty() {
                        return Err(self.error(
                            position,
                            format!(
                                "enum variant `{enum_name}.{name}` expects {} argument(s)",
                                variant.fields.len()
                            ),
                        ));
                    }
                    return Ok(Value::Enum {
                        name: enum_name.clone(),
                        variant: name.clone(),
                        tag,
                        payload: Vec::new(),
                    });
                }
                if let Expression::Name(variable) = target.as_ref() {
                    self.consume_execution_step(position)?;
                    let value = self.lookup_ref(variable).ok_or_else(|| {
                        self.error(position, format!("unknown variable `{variable}`"))
                    })?;
                    self.field_value(value, name, position)
                } else {
                    let value = self.eval(target, position)?;
                    self.field_value(&value, name, position)
                }
            }
            Expression::List(items) => Ok(Value::List(
                items
                    .iter()
                    .map(|item| self.eval(item, position))
                    .collect::<Result<_, _>>()?,
            )),
            Expression::Map(entries) => {
                let mut values = BTreeMap::new();
                for (key, expression) in entries {
                    values.insert(key.clone(), self.eval(expression, position)?);
                }
                Ok(Value::Map(Arc::new(values)))
            }
            Expression::Call { callee, arguments } => {
                let args = arguments
                    .iter()
                    .map(|argument| self.eval(argument, position))
                    .collect::<Result<Vec<_>, _>>()?;
                self.call(callee, args, position)
            }
            Expression::Unary { operator, operand } => {
                let operand = self.eval(operand, position)?;
                match (operator, operand) {
                    (UnaryOperator::Negate, Value::Int(value)) => value
                        .checked_neg()
                        .map(Value::Int)
                        .ok_or_else(|| self.error(position, "integer overflow")),
                    (UnaryOperator::Negate, Value::Float(value)) => Ok(Value::Float(-value)),
                    (UnaryOperator::Not, Value::Bool(value)) => Ok(Value::Bool(!value)),
                    (UnaryOperator::Negate, _) => {
                        Err(self.error(position, "unary `-` requires a number"))
                    }
                    (UnaryOperator::Not, _) => Err(self.error(position, "`not` requires bool")),
                }
            }
            Expression::Binary {
                left,
                operator,
                right,
            } => self.eval_binary(left, *operator, right, position),
            Expression::Pipeline { input, stages } => {
                let mut value = self.eval(input, position)?;
                for (index, stage) in stages.iter().enumerate() {
                    value = match stage {
                        PipelineStage::Call { callee, arguments } => {
                            let mut args = Vec::with_capacity(arguments.len() + 1);
                            args.push(value);
                            for argument in arguments {
                                args.push(self.eval(argument, position)?);
                            }
                            let is_tail_call = matches!(
                                stages.get(index + 1),
                                Some(PipelineStage::Return)
                            ) && matches!(callee, Expression::Name(name)
                                        if self.module.functions.iter().any(|function| function.name == *name));
                            if is_tail_call {
                                let Expression::Name(function) = callee else {
                                    unreachable!("tail calls target named functions")
                                };
                                Value::TailCall {
                                    function: function.clone(),
                                    arguments: args,
                                }
                            } else {
                                self.call(callee, args, position)?
                            }
                        }
                        PipelineStage::Bind { name, .. } => {
                            self.bind_or_assign(name, value, position)?;
                            Value::Unit
                        }
                        PipelineStage::Return => {
                            return Ok(Value::Back(Box::new(value)));
                        }
                        PipelineStage::Fallback(fallback) => match value {
                            Value::Option(Some(value)) | Value::Result(Ok(value)) => *value,
                            Value::Option(None) | Value::Result(Err(_)) => {
                                self.eval(fallback, position)?
                            }
                            _ => {
                                return Err(
                                    self.error(position, "fallback requires Option or Result")
                                );
                            }
                        },
                        PipelineStage::FallbackCall { callee, arguments } => match value {
                            Value::Option(Some(value)) | Value::Result(Ok(value)) => *value,
                            Value::Option(None) | Value::Result(Err(_)) => {
                                let mut fallback_arguments = Vec::with_capacity(arguments.len());
                                for argument in arguments {
                                    fallback_arguments.push(self.eval(argument, position)?);
                                }
                                self.call(callee, fallback_arguments, position)?
                            }
                            _ => {
                                return Err(self.error(
                                    position,
                                    "function fallback requires Option or Result",
                                ));
                            }
                        },
                        PipelineStage::OptionResultCall {
                            operation,
                            callee,
                            arguments,
                        } => match (operation, value) {
                            (OptionResultOperation::Map, Value::List(items)) => {
                                let mut extra_arguments = Vec::with_capacity(arguments.len());
                                for argument in arguments {
                                    extra_arguments.push(self.eval(argument, position)?);
                                }
                                let mut mapped = Vec::with_capacity(items.len());
                                for item in items {
                                    let mut callback_arguments = vec![item];
                                    callback_arguments.extend(extra_arguments.iter().cloned());
                                    mapped.push(self.call(callee, callback_arguments, position)?);
                                }
                                Value::List(mapped)
                            }
                            (OptionResultOperation::Map, Value::Option(Some(value))) => {
                                let mut callback_arguments = vec![*value];
                                for argument in arguments {
                                    callback_arguments.push(self.eval(argument, position)?);
                                }
                                Value::Option(Some(Box::new(self.call(
                                    callee,
                                    callback_arguments,
                                    position,
                                )?)))
                            }
                            (OptionResultOperation::Map, Value::Option(None)) => {
                                Value::Option(None)
                            }
                            (OptionResultOperation::Map, Value::Result(Ok(value))) => {
                                let mut callback_arguments = vec![*value];
                                for argument in arguments {
                                    callback_arguments.push(self.eval(argument, position)?);
                                }
                                Value::Result(Ok(Box::new(self.call(
                                    callee,
                                    callback_arguments,
                                    position,
                                )?)))
                            }
                            (OptionResultOperation::Map, Value::Result(Err(error))) => {
                                Value::Result(Err(error))
                            }
                            (OptionResultOperation::MapError, Value::Result(Ok(value))) => {
                                Value::Result(Ok(value))
                            }
                            (OptionResultOperation::MapError, Value::Result(Err(error))) => {
                                let mut callback_arguments = vec![*error];
                                for argument in arguments {
                                    callback_arguments.push(self.eval(argument, position)?);
                                }
                                Value::Result(Err(Box::new(self.call(
                                    callee,
                                    callback_arguments,
                                    position,
                                )?)))
                            }
                            (OptionResultOperation::AndThen, Value::Option(Some(value))) => {
                                let mut callback_arguments = vec![*value];
                                for argument in arguments {
                                    callback_arguments.push(self.eval(argument, position)?);
                                }
                                self.call(callee, callback_arguments, position)?
                            }
                            (OptionResultOperation::AndThen, Value::Option(None)) => {
                                Value::Option(None)
                            }
                            (OptionResultOperation::AndThen, Value::Result(Ok(value))) => {
                                let mut callback_arguments = vec![*value];
                                for argument in arguments {
                                    callback_arguments.push(self.eval(argument, position)?);
                                }
                                self.call(callee, callback_arguments, position)?
                            }
                            (OptionResultOperation::AndThen, Value::Result(Err(error))) => {
                                Value::Result(Err(error))
                            }
                            (_, _) => {
                                return Err(self.error(
                                    position,
                                    "Option/Result callback requires a matching wrapper",
                                ));
                            }
                        },
                        PipelineStage::FilterCall { callee, arguments } => {
                            let Value::List(items) = value else {
                                return Err(self.error(position, "filter callback requires a list"));
                            };
                            let mut extra_arguments = Vec::with_capacity(arguments.len());
                            for argument in arguments {
                                extra_arguments.push(self.eval(argument, position)?);
                            }
                            let mut filtered = Vec::with_capacity(items.len());
                            for item in items {
                                let mut callback_arguments = vec![item.clone()];
                                callback_arguments.extend(extra_arguments.iter().cloned());
                                match self.call(callee, callback_arguments, position)? {
                                    Value::Bool(true) => filtered.push(item),
                                    Value::Bool(false) => {}
                                    _ => {
                                        return Err(self
                                            .error(position, "filter predicate must return bool"));
                                    }
                                }
                            }
                            Value::List(filtered)
                        }
                        PipelineStage::FilterMapCall { callee, arguments } => {
                            let Value::List(items) = value else {
                                return Err(
                                    self.error(position, "filter_map callback requires a list")
                                );
                            };
                            let mut extra_arguments = Vec::with_capacity(arguments.len());
                            for argument in arguments {
                                extra_arguments.push(self.eval(argument, position)?);
                            }
                            let mut filtered = Vec::with_capacity(items.len());
                            for item in items {
                                let mut callback_arguments = vec![item];
                                callback_arguments.extend(extra_arguments.iter().cloned());
                                match self.call(callee, callback_arguments, position)? {
                                    Value::Option(Some(mapped)) => filtered.push(*mapped),
                                    Value::Option(None) => {}
                                    _ => {
                                        return Err(self.error(
                                            position,
                                            "filter_map callback must return Option<T>",
                                        ));
                                    }
                                }
                            }
                            Value::List(filtered)
                        }
                        PipelineStage::ForEachCall { callee, arguments } => {
                            let Value::List(items) = value else {
                                return Err(
                                    self.error(position, "for_each callback requires a list")
                                );
                            };
                            let mut extra_arguments = Vec::with_capacity(arguments.len());
                            for argument in arguments {
                                extra_arguments.push(self.eval(argument, position)?);
                            }
                            for item in items {
                                let mut callback_arguments = vec![item];
                                callback_arguments.extend(extra_arguments.iter().cloned());
                                if self.call(callee, callback_arguments, position)? != Value::Unit {
                                    return Err(
                                        self.error(position, "for_each action must return unit")
                                    );
                                }
                            }
                            Value::Unit
                        }
                        PipelineStage::FoldCall {
                            callee,
                            initial,
                            arguments,
                        } => {
                            let Value::List(items) = value else {
                                return Err(self.error(position, "fold callback requires a list"));
                            };
                            let mut accumulator = self.eval(initial, position)?;
                            let mut extra_arguments = Vec::with_capacity(arguments.len());
                            for argument in arguments {
                                extra_arguments.push(self.eval(argument, position)?);
                            }
                            for item in items {
                                let mut callback_arguments =
                                    Vec::with_capacity(extra_arguments.len() + 2);
                                callback_arguments.push(accumulator);
                                callback_arguments.push(item);
                                callback_arguments.extend(extra_arguments.iter().cloned());
                                accumulator = self.call(callee, callback_arguments, position)?;
                            }
                            accumulator
                        }
                        PipelineStage::Propagate => match value {
                            Value::Option(Some(value)) | Value::Result(Ok(value)) => *value,
                            wrapped @ (Value::Option(None) | Value::Result(Err(_))) => {
                                return Ok(Value::Back(Box::new(wrapped)));
                            }
                            _ => {
                                return Err(
                                    self.error(position, "`propagate` requires Option or Result")
                                );
                            }
                        },
                        PipelineStage::Fail { error_name, body } => match value {
                            Value::Result(Ok(value)) => *value,
                            Value::Result(Err(error)) => {
                                self.scopes
                                    .push(HashMap::from([(error_name.clone(), *error)]));
                                let handled = self.execute_statements(body, position);
                                self.scopes.pop();
                                match handled? {
                                    Control::Return(value) => value,
                                    Control::Normal(_) => {
                                        return Err(self.error(
                                            position,
                                            "a `fail` handler must return a value with `-> back`",
                                        ));
                                    }
                                    Control::Break | Control::Continue => {
                                        return Err(self.error(
                                            position,
                                            "loop control cannot escape a `fail` handler",
                                        ));
                                    }
                                    Control::TailCall {
                                        function,
                                        arguments,
                                        position: tail_position,
                                    } => {
                                        let target = self
                                            .module
                                            .functions
                                            .iter()
                                            .find(|candidate| candidate.name == function)
                                            .expect("tail calls target declared functions");
                                        match self.call_user(target, arguments, tail_position)? {
                                            Control::Normal(value) | Control::Return(value) => {
                                                value
                                            }
                                            _ => {
                                                return Err(self.error(
                                                    position,
                                                    "loop control escaped a fail handler",
                                                ));
                                            }
                                        }
                                    }
                                }
                            }
                            _ => return Err(self.error(position, "`fail` requires Result")),
                        },
                        PipelineStage::LoopEach(_) => {
                            return Err(self.error(
                                position,
                                "collection loop stage must be a loop statement",
                            ));
                        }
                    };
                }
                Ok(value)
            }
        }
    }

    fn eval_binary(
        &mut self,
        left: &Expression,
        operator: BinaryOperator,
        right: &Expression,
        position: Position,
    ) -> Result<Value, RuntimeError> {
        let left = self.eval(left, position)?;
        if operator == BinaryOperator::And {
            let Value::Bool(left) = left else {
                return Err(self.error(position, "`and` requires bool operands"));
            };
            if !left {
                return Ok(Value::Bool(false));
            }
            return match self.eval(right, position)? {
                Value::Bool(right) => Ok(Value::Bool(right)),
                _ => Err(self.error(position, "`and` requires bool operands")),
            };
        }
        if operator == BinaryOperator::Or {
            let Value::Bool(left) = left else {
                return Err(self.error(position, "`or` requires bool operands"));
            };
            if left {
                return Ok(Value::Bool(true));
            }
            return match self.eval(right, position)? {
                Value::Bool(right) => Ok(Value::Bool(right)),
                _ => Err(self.error(position, "`or` requires bool operands")),
            };
        }
        let right = self.eval(right, position)?;
        match (left, operator, right) {
            (Value::Int(a), BinaryOperator::Add, Value::Int(b)) => {
                checked_int(a.checked_add(b), self, position)
            }
            (Value::Int(a), BinaryOperator::Subtract, Value::Int(b)) => {
                checked_int(a.checked_sub(b), self, position)
            }
            (Value::Int(a), BinaryOperator::Multiply, Value::Int(b)) => {
                checked_int(a.checked_mul(b), self, position)
            }
            (Value::Int(_), BinaryOperator::Divide, Value::Int(0))
            | (Value::Int(_), BinaryOperator::Remainder, Value::Int(0)) => {
                Err(self.error(position, "integer division by zero"))
            }
            (Value::Int(a), BinaryOperator::Divide, Value::Int(b)) => {
                checked_int(a.checked_div(b), self, position)
            }
            (Value::Int(a), BinaryOperator::Remainder, Value::Int(b)) => {
                checked_int(a.checked_rem(b), self, position)
            }
            (Value::Float(a), BinaryOperator::Add, Value::Float(b)) => Ok(Value::Float(a + b)),
            (Value::Float(a), BinaryOperator::Subtract, Value::Float(b)) => Ok(Value::Float(a - b)),
            (Value::Float(a), BinaryOperator::Multiply, Value::Float(b)) => Ok(Value::Float(a * b)),
            (Value::Float(a), BinaryOperator::Divide, Value::Float(b)) => Ok(Value::Float(a / b)),
            (Value::String(a), BinaryOperator::Less, Value::String(b)) => Ok(Value::Bool(a < b)),
            (Value::String(a), BinaryOperator::LessEqual, Value::String(b)) => {
                Ok(Value::Bool(a <= b))
            }
            (Value::String(a), BinaryOperator::Greater, Value::String(b)) => Ok(Value::Bool(a > b)),
            (Value::String(a), BinaryOperator::GreaterEqual, Value::String(b)) => {
                Ok(Value::Bool(a >= b))
            }
            (a, BinaryOperator::Equal, b) => Ok(Value::Bool(a == b)),
            (a, BinaryOperator::NotEqual, b) => Ok(Value::Bool(a != b)),
            (Value::Int(a), BinaryOperator::Less, Value::Int(b)) => Ok(Value::Bool(a < b)),
            (Value::Int(a), BinaryOperator::LessEqual, Value::Int(b)) => Ok(Value::Bool(a <= b)),
            (Value::Int(a), BinaryOperator::Greater, Value::Int(b)) => Ok(Value::Bool(a > b)),
            (Value::Int(a), BinaryOperator::GreaterEqual, Value::Int(b)) => Ok(Value::Bool(a >= b)),
            (Value::Float(a), BinaryOperator::Less, Value::Float(b)) => Ok(Value::Bool(a < b)),
            (Value::Float(a), BinaryOperator::LessEqual, Value::Float(b)) => {
                Ok(Value::Bool(a <= b))
            }
            (Value::Float(a), BinaryOperator::Greater, Value::Float(b)) => Ok(Value::Bool(a > b)),
            (Value::Float(a), BinaryOperator::GreaterEqual, Value::Float(b)) => {
                Ok(Value::Bool(a >= b))
            }
            (left @ Value::Struct { .. }, operator, right @ Value::Struct { .. })
                if matches!(
                    operator,
                    BinaryOperator::Less
                        | BinaryOperator::LessEqual
                        | BinaryOperator::Greater
                        | BinaryOperator::GreaterEqual
                ) =>
            {
                let ordering = set_value_cmp(&left, &right).ok_or_else(|| {
                    self.error(position, "struct fields do not support structural ordering")
                })?;
                Ok(Value::Bool(match operator {
                    BinaryOperator::Less => ordering == Ordering::Less,
                    BinaryOperator::LessEqual => ordering != Ordering::Greater,
                    BinaryOperator::Greater => ordering == Ordering::Greater,
                    BinaryOperator::GreaterEqual => ordering != Ordering::Less,
                    _ => unreachable!(),
                }))
            }
            _ => Err(self.error(position, "invalid operands for binary operator")),
        }
    }

    fn call(
        &mut self,
        callee: &Expression,
        arguments: Vec<Value>,
        position: Position,
    ) -> Result<Value, RuntimeError> {
        match callee {
            Expression::Field { target, name }
                if matches!(target.as_ref(), Expression::Name(enum_name)
                    if self.module.enums.iter().any(|e| e.name == *enum_name)) =>
            {
                let Expression::Name(enum_name) = target.as_ref() else {
                    unreachable!()
                };
                let enum_decl = self
                    .module
                    .enums
                    .iter()
                    .find(|e| e.name == *enum_name)
                    .expect("enum exists");
                let Some((tag, variant)) = enum_decl
                    .variants
                    .iter()
                    .enumerate()
                    .find(|(_, v)| v.name == *name)
                else {
                    return Err(self.error(
                        position,
                        format!("enum `#{enum_name}` has no variant `{name}`"),
                    ));
                };
                if variant.fields.len() != arguments.len() {
                    return Err(self.error(
                        position,
                        format!(
                            "enum variant `{enum_name}.{name}` expects {} argument(s), found {}",
                            variant.fields.len(),
                            arguments.len()
                        ),
                    ));
                }
                Ok(Value::Enum {
                    name: enum_name.clone(),
                    variant: name.clone(),
                    tag,
                    payload: arguments,
                })
            }
            Expression::Name(name) => {
                if name == "ProcessOutput" {
                    if arguments.len() != 3 {
                        return Err(self
                            .error(position, "ProcessOutput expects status, stdout, and stderr"));
                    }
                    return Ok(Value::Struct {
                        name: name.clone(),
                        fields: vec![
                            ("status".to_owned(), arguments[0].clone()),
                            ("stdout".to_owned(), arguments[1].clone()),
                            ("stderr".to_owned(), arguments[2].clone()),
                        ],
                    });
                }
                if let Some(struct_decl) =
                    self.module.structs.iter().find(|item| item.name == *name)
                {
                    if struct_decl.fields.len() != arguments.len() {
                        return Err(self.error(
                            position,
                            format!("constructor `{name}` received the wrong number of values"),
                        ));
                    }
                    let fields = struct_decl
                        .fields
                        .iter()
                        .zip(arguments)
                        .map(|(field, value)| (field.name.clone(), value))
                        .collect();
                    return Ok(Value::Struct {
                        name: name.clone(),
                        fields,
                    });
                }
                let function = self
                    .module
                    .functions
                    .iter()
                    .find(|function| function.name == *name)
                    .ok_or_else(|| self.error(position, format!("unknown function `{name}`")))?;
                match self.call_user(function, arguments, position)? {
                    Control::Normal(value) | Control::Return(value) => Ok(value),
                    Control::TailCall {
                        function,
                        arguments,
                        position,
                    } => {
                        let target = self
                            .module
                            .functions
                            .iter()
                            .find(|candidate| candidate.name == function)
                            .expect("tail calls target declared functions");
                        match self.call_user(target, arguments, position)? {
                            Control::Normal(value) | Control::Return(value) => Ok(value),
                            _ => Err(self.error(position, "loop control escaped a function")),
                        }
                    }
                    _ => Err(self.error(position, "loop control escaped a function")),
                }
            }
            Expression::Field { target, name } => {
                let Expression::Name(module_name) = target.as_ref() else {
                    return Err(self.error(position, "function qualifier must be a module name"));
                };
                self.standard_call(module_name, name, arguments, position)
            }
            _ => Err(self.error(position, "invalid function call target")),
        }
    }

    fn standard_call(
        &mut self,
        module: &str,
        name: &str,
        args: Vec<Value>,
        position: Position,
    ) -> Result<Value, RuntimeError> {
        let value = self.standard_call_inner(module, name, args, position)?;
        if estimate_value_bytes(&value, MAX_VALUE_MEMORY_BYTES) > MAX_VALUE_MEMORY_BYTES {
            return Err(self.error(
                position,
                format!("runtime value memory limit ({MAX_VALUE_MEMORY_BYTES} bytes) exceeded"),
            ));
        }
        Ok(value)
    }

    fn standard_call_inner(
        &mut self,
        module: &str,
        name: &str,
        args: Vec<Value>,
        position: Position,
    ) -> Result<Value, RuntimeError> {
        let bad_arity = || {
            self.error(
                position,
                format!("invalid argument count for `{module}.{name}`"),
            )
        };
        match (module, name) {
            ("debug", "format") if args.len() == 1 => Ok(Value::String(args[0].debug_format())),
            ("debug", "print") if args.len() == 1 => {
                let source_path = self
                    .sources
                    .get(position.source_id)
                    .and_then(|path| path.strip_prefix(&self.root).ok());
                let write_result = if let Some(path) = source_path {
                    write!(
                        self.error_output,
                        "{}:{}:{}: ",
                        path.display(),
                        position.line,
                        position.column
                    )
                } else {
                    write!(
                        self.error_output,
                        "<source:{}>:{}:{}: ",
                        position.source_id, position.line, position.column
                    )
                };
                write_result.map_err(|error| {
                    self.error(position, format!("cannot write debug output: {error}"))
                })?;
                self.error_output
                    .write_all(args[0].debug_format().as_bytes())
                    .and_then(|()| self.error_output.write_all(b"\n"))
                    .map_err(|error| {
                        self.error(position, format!("cannot write debug output: {error}"))
                    })?;
                Ok(Value::Unit)
            }
            ("debug", "assert") if args.len() == 1 => match args[0] {
                Value::Bool(true) => Ok(Value::Unit),
                Value::Bool(false) => Err(self.error(position, "assertion failed")),
                _ => Err(self.error(position, "debug.assert expects a boolean")),
            },
            ("debug", "fail") if args.len() == 1 => {
                let Some(message) = string_arg(&args[0]) else {
                    return Err(self.error(position, "debug.fail expects a string"));
                };
                Err(self.error(position, message.to_owned()))
            }
            ("debug", "todo") if args.is_empty() => {
                Err(self.error(position, "not yet implemented"))
            }
            ("debug", "unimplemented") if args.is_empty() => {
                Err(self.error(position, "unimplemented code executed"))
            }
            ("debug", "unreachable") if args.is_empty() => {
                Err(self.error(position, "unreachable code executed"))
            }
            (
                "option" | "result",
                "unwrap_or_default_int"
                | "unwrap_or_default_float"
                | "unwrap_or_default_bool"
                | "unwrap_or_default_string",
            ) if args.len() == 1 => {
                let default = match name {
                    "unwrap_or_default_int" => Value::Int(0),
                    "unwrap_or_default_float" => Value::Float(0.0),
                    "unwrap_or_default_bool" => Value::Bool(false),
                    "unwrap_or_default_string" => Value::String(String::new()),
                    _ => unreachable!("matched default unwrap"),
                };
                match (&args[0], module) {
                    (Value::Option(Some(value)), "option")
                    | (Value::Result(Ok(value)), "result") => Ok((**value).clone()),
                    (Value::Option(None), "option") | (Value::Result(Err(_)), "result") => {
                        Ok(default)
                    }
                    _ => Err(self.error(
                        position,
                        format!("{module}.{name} expects the matching wrapper"),
                    )),
                }
            }
            ("option", "is_some" | "is_none") if args.len() == 1 => match &args[0] {
                Value::Option(value) => Ok(Value::Bool(
                    (name == "is_some" && value.is_some())
                        || (name == "is_none" && value.is_none()),
                )),
                _ => Err(self.error(position, format!("option.{name} expects Option"))),
            },
            ("result", "is_ok" | "is_err") if args.len() == 1 => match &args[0] {
                Value::Result(value) => Ok(Value::Bool(
                    (name == "is_ok" && value.is_ok()) || (name == "is_err" && value.is_err()),
                )),
                _ => Err(self.error(position, format!("result.{name} expects Result"))),
            },
            ("result", "to_option") if args.len() == 1 => match &args[0] {
                Value::Result(Ok(value)) => Ok(Value::Option(Some(value.clone()))),
                Value::Result(Err(_)) => Ok(Value::Option(None)),
                _ => Err(self.error(position, "result.to_option expects Result")),
            },
            ("option", "ok_or") if args.len() == 2 => match &args[0] {
                Value::Option(Some(value)) => Ok(Value::Result(Ok(value.clone()))),
                Value::Option(None) => Ok(Value::Result(Err(Box::new(args[1].clone())))),
                _ => Err(self.error(position, "option.ok_or expects Option")),
            },
            ("option", "unwrap") if args.len() == 1 => match &args[0] {
                Value::Option(Some(value)) => Ok((**value).clone()),
                Value::Option(None) => Err(self.error(position, "option.unwrap called on None")),
                _ => Err(self.error(position, "option.unwrap expects an Option value")),
            },
            ("result", "unwrap") if args.len() == 1 => match &args[0] {
                Value::Result(Ok(value)) => Ok((**value).clone()),
                Value::Result(Err(error)) => Err(self.error(
                    position,
                    format!("result.unwrap called on Err: {}", error.display()),
                )),
                _ => Err(self.error(position, "result.unwrap expects a Result value")),
            },
            ("option", "expect") if args.len() == 2 => match (&args[0], &args[1]) {
                (Value::Option(Some(value)), Value::String(_)) => Ok((**value).clone()),
                (Value::Option(None), Value::String(message)) => {
                    Err(self.error(position, format!("option.expect failed: {message}")))
                }
                (Value::Option(_), _) => {
                    Err(self.error(position, "option.expect expects Option and string"))
                }
                _ => Err(self.error(position, "option.expect expects an Option value")),
            },
            ("result", "expect") if args.len() == 2 => match (&args[0], &args[1]) {
                (Value::Result(Ok(value)), Value::String(_)) => Ok((**value).clone()),
                (Value::Result(Err(error)), Value::String(message)) => Err(self.error(
                    position,
                    format!("result.expect failed: {message}: {}", error.display()),
                )),
                (Value::Result(_), _) => {
                    Err(self.error(position, "result.expect expects Result and string"))
                }
                _ => Err(self.error(position, "result.expect expects a Result value")),
            },
            ("io", "show") if args.len() == 1 => {
                writeln!(self.output, "{}", args[0].display()).map_err(|error| {
                    self.error(position, format!("cannot write stdout: {error}"))
                })?;
                Ok(Value::Unit)
            }
            ("io", "write") if args.len() == 1 => {
                let Some(value) = string_arg(&args[0]) else {
                    return Err(self.error(position, "io.write expects a string"));
                };
                self.output.write_all(value.as_bytes()).map_err(|error| {
                    self.error(position, format!("cannot write stdout: {error}"))
                })?;
                Ok(Value::Unit)
            }
            ("io", "show_error") if args.len() == 1 => {
                let Some(value) = string_arg(&args[0]) else {
                    return Err(self.error(position, "io.show_error expects a string"));
                };
                writeln!(self.error_output, "{value}").map_err(|error| {
                    self.error(position, format!("cannot write stderr: {error}"))
                })?;
                Ok(Value::Unit)
            }
            ("io", "flush") if args.is_empty() => {
                self.output.flush().map_err(|error| {
                    self.error(position, format!("cannot flush stdout: {error}"))
                })?;
                Ok(Value::Unit)
            }
            ("io", "ask") if args.is_empty() => {
                let mut line = String::new();
                match self.input.read_line(&mut line) {
                    Ok(0) => Ok(Value::error_result("end of input")),
                    Ok(_) => {
                        if line.ends_with('\n') {
                            line.pop();
                            if line.ends_with('\r') {
                                line.pop();
                            }
                        }
                        Ok(Value::Result(Ok(Box::new(Value::String(line)))))
                    }
                    Err(error) => Ok(Value::error_result(error.to_string())),
                }
            }
            ("fs", "read") if args.len() == 1 => match string_arg(&args[0]) {
                Some(path) => match self.safe_existing_path(path, position) {
                    Ok(path) => match fs::read_to_string(path) {
                        Ok(content) => Ok(Value::Result(Ok(Box::new(Value::String(content))))),
                        Err(error) => Ok(Value::error_result(error.to_string())),
                    },
                    Err(error) => Ok(Value::error_result(error.message)),
                },
                None => Err(self.error(position, "fs.read expects a string path")),
            },
            ("fs", "read_bytes") if args.len() == 1 => match string_arg(&args[0]) {
                Some(path) => match self.safe_existing_path(path, position) {
                    Ok(path) => match fs::read(path) {
                        Ok(bytes) => Ok(Value::Result(Ok(Box::new(Value::List(
                            bytes
                                .into_iter()
                                .map(|byte| Value::Int(i64::from(byte)))
                                .collect(),
                        ))))),
                        Err(error) => Ok(Value::error_result(error.to_string())),
                    },
                    Err(error) => Ok(Value::error_result(error.message)),
                },
                None => Err(self.error(position, "fs.read_bytes expects a string path")),
            },
            ("fs", "write") if args.len() == 2 => {
                let (Some(content), Some(path)) = (string_arg(&args[0]), string_arg(&args[1]))
                else {
                    return Err(self.error(position, "fs.write expects string content and path"));
                };
                match self.safe_write_path(path, position) {
                    Ok(path) => match write_file_no_follow(&path, content.as_bytes()) {
                        Ok(()) => Ok(Value::Result(Ok(Box::new(Value::Unit)))),
                        Err(error) => Ok(Value::named_error("IoError", error.to_string())),
                    },
                    Err(error) => Ok(Value::named_error("IoError", error.message)),
                }
            }
            ("fs", "write_bytes") if args.len() == 2 => {
                let Value::List(items) = &args[0] else {
                    return Err(
                        self.error(position, "fs.write_bytes expects list<int> and string path")
                    );
                };
                let Some(path) = string_arg(&args[1]) else {
                    return Err(
                        self.error(position, "fs.write_bytes expects list<int> and string path")
                    );
                };
                let mut bytes = Vec::with_capacity(items.len());
                for item in items {
                    let Value::Int(value) = item else {
                        return Err(self.error(
                            position,
                            "fs.write_bytes expects byte integers in list<int>",
                        ));
                    };
                    let Ok(byte) = u8::try_from(*value) else {
                        return Ok(Value::named_error(
                            "IoError",
                            format!("byte value {value} is outside range 0..=255"),
                        ));
                    };
                    bytes.push(byte);
                }
                match self.safe_write_path(path, position) {
                    Ok(path) => match write_file_no_follow(&path, &bytes) {
                        Ok(()) => Ok(Value::Result(Ok(Box::new(Value::Unit)))),
                        Err(error) => Ok(Value::named_error("IoError", error.to_string())),
                    },
                    Err(error) => Ok(Value::named_error("IoError", error.message)),
                }
            }
            ("fs", "exists") if args.len() == 1 => {
                let Some(path) = string_arg(&args[0]) else {
                    return Err(self.error(position, "fs.exists expects a string path"));
                };
                match self.safe_existing_path(path, position) {
                    Ok(path) => Ok(Value::Result(Ok(Box::new(Value::Bool(path.exists()))))),
                    Err(error) if error.message == "path does not exist" => {
                        Ok(Value::Result(Ok(Box::new(Value::Bool(false)))))
                    }
                    Err(error) => Ok(Value::error_result(error.message)),
                }
            }
            ("fs", "is_file" | "is_dir") if args.len() == 1 => {
                let Some(path) = string_arg(&args[0]) else {
                    return Err(self.error(position, format!("fs.{name} expects a string path")));
                };
                match self.safe_existing_path(path, position) {
                    Ok(path) => match fs::metadata(path) {
                        Ok(metadata) => {
                            let matches_kind = if name == "is_file" {
                                metadata.is_file()
                            } else {
                                metadata.is_dir()
                            };
                            Ok(Value::Result(Ok(Box::new(Value::Bool(matches_kind)))))
                        }
                        Err(error) => Ok(Value::error_result(error.to_string())),
                    },
                    Err(error) if error.message == "path does not exist" => {
                        Ok(Value::Result(Ok(Box::new(Value::Bool(false)))))
                    }
                    Err(error) => Ok(Value::error_result(error.message)),
                }
            }
            ("fs", "join") if args.len() == 2 => {
                let (Some(base), Some(child)) = (string_arg(&args[0]), string_arg(&args[1])) else {
                    return Err(self.error(position, "fs.join expects two string paths"));
                };
                Ok(Value::String(
                    Path::new(base).join(child).to_string_lossy().into_owned(),
                ))
            }
            ("fs", "parent" | "file_name" | "extension") if args.len() == 1 => {
                let Some(path) = string_arg(&args[0]) else {
                    return Err(self.error(position, format!("fs.{name} expects a string path")));
                };
                let path = Path::new(path);
                let value = match name {
                    "parent" => path
                        .parent()
                        .filter(|parent| !parent.as_os_str().is_empty())
                        .map(|parent| parent.to_string_lossy().into_owned()),
                    "file_name" => path
                        .file_name()
                        .map(|file_name| file_name.to_string_lossy().into_owned()),
                    _ => path
                        .extension()
                        .map(|extension| extension.to_string_lossy().into_owned()),
                };
                Ok(Value::Option(
                    value.map(|value| Box::new(Value::String(value))),
                ))
            }
            ("fs", "remove") if args.len() == 1 => {
                let Some(path) = string_arg(&args[0]) else {
                    return Err(self.error(position, "fs.remove expects a string path"));
                };
                match self.safe_existing_path(path, position) {
                    Ok(path) => match fs::remove_file(path) {
                        Ok(()) => Ok(Value::Result(Ok(Box::new(Value::Unit)))),
                        Err(error) => Ok(Value::error_result(error.to_string())),
                    },
                    Err(error) => Ok(Value::error_result(error.message)),
                }
            }
            ("fs", "copy" | "rename") if args.len() == 2 => {
                let (Some(source), Some(destination)) =
                    (string_arg(&args[0]), string_arg(&args[1]))
                else {
                    return Err(self.error(
                        position,
                        format!("fs.{name} expects source and destination strings"),
                    ));
                };
                let source = match self.safe_existing_path(source, position) {
                    Ok(source) => source,
                    Err(error) => return Ok(Value::error_result(error.message)),
                };
                let destination = match self.safe_write_path(destination, position) {
                    Ok(destination) => destination,
                    Err(error) => return Ok(Value::error_result(error.message)),
                };
                let result = if name == "copy" {
                    fs::copy(source, destination).map(|_| ())
                } else {
                    fs::rename(source, destination)
                };
                match result {
                    Ok(()) => Ok(Value::Result(Ok(Box::new(Value::Unit)))),
                    Err(error) => Ok(Value::error_result(error.to_string())),
                }
            }
            ("fs", "remove_dir_all") if args.len() == 1 => {
                let Some(path) = string_arg(&args[0]) else {
                    return Err(self.error(position, "fs.remove_dir_all expects a string path"));
                };
                match self.safe_existing_path(path, position) {
                    Ok(resolved) if resolved == self.root => Ok(Value::error_result(
                        "refusing to recursively remove the project root",
                    )),
                    Ok(resolved) => {
                        let requested = self.root.join(path);
                        if fs::symlink_metadata(requested)
                            .is_ok_and(|metadata| metadata.file_type().is_symlink())
                        {
                            return Ok(Value::error_result(
                                "refusing to recursively remove a symbolic link",
                            ));
                        }
                        match fs::remove_dir_all(resolved) {
                            Ok(()) => Ok(Value::Result(Ok(Box::new(Value::Unit)))),
                            Err(error) => Ok(Value::error_result(error.to_string())),
                        }
                    }
                    Err(error) => Ok(Value::error_result(error.message)),
                }
            }
            ("fs", "create_dir_all") if args.len() == 1 => {
                let Some(path) = string_arg(&args[0]) else {
                    return Err(self.error(position, "fs.create_dir_all expects a string path"));
                };
                match self.safe_create_path(path, position) {
                    Ok(path) => match fs::create_dir_all(path) {
                        Ok(()) => Ok(Value::Result(Ok(Box::new(Value::Unit)))),
                        Err(error) => Ok(Value::error_result(error.to_string())),
                    },
                    Err(error) => Ok(Value::error_result(error.message)),
                }
            }
            ("fs", "read_dir") if args.len() == 1 => {
                let Some(path) = string_arg(&args[0]) else {
                    return Err(self.error(position, "fs.read_dir expects a string path"));
                };
                match self.safe_existing_path(path, position) {
                    Ok(path) => match fs::read_dir(path) {
                        Ok(entries) => {
                            let names = entries
                                .map(|entry| {
                                    entry
                                        .map_err(|error| error.to_string())?
                                        .file_name()
                                        .into_string()
                                        .map_err(|_| {
                                            "directory contains a non-UTF-8 entry name".to_owned()
                                        })
                                })
                                .collect::<Result<Vec<_>, _>>();
                            match names {
                                Ok(mut names) => {
                                    names.sort();
                                    Ok(Value::Result(Ok(Box::new(Value::List(
                                        names.into_iter().map(Value::String).collect(),
                                    )))))
                                }
                                Err(error) => Ok(Value::error_result(error)),
                            }
                        }
                        Err(error) => Ok(Value::error_result(error.to_string())),
                    },
                    Err(error) => Ok(Value::error_result(error.message)),
                }
            }
            ("fs", "metadata") if args.len() == 1 => {
                let Some(path) = string_arg(&args[0]) else {
                    return Err(self.error(position, "fs.metadata expects a string path"));
                };
                match self.safe_existing_path(path, position) {
                    Ok(path) => {
                        let metadata = (|| -> Result<Value, String> {
                            let metadata = fs::metadata(path).map_err(|error| error.to_string())?;
                            let size_bytes = i64::try_from(metadata.len())
                                .map_err(|_| "file size exceeds int range".to_owned())?;
                            let modified_ms = metadata
                                .modified()
                                .map_err(|error| error.to_string())?
                                .duration_since(UNIX_EPOCH)
                                .map_err(|error| error.to_string())?
                                .as_millis();
                            let modified_ms = i64::try_from(modified_ms)
                                .map_err(|_| "modification time exceeds int range".to_owned())?;
                            Ok(Value::Struct {
                                name: "FileMetadata".to_owned(),
                                fields: vec![
                                    ("is_file".to_owned(), Value::Bool(metadata.is_file())),
                                    ("is_dir".to_owned(), Value::Bool(metadata.is_dir())),
                                    ("size_bytes".to_owned(), Value::Int(size_bytes)),
                                    ("modified_ms".to_owned(), Value::Int(modified_ms)),
                                    (
                                        "is_readonly".to_owned(),
                                        Value::Bool(metadata.permissions().readonly()),
                                    ),
                                ],
                            })
                        })();
                        match metadata {
                            Ok(metadata) => Ok(Value::Result(Ok(Box::new(metadata)))),
                            Err(error) => Ok(Value::error_result(error)),
                        }
                    }
                    Err(error) => Ok(Value::error_result(error.message)),
                }
            }
            ("text", "trim" | "upper" | "lower") if args.len() == 1 => {
                let Some(value) = string_arg(&args[0]) else {
                    return Err(self.error(position, format!("text.{name} expects string")));
                };
                let value = match name {
                    "trim" => value.trim().to_owned(),
                    "upper" => value.to_uppercase(),
                    _ => value.to_lowercase(),
                };
                Ok(Value::String(value))
            }
            ("text", "append") if args.len() == 2 => {
                let (Some(value), Some(suffix)) = (string_arg(&args[0]), string_arg(&args[1]))
                else {
                    return Err(self.error(position, "text.append expects two strings"));
                };
                let capacity = value
                    .len()
                    .checked_add(suffix.len())
                    .ok_or_else(|| self.error(position, "text length exceeds addressable size"))?;
                let mut result = String::with_capacity(capacity);
                result.push_str(value);
                result.push_str(suffix);
                Ok(Value::String(result))
            }
            ("text", "remove_last") if args.len() == 1 => {
                let Some(value) = string_arg(&args[0]) else {
                    return Err(self.error(position, "text.remove_last expects string"));
                };
                let mut result = value.to_owned();
                if let Some((index, _)) = result.char_indices().next_back() {
                    result.truncate(index);
                }
                Ok(Value::String(result))
            }
            ("text", "clear") if args.len() == 1 => {
                if string_arg(&args[0]).is_none() {
                    return Err(self.error(position, "text.clear expects string"));
                }
                Ok(Value::String(String::new()))
            }
            ("text", "byte_length") if args.len() == 1 => {
                let Some(value) = string_arg(&args[0]) else {
                    return Err(self.error(position, "text.byte_length expects string"));
                };
                let length = i64::try_from(value.len())
                    .map_err(|_| self.error(position, "text byte length exceeds int range"))?;
                Ok(Value::Int(length))
            }
            ("text", "bytes") if args.len() == 1 => {
                let Some(value) = string_arg(&args[0]) else {
                    return Err(self.error(position, "text.bytes expects string"));
                };
                Ok(Value::List(
                    value
                        .as_bytes()
                        .iter()
                        .map(|byte| Value::Int(i64::from(*byte)))
                        .collect(),
                ))
            }
            ("text", "is_empty") if args.len() == 1 => {
                let Some(value) = string_arg(&args[0]) else {
                    return Err(self.error(position, "text.is_empty expects string"));
                };
                Ok(Value::Bool(value.is_empty()))
            }
            ("text", "last") if args.len() == 1 => {
                let Some(value) = string_arg(&args[0]) else {
                    return Err(self.error(position, "text.last expects string"));
                };
                Ok(Value::Option(value.chars().next_back().map(|character| {
                    Box::new(Value::String(character.to_string()))
                })))
            }
            ("text", "insert") if args.len() == 3 => {
                let (Some(value), Value::Int(index), Some(insertion)) =
                    (string_arg(&args[0]), &args[1], string_arg(&args[2]))
                else {
                    return Err(self.error(position, "text.insert expects string, int, string"));
                };
                let Some(byte_index) = string_scalar_byte_index(value, *index, true) else {
                    return Ok(Value::named_error(
                        "BoundsError",
                        "text index out of bounds",
                    ));
                };
                let capacity = value
                    .len()
                    .checked_add(insertion.len())
                    .ok_or_else(|| self.error(position, "text length exceeds addressable size"))?;
                let mut result = String::with_capacity(capacity);
                result.push_str(&value[..byte_index]);
                result.push_str(insertion);
                result.push_str(&value[byte_index..]);
                Ok(Value::Result(Ok(Box::new(Value::String(result)))))
            }
            ("text", "remove") if args.len() == 2 => {
                let (Some(value), Value::Int(index)) = (string_arg(&args[0]), &args[1]) else {
                    return Err(self.error(position, "text.remove expects string and int"));
                };
                let Some(byte_index) = string_scalar_byte_index(value, *index, false) else {
                    return Ok(Value::named_error(
                        "BoundsError",
                        "text index out of bounds",
                    ));
                };
                let character = value[byte_index..]
                    .chars()
                    .next()
                    .expect("valid scalar index must select a character");
                let mut result = String::with_capacity(value.len() - character.len_utf8());
                result.push_str(&value[..byte_index]);
                result.push_str(&value[byte_index + character.len_utf8()..]);
                Ok(Value::Result(Ok(Box::new(Value::String(result)))))
            }
            ("text", "contains" | "starts_with" | "ends_with") if args.len() == 2 => {
                let (Some(value), Some(needle)) = (string_arg(&args[0]), string_arg(&args[1]))
                else {
                    return Err(self.error(position, format!("text.{name} expects two strings")));
                };
                let result = match name {
                    "contains" => value.contains(needle),
                    "starts_with" => value.starts_with(needle),
                    "ends_with" => value.ends_with(needle),
                    _ => unreachable!("matched text predicate"),
                };
                Ok(Value::Bool(result))
            }
            ("text", "find") if args.len() == 2 => {
                let (Some(value), Some(needle)) = (string_arg(&args[0]), string_arg(&args[1]))
                else {
                    return Err(self.error(position, "text.find expects two strings"));
                };
                let index = value
                    .find(needle)
                    .map(i64::try_from)
                    .transpose()
                    .map_err(|_| self.error(position, "text byte index exceeds int range"))?;
                Ok(Value::Option(
                    index.map(|index| Box::new(Value::Int(index))),
                ))
            }
            ("text", "split") if args.len() == 2 => {
                let (Some(value), Some(delimiter)) = (string_arg(&args[0]), string_arg(&args[1]))
                else {
                    return Err(self.error(position, "text.split expects two strings"));
                };
                let parts = if value.is_empty() {
                    Vec::new()
                } else if delimiter.is_empty() {
                    value
                        .chars()
                        .map(|ch| Value::String(ch.to_string()))
                        .collect()
                } else {
                    value
                        .split(delimiter)
                        .map(|part| Value::String(part.to_owned()))
                        .collect()
                };
                Ok(Value::List(parts))
            }
            ("text", "join") if args.len() == 2 => {
                let (Value::List(items), Some(delimiter)) = (&args[0], string_arg(&args[1])) else {
                    return Err(self.error(position, "text.join expects list<string> and string"));
                };
                let items = items
                    .iter()
                    .map(|item| {
                        string_arg(item).ok_or_else(|| {
                            self.error(position, "text.join list contains a non-string")
                        })
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(Value::String(items.join(delimiter)))
            }
            ("text", "replace") if args.len() == 3 => {
                let (Some(value), Some(target), Some(replacement)) = (
                    string_arg(&args[0]),
                    string_arg(&args[1]),
                    string_arg(&args[2]),
                ) else {
                    return Err(self.error(position, "text.replace expects three strings"));
                };
                Ok(Value::String(if target.is_empty() {
                    value.to_owned()
                } else {
                    value.replace(target, replacement)
                }))
            }
            ("collections", "at") if args.len() == 2 => {
                let (Value::List(items), Value::Int(index)) = (&args[0], &args[1]) else {
                    return Err(self.error(position, "collections.at expects list and int"));
                };
                Ok(Value::Option(
                    usize::try_from(*index)
                        .ok()
                        .and_then(|index| items.get(index).cloned().map(Box::new)),
                ))
            }
            ("collections", "list_new") if args.is_empty() => Ok(Value::List(Vec::new())),
            ("collections", "list_with_capacity") if args.len() == 1 => {
                let Value::Int(capacity) = args[0] else {
                    return Err(self.error(position, "collections.list_with_capacity expects int"));
                };
                let Ok(capacity) = usize::try_from(capacity) else {
                    return Ok(Value::named_error(
                        "CapacityError",
                        "list capacity must be non-negative and fit address space",
                    ));
                };
                let mut items = Vec::new();
                if let Err(error) = items.try_reserve_exact(capacity) {
                    return Ok(Value::named_error("CapacityError", error.to_string()));
                }
                Ok(Value::Result(Ok(Box::new(Value::List(items)))))
            }
            ("collections", "last") if args.len() == 1 => {
                let Value::List(items) = &args[0] else {
                    return Err(self.error(position, "collections.last expects a list"));
                };
                Ok(Value::Option(items.last().cloned().map(Box::new)))
            }
            ("collections", "remove_last") if args.len() == 1 => {
                let Value::List(mut items) = args[0].clone() else {
                    return Err(self.error(position, "collections.remove_last expects a list"));
                };
                items.pop();
                Ok(Value::List(items))
            }
            ("collections", "remove_first") if args.len() == 1 => {
                let Value::List(mut items) = args[0].clone() else {
                    return Err(self.error(position, "collections.remove_first expects a list"));
                };
                if !items.is_empty() {
                    items.remove(0);
                }
                Ok(Value::List(items))
            }
            ("collections", "clear") if args.len() == 1 => match &args[0] {
                Value::List(_) => Ok(Value::List(Vec::new())),
                Value::Set(_) => Ok(Value::Set(Vec::new())),
                Value::PriorityQueue(_) => Ok(Value::PriorityQueue(Vec::new())),
                Value::Map(_) => Ok(Value::Map(Arc::new(BTreeMap::new()))),
                _ => Err(self.error(position, "collections.clear expects list, set, or map")),
            },
            ("collections", "extend") if args.len() == 2 => {
                let (Value::List(left), Value::List(right)) = (&args[0], &args[1]) else {
                    return Err(self.error(position, "collections.extend expects two lists"));
                };
                let capacity = left
                    .len()
                    .checked_add(right.len())
                    .ok_or_else(|| self.error(position, "list length exceeds addressable size"))?;
                let mut result = Vec::with_capacity(capacity);
                result.extend(left.iter().cloned());
                result.extend(right.iter().cloned());
                Ok(Value::List(result))
            }
            ("collections", "flatten") if args.len() == 1 => {
                let Value::List(groups) = &args[0] else {
                    return Err(self.error(position, "collections.flatten expects a list of lists"));
                };
                let mut flattened = Vec::new();
                for group in groups {
                    let Value::List(items) = group else {
                        return Err(
                            self.error(position, "collections.flatten expects a list of lists")
                        );
                    };
                    flattened.extend(items.iter().cloned());
                }
                Ok(Value::List(flattened))
            }
            ("collections", "insert") if args.len() == 3 => {
                let (Value::List(items), Value::Int(index)) = (&args[0], &args[1]) else {
                    return Err(self.error(position, "collections.insert expects list and int"));
                };
                let Ok(index) = usize::try_from(*index) else {
                    return Ok(Value::named_error(
                        "BoundsError",
                        "list index out of bounds",
                    ));
                };
                if index > items.len() {
                    return Ok(Value::named_error(
                        "BoundsError",
                        "list index out of bounds",
                    ));
                }
                let mut items = items.clone();
                items.insert(index, args[2].clone());
                Ok(Value::Result(Ok(Box::new(Value::List(items)))))
            }
            ("collections", "swap_remove") if args.len() == 2 => {
                let (Value::List(items), Value::Int(index)) = (&args[0], &args[1]) else {
                    return Err(
                        self.error(position, "collections.swap_remove expects list and int")
                    );
                };
                let Ok(index) = usize::try_from(*index) else {
                    return Ok(Value::named_error(
                        "BoundsError",
                        "list index out of bounds",
                    ));
                };
                if index >= items.len() {
                    return Ok(Value::named_error(
                        "BoundsError",
                        "list index out of bounds",
                    ));
                }
                let mut items = items.clone();
                items.swap_remove(index);
                Ok(Value::Result(Ok(Box::new(Value::List(items)))))
            }
            ("collections", "contains") if args.len() == 2 => {
                let Value::List(items) = &args[0] else {
                    return Err(self.error(position, "collections.contains expects a list"));
                };
                Ok(Value::Bool(items.contains(&args[1])))
            }
            ("collections", "find" | "index_of") if args.len() == 2 => {
                let Value::List(items) = &args[0] else {
                    return Err(self.error(position, format!("collections.{name} expects a list")));
                };
                let index = items.iter().position(|item| item == &args[1]);
                if name == "find" {
                    Ok(Value::Option(
                        index.map(|index| Box::new(items[index].clone())),
                    ))
                } else {
                    Ok(Value::Option(
                        index.map(|index| Box::new(Value::Int(index as i64))),
                    ))
                }
            }
            ("collections", "set_new") if args.is_empty() => Ok(Value::Set(Vec::new())),
            ("collections", "set_add") if args.len() == 2 => {
                let mut arguments = args.into_iter();
                let Some(Value::Set(mut values)) = arguments.next() else {
                    return Err(self.error(position, "collections.set_add expects a set"));
                };
                let Some(value) = arguments.next() else {
                    return Err(self.error(position, "collections.set_add expects a value"));
                };
                set_insert(&mut values, value).map_err(|message| self.error(position, message))?;
                Ok(Value::Set(values))
            }
            ("collections", "set_remove") if args.len() == 2 => {
                let mut arguments = args.into_iter();
                let Some(Value::Set(mut values)) = arguments.next() else {
                    return Err(self.error(position, "collections.set_remove expects a set"));
                };
                let Some(value) = arguments.next() else {
                    return Err(self.error(position, "collections.set_remove expects a value"));
                };
                if !is_orderable_value(&value) {
                    return Err(self.error(
                        position,
                        "set elements must be int, string, or orderable structs",
                    ));
                }
                let index =
                    set_search(&values, &value).map_err(|message| self.error(position, message))?;
                if let Ok(index) = index {
                    values.remove(index);
                }
                Ok(Value::Set(values))
            }
            ("collections", "set_contains") if args.len() == 2 => {
                let Value::Set(values) = &args[0] else {
                    return Err(self.error(position, "collections.set_contains expects a set"));
                };
                let contains = set_contains(values, &args[1])
                    .map_err(|message| self.error(position, message))?;
                Ok(Value::Bool(contains))
            }
            ("collections", "set_union" | "set_intersection" | "set_difference")
                if args.len() == 2 =>
            {
                let (Value::Set(left), Value::Set(right)) = (&args[0], &args[1]) else {
                    return Err(
                        self.error(position, format!("collections.{name} expects two sets"))
                    );
                };
                let result = set_combine(name, left, right)
                    .map_err(|message| self.error(position, message))?;
                Ok(Value::Set(result))
            }
            ("collections", "set_values") if args.len() == 1 => {
                let Value::Set(values) = &args[0] else {
                    return Err(self.error(position, "collections.set_values expects a set"));
                };
                Ok(Value::List(values.clone()))
            }
            ("collections", "priority_queue_new") if args.is_empty() => {
                Ok(Value::PriorityQueue(Vec::new()))
            }
            ("collections", "priority_queue_push") if args.len() == 2 => {
                let (Value::PriorityQueue(values), value) = (&args[0], args[1].clone()) else {
                    return Err(self.error(
                        position,
                        "collections.priority_queue_push expects a priority queue and value",
                    ));
                };
                let mut values = values.clone();
                priority_queue_push(&mut values, value)
                    .map_err(|message| self.error(position, message))?;
                Ok(Value::PriorityQueue(values))
            }
            ("collections", "priority_queue_peek") if args.len() == 1 => {
                let Value::PriorityQueue(values) = &args[0] else {
                    return Err(self.error(
                        position,
                        "collections.priority_queue_peek expects a priority queue",
                    ));
                };
                Ok(Value::Option(values.first().cloned().map(Box::new)))
            }
            ("collections", "priority_queue_remove_max") if args.len() == 1 => {
                let Value::PriorityQueue(values) = &args[0] else {
                    return Err(self.error(
                        position,
                        "collections.priority_queue_remove_max expects a priority queue",
                    ));
                };
                let mut values = values.clone();
                priority_queue_remove_max(&mut values)
                    .map_err(|message| self.error(position, message))?;
                Ok(Value::PriorityQueue(values))
            }
            ("collections", "priority_queue_values") if args.len() == 1 => {
                let Value::PriorityQueue(values) = &args[0] else {
                    return Err(self.error(
                        position,
                        "collections.priority_queue_values expects a priority queue",
                    ));
                };
                Ok(Value::List(
                    priority_queue_values(values)
                        .map_err(|message| self.error(position, message))?,
                ))
            }
            ("collections", "reverse") if args.len() == 1 => {
                let Value::List(mut items) = args[0].clone() else {
                    return Err(self.error(position, "collections.reverse expects a list"));
                };
                items.reverse();
                Ok(Value::List(items))
            }
            ("collections", "dedup") if args.len() == 1 => {
                let Value::List(mut items) = args[0].clone() else {
                    return Err(self.error(position, "collections.dedup expects a list"));
                };
                items.dedup();
                Ok(Value::List(items))
            }
            ("collections", "get") if args.len() == 2 => {
                let (Value::Map(values), Some(key)) = (&args[0], string_arg(&args[1])) else {
                    return Err(self.error(position, "collections.get expects map and string"));
                };
                Ok(Value::Option(values.get(key).cloned().map(Box::new)))
            }
            ("collections", "contains_key") if args.len() == 2 => {
                let (Value::Map(values), Some(key)) = (&args[0], string_arg(&args[1])) else {
                    return Err(
                        self.error(position, "collections.contains_key expects map and string")
                    );
                };
                Ok(Value::Bool(values.contains_key(key)))
            }
            ("collections", "get_or") if args.len() == 3 => {
                let (Value::Map(values), Some(key)) = (&args[0], string_arg(&args[1])) else {
                    return Err(self.error(position, "collections.get_or expects map and string"));
                };
                Ok(values.get(key).cloned().unwrap_or_else(|| args[2].clone()))
            }
            ("collections", "keys") if args.len() == 1 => {
                let Value::Map(values) = &args[0] else {
                    return Err(self.error(position, "collections.keys expects a map"));
                };
                Ok(Value::List(
                    values.keys().cloned().map(Value::String).collect(),
                ))
            }
            ("collections", "values") if args.len() == 1 => {
                let Value::Map(values) = &args[0] else {
                    return Err(self.error(position, "collections.values expects a map"));
                };
                Ok(Value::List(values.values().cloned().collect()))
            }
            ("collections", "add") if args.len() == 2 => {
                let Value::List(mut items) = args[0].clone() else {
                    return Err(self.error(position, "collections.add expects a list"));
                };
                items.push(args[1].clone());
                Ok(Value::List(items))
            }
            ("collections", "prepend") if args.len() == 2 => {
                let Value::List(mut items) = args[0].clone() else {
                    return Err(self.error(position, "collections.prepend expects a list"));
                };
                items.insert(0, args[1].clone());
                Ok(Value::List(items))
            }
            ("collections", "put") if args.len() == 3 => {
                let (Value::Map(mut values), Some(key)) = (args[0].clone(), string_arg(&args[1]))
                else {
                    return Err(self.error(position, "collections.put expects map and string key"));
                };
                Arc::make_mut(&mut values).insert(key.to_owned(), args[2].clone());
                Ok(Value::Map(values))
            }
            ("collections", "drop") if args.len() == 2 => match (&args[0], &args[1]) {
                (Value::List(items), Value::Int(index)) => {
                    let Ok(index) = usize::try_from(*index) else {
                        return Ok(Value::error_result("list index out of bounds"));
                    };
                    if index >= items.len() {
                        Ok(Value::error_result("list index out of bounds"))
                    } else {
                        let mut items = items.clone();
                        items.remove(index);
                        Ok(Value::Result(Ok(Box::new(Value::List(items)))))
                    }
                }
                (Value::Map(values), Value::String(key)) => {
                    let mut values = Arc::clone(values);
                    Arc::make_mut(&mut values).remove(key);
                    Ok(Value::Map(values))
                }
                _ => Err(self.error(position, "collections.drop expects list/int or map/string")),
            },
            ("collections", "take" | "skip") if args.len() == 2 => {
                let (Value::List(items), Value::Int(count)) = (&args[0], &args[1]) else {
                    return Err(self.error(
                        position,
                        format!("collections.{name} expects a list and int"),
                    ));
                };
                let Ok(count) = usize::try_from(*count) else {
                    return Ok(Value::named_error(
                        "BoundsError",
                        "collection count cannot be negative",
                    ));
                };
                let split = count.min(items.len());
                let result = if name == "take" {
                    items[..split].to_vec()
                } else {
                    items[split..].to_vec()
                };
                Ok(Value::Result(Ok(Box::new(Value::List(result)))))
            }
            ("collections", "chunks" | "windows") if args.len() == 2 => {
                let (Value::List(items), Value::Int(size)) = (&args[0], &args[1]) else {
                    return Err(self.error(
                        position,
                        format!("collections.{name} expects a list and int"),
                    ));
                };
                let Ok(size) = usize::try_from(*size) else {
                    return Ok(Value::named_error(
                        "BoundsError",
                        "collection chunk size must be positive",
                    ));
                };
                if size == 0 {
                    return Ok(Value::named_error(
                        "BoundsError",
                        "collection chunk size must be positive",
                    ));
                }
                let groups = if name == "chunks" {
                    items
                        .chunks(size)
                        .map(|chunk| Value::List(chunk.to_vec()))
                        .collect()
                } else {
                    items
                        .windows(size)
                        .map(|window| Value::List(window.to_vec()))
                        .collect()
                };
                Ok(Value::Result(Ok(Box::new(Value::List(groups)))))
            }
            ("collections", "split_at") if args.len() == 2 => {
                let (Value::List(items), Value::Int(index)) = (&args[0], &args[1]) else {
                    return Err(self.error(position, "collections.split_at expects a list and int"));
                };
                let Ok(index) = usize::try_from(*index) else {
                    return Ok(Value::named_error(
                        "BoundsError",
                        "collection split index out of bounds",
                    ));
                };
                if index > items.len() {
                    return Ok(Value::named_error(
                        "BoundsError",
                        "collection split index out of bounds",
                    ));
                }
                Ok(Value::Result(Ok(Box::new(Value::List(vec![
                    Value::List(items[..index].to_vec()),
                    Value::List(items[index..].to_vec()),
                ])))))
            }
            ("collections", "binary_search") if args.len() == 2 => {
                let Value::List(items) = &args[0] else {
                    return Err(self.error(position, "collections.binary_search expects a list"));
                };
                let mut low = 0;
                let mut high = items.len();
                while low < high {
                    let middle = low + (high - low) / 2;
                    let Some(ordering) = set_value_cmp(&items[middle], &args[1]) else {
                        return Err(self.error(
                            position,
                            "collections.binary_search expects matching int or string values",
                        ));
                    };
                    if ordering == Ordering::Less {
                        low = middle + 1;
                    } else {
                        high = middle;
                    }
                }
                let found = items
                    .get(low)
                    .filter(|item| set_value_cmp(item, &args[1]) == Some(Ordering::Equal))
                    .map(|_| {
                        i64::try_from(low)
                            .map(Value::Int)
                            .map(Box::new)
                            .map_err(|_| {
                                self.error(
                                    position,
                                    "collections.binary_search index exceeds int range",
                                )
                            })
                    })
                    .transpose()?;
                Ok(Value::Option(found))
            }
            ("collections", "copy") if args.len() == 1 => {
                let Value::List(items) = &args[0] else {
                    return Err(self.error(position, "collections.copy expects a list"));
                };
                Ok(Value::List(items.clone()))
            }
            ("collections", "fill") if args.len() == 2 => {
                let Value::List(items) = &args[0] else {
                    return Err(self.error(position, "collections.fill expects a list and value"));
                };
                Ok(Value::List(vec![args[1].clone(); items.len()]))
            }
            ("collections", "count") if args.len() == 1 => match &args[0] {
                Value::List(items) => Ok(Value::Int(items.len() as i64)),
                Value::Set(items) => Ok(Value::Int(items.len() as i64)),
                Value::PriorityQueue(items) => Ok(Value::Int(items.len() as i64)),
                Value::Map(values) => Ok(Value::Int(values.len() as i64)),
                Value::String(value) => Ok(Value::Int(value.chars().count() as i64)),
                _ => Err(self.error(
                    position,
                    "collections.count expects list, set, priority queue, map, or string",
                )),
            },
            ("collections", "any" | "all") if args.len() == 1 => {
                let Value::List(items) = &args[0] else {
                    return Err(self.error(position, format!("collections.{name} expects a list")));
                };
                let mut result = name == "all";
                for item in items {
                    let Value::Bool(value) = item else {
                        return Err(
                            self.error(position, format!("collections.{name} expects list<bool>"))
                        );
                    };
                    if name == "any" && *value {
                        result = true;
                    } else if name == "all" && !*value {
                        result = false;
                    }
                }
                Ok(Value::Bool(result))
            }
            ("collections", "sum" | "product") if args.len() == 1 => {
                let Value::List(items) = &args[0] else {
                    return Err(self.error(position, format!("collections.{name} expects a list")));
                };
                let mut total: i64 = if name == "sum" { 0 } else { 1 };
                for item in items {
                    let Value::Int(value) = item else {
                        return Err(
                            self.error(position, format!("collections.{name} expects list<int>"))
                        );
                    };
                    let next = if name == "sum" {
                        total.checked_add(*value)
                    } else {
                        total.checked_mul(*value)
                    };
                    let Some(next) = next else {
                        return Ok(Value::named_error(
                            "OverflowError",
                            format!("integer overflow in collection {name}"),
                        ));
                    };
                    total = next;
                }
                Ok(Value::Result(Ok(Box::new(Value::Int(total)))))
            }
            ("collections", "min" | "max") if args.len() == 1 => {
                let Value::List(items) = &args[0] else {
                    return Err(self.error(position, format!("collections.{name} expects a list")));
                };
                let mut best: Option<&Value> = None;
                for item in items {
                    if !matches!(item, Value::Int(_) | Value::String(_)) {
                        return Err(self.error(
                            position,
                            format!("collections.{name} expects list<int> or list<string>"),
                        ));
                    }
                    let Some(current) = best else {
                        best = Some(item);
                        continue;
                    };
                    let ordering = set_value_cmp(item, current).ok_or_else(|| {
                        self.error(
                            position,
                            format!("collections.{name} expects list elements of one type"),
                        )
                    })?;
                    if (name == "min" && ordering == Ordering::Less)
                        || (name == "max" && ordering == Ordering::Greater)
                    {
                        best = Some(item);
                    }
                }
                Ok(Value::Option(best.cloned().map(Box::new)))
            }
            ("collections", "sort") if args.len() == 1 => match &args[0] {
                Value::List(items)
                    if items.iter().all(is_orderable_value)
                        && items
                            .windows(2)
                            .all(|pair| set_value_cmp(&pair[0], &pair[1]).is_some()) =>
                {
                    let mut items = items.clone();
                    items.sort_by(|left, right| {
                        set_value_cmp(left, right).unwrap_or(Ordering::Equal)
                    });
                    Ok(Value::List(items))
                }
                _ => Err(self.error(
                    position,
                    "collections.sort expects primitive values or orderable structs",
                )),
            },
            ("collections", "map_new") if args.is_empty() => {
                Ok(Value::Map(Arc::new(BTreeMap::new())))
            }
            (
                "char",
                "is_alphabetic" | "is_numeric" | "is_alphanumeric" | "is_whitespace"
                | "is_uppercase" | "is_lowercase",
            ) if args.len() == 1 => {
                let Some(value) = string_arg(&args[0]) else {
                    return Err(self.error(position, format!("char.{name} expects string")));
                };
                let character = single_char(value);
                let result = character.is_some_and(|character| match name {
                    "is_alphabetic" => character.is_alphabetic(),
                    "is_numeric" => character.is_numeric(),
                    "is_alphanumeric" => character.is_alphanumeric(),
                    "is_whitespace" => character.is_whitespace(),
                    "is_uppercase" => character.is_uppercase(),
                    "is_lowercase" => character.is_lowercase(),
                    _ => unreachable!("matched character predicate"),
                });
                Ok(Value::Bool(result))
            }
            ("char", "digit_value") if args.len() == 1 => {
                let Some(value) = string_arg(&args[0]) else {
                    return Err(self.error(position, "char.digit_value expects string"));
                };
                let digit = single_char(value)
                    .and_then(|character| character.to_digit(10))
                    .map(|digit| Box::new(Value::Int(i64::from(digit))));
                Ok(Value::Option(digit))
            }
            ("convert", "int_to_float") if args.len() == 1 => match args[0] {
                Value::Int(value) => Ok(Value::Float(value as f64)),
                _ => Err(self.error(position, "convert.int_to_float expects int")),
            },
            ("convert", "float_to_int") if args.len() == 1 => match args[0] {
                Value::Float(value) => Ok(float_to_int_result(value.trunc(), "float-to-int")),
                _ => Err(self.error(position, "convert.float_to_int expects float")),
            },
            ("convert", "to_int") if args.len() == 1 => match string_arg(&args[0]) {
                Some(value) => match value.parse::<i64>() {
                    Ok(value) => Ok(Value::Result(Ok(Box::new(Value::Int(value))))),
                    Err(error) => Ok(Value::error_result(error.to_string())),
                },
                None => Err(self.error(position, "convert.to_int expects string")),
            },
            ("convert", "to_float") if args.len() == 1 => match string_arg(&args[0]) {
                Some(value) => match value.parse::<f64>() {
                    Ok(value) if value.is_finite() => {
                        Ok(Value::Result(Ok(Box::new(Value::Float(value)))))
                    }
                    _ => Ok(Value::error_result("invalid float")),
                },
                None => Err(self.error(position, "convert.to_float expects string")),
            },
            ("convert", "to_str") if args.len() == 1 => Ok(Value::String(args[0].display())),
            ("math", "abs") if args.len() == 1 => match args[0] {
                Value::Int(value) => match value.checked_abs() {
                    Some(value) => Ok(Value::Result(Ok(Box::new(Value::Int(value))))),
                    None => Ok(Value::named_error(
                        "OverflowError",
                        "integer absolute value overflow",
                    )),
                },
                _ => Err(self.error(position, "math.abs expects int")),
            },
            ("math", "checked_neg") if args.len() == 1 => match args[0] {
                Value::Int(value) => Ok(Value::Option(
                    value.checked_neg().map(|value| Box::new(Value::Int(value))),
                )),
                _ => Err(self.error(position, "math.checked_neg expects int")),
            },
            (
                "math",
                "checked_add" | "checked_sub" | "checked_mul" | "checked_div" | "checked_rem",
            ) if args.len() == 2 => {
                let (Value::Int(left), Value::Int(right)) = (&args[0], &args[1]) else {
                    return Err(self.error(position, format!("math.{name} expects ints")));
                };
                let value = match name {
                    "checked_add" => left.checked_add(*right),
                    "checked_sub" => left.checked_sub(*right),
                    "checked_mul" => left.checked_mul(*right),
                    "checked_div" => left.checked_div(*right),
                    "checked_rem" => left.checked_rem(*right),
                    _ => unreachable!("matched checked integer operation"),
                };
                Ok(Value::Option(
                    value.map(|value| Box::new(Value::Int(value))),
                ))
            }
            ("math", "saturating_neg" | "wrapping_neg") if args.len() == 1 => {
                let Value::Int(value) = args[0] else {
                    return Err(self.error(position, format!("math.{name} expects int")));
                };
                let value = if name == "saturating_neg" {
                    value.saturating_neg()
                } else {
                    value.wrapping_neg()
                };
                Ok(Value::Int(value))
            }
            (
                "math",
                "saturating_add" | "saturating_sub" | "saturating_mul" | "wrapping_add"
                | "wrapping_sub" | "wrapping_mul" | "bit_xor" | "bit_and" | "shr_u",
            ) if args.len() == 2 => {
                let (Value::Int(left), Value::Int(right)) = (&args[0], &args[1]) else {
                    return Err(self.error(position, format!("math.{name} expects ints")));
                };
                let value = match name {
                    "saturating_add" => left.saturating_add(*right),
                    "saturating_sub" => left.saturating_sub(*right),
                    "saturating_mul" => left.saturating_mul(*right),
                    "wrapping_add" => left.wrapping_add(*right),
                    "wrapping_sub" => left.wrapping_sub(*right),
                    "wrapping_mul" => left.wrapping_mul(*right),
                    "bit_xor" => left ^ right,
                    "bit_and" => left & right,
                    "shr_u" => {
                        let shift = (*right).clamp(0, 63) as u32;
                        ((*left as u64) >> shift) as i64
                    }
                    _ => unreachable!("matched saturating or wrapping integer operation"),
                };
                Ok(Value::Int(value))
            }
            ("math", "saturating_div" | "saturating_rem" | "wrapping_div" | "wrapping_rem")
                if args.len() == 2 =>
            {
                let (Value::Int(left), Value::Int(right)) = (&args[0], &args[1]) else {
                    return Err(self.error(position, format!("math.{name} expects ints")));
                };
                match integer_division(name, *left, *right) {
                    Ok(value) => Ok(Value::Result(Ok(Box::new(Value::Int(value))))),
                    Err(message) => Ok(Value::named_error("MathError", message)),
                }
            }
            ("math", "pow") if args.len() == 2 => match (&args[0], &args[1]) {
                (Value::Int(base), Value::Int(exponent)) => {
                    let Ok(exponent) = u32::try_from(*exponent) else {
                        return Ok(Value::named_error(
                            "MathError",
                            "integer exponent must be non-negative and fit u32",
                        ));
                    };
                    match base.checked_pow(exponent) {
                        Some(value) => Ok(Value::Result(Ok(Box::new(Value::Int(value))))),
                        None => Ok(Value::named_error("MathError", "integer power overflow")),
                    }
                }
                (Value::Float(base), Value::Float(exponent)) => {
                    Ok(Value::Float(base.powf(*exponent)))
                }
                _ => Err(self.error(position, "math.pow expects matching numeric values")),
            },
            ("math", "sqrt" | "cbrt" | "sin" | "cos" | "tan") if args.len() == 1 => {
                let Value::Float(value) = args[0] else {
                    return Err(self.error(position, format!("math.{name} expects float")));
                };
                let result = match name {
                    "sqrt" => value.sqrt(),
                    "cbrt" => value.cbrt(),
                    "sin" => value.sin(),
                    "cos" => value.cos(),
                    "tan" => value.tan(),
                    _ => unreachable!("matched math function"),
                };
                Ok(Value::Float(result))
            }
            ("math", "is_nan" | "is_infinite" | "is_finite") if args.len() == 1 => {
                let Value::Float(value) = args[0] else {
                    return Err(self.error(position, format!("math.{name} expects float")));
                };
                let result = match name {
                    "is_nan" => value.is_nan(),
                    "is_infinite" => value.is_infinite(),
                    "is_finite" => value.is_finite(),
                    _ => unreachable!("matched math function"),
                };
                Ok(Value::Bool(result))
            }
            ("math", "min" | "max") if args.len() == 2 => numeric_min_max(name, &args[0], &args[1])
                .ok_or_else(|| {
                    self.error(
                        position,
                        format!("math.{name} expects matching numeric values"),
                    )
                }),
            ("math", "round") if args.len() == 1 => match args[0] {
                Value::Float(value) => Ok(float_to_int_result(value.round(), "rounded")),
                _ => Err(self.error(position, "math.round expects float")),
            },
            ("math", "floor" | "ceil" | "trunc") if args.len() == 1 => {
                let Value::Float(value) = args[0] else {
                    return Err(self.error(position, format!("math.{name} expects float")));
                };
                let rounded = match name {
                    "floor" => value.floor(),
                    "ceil" => value.ceil(),
                    "trunc" => value.trunc(),
                    _ => unreachable!("matched rounding function"),
                };
                Ok(float_to_int_result(rounded, name))
            }
            ("math", "clamp") if args.len() == 3 => match (&args[0], &args[1], &args[2]) {
                (Value::Int(value), Value::Int(min), Value::Int(max)) => {
                    if min > max {
                        Ok(Value::named_error("RangeError", "minimum exceeds maximum"))
                    } else {
                        Ok(Value::Result(Ok(Box::new(Value::Int(
                            (*value).clamp(*min, *max),
                        )))))
                    }
                }
                (Value::Float(value), Value::Float(min), Value::Float(max)) => {
                    if min.is_nan() || max.is_nan() || min > max {
                        Ok(Value::named_error("RangeError", "invalid clamp bounds"))
                    } else {
                        Ok(Value::Result(Ok(Box::new(Value::Float(
                            (*value).clamp(*min, *max),
                        )))))
                    }
                }
                _ => Err(self.error(position, "math.clamp expects three matching numeric values")),
            },
            ("sys", "args") if args.is_empty() => Ok(Value::List(
                self.arguments.iter().cloned().map(Value::String).collect(),
            )),
            ("sys", "target_os") if args.is_empty() => {
                Ok(Value::String(std::env::consts::OS.to_owned()))
            }
            ("sys", "now") if args.is_empty() => {
                let millis = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_err(|error| self.error(position, format!("system clock error: {error}")))?
                    .as_millis();
                let millis = i64::try_from(millis)
                    .map_err(|_| self.error(position, "system time is outside int range"))?;
                Ok(Value::Int(millis))
            }
            ("sys", "wait") if args.len() == 1 => {
                let Value::Int(millis) = args[0] else {
                    return Err(self.error(position, "sys.wait expects int milliseconds"));
                };
                let millis = u64::try_from(millis).map_err(|_| {
                    self.error(position, "sys.wait duration is outside supported range")
                })?;
                if millis > i32::MAX as u64 {
                    return Err(
                        self.error(position, "sys.wait duration is outside supported range")
                    );
                }
                if let Some(flag) = &self.cancel_flag {
                    let deadline = Instant::now() + Duration::from_millis(millis);
                    loop {
                        if flag.load(AtomicOrdering::Relaxed) {
                            return Err(self.error(position, "__FLOW_CANCELLED__"));
                        }
                        let now = Instant::now();
                        if now >= deadline {
                            break;
                        }
                        let remaining = deadline - now;
                        thread::sleep(remaining.min(Duration::from_millis(5)));
                    }
                } else {
                    std::thread::sleep(std::time::Duration::from_millis(millis));
                }
                Ok(Value::Unit)
            }
            ("sys", "run") if args.len() == 1 => {
                if !self.allow_process {
                    return Ok(Value::named_error(
                        "CapabilityDenied",
                        "run FlowCode with --allow-process to enable sys.run",
                    ));
                }
                let Value::List(argv) = &args[0] else {
                    return Err(self.error(position, "sys.run expects list<string>"));
                };
                let Some(program) = argv.first().and_then(string_arg) else {
                    return Ok(Value::named_error(
                        "ProcessError",
                        "sys.run requires a non-empty argv list",
                    ));
                };
                let arguments = argv
                    .iter()
                    .skip(1)
                    .map(|argument| {
                        string_arg(argument).ok_or_else(|| {
                            self.error(position, "sys.run argv must contain only strings")
                        })
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                match run_subprocess_with_limits_and_cancel(
                    program,
                    &arguments,
                    &self.root,
                    MAX_PROCESS_TIMEOUT_MS,
                    self.cancel_flag.as_deref(),
                ) {
                    Ok((code, stdout_bytes, stderr_bytes)) => {
                        Ok(Value::Result(Ok(Box::new(Value::Struct {
                            name: "ProcessOutput".to_owned(),
                            fields: vec![
                                ("status".to_owned(), Value::Int(code.into())),
                                (
                                    "stdout".to_owned(),
                                    Value::String(String::from_utf8_lossy(&stdout_bytes).into()),
                                ),
                                (
                                    "stderr".to_owned(),
                                    Value::String(String::from_utf8_lossy(&stderr_bytes).into()),
                                ),
                            ],
                        }))))
                    }
                    Err(message) if message == "__FLOW_CANCELLED__" => {
                        Err(self.error(position, "__FLOW_CANCELLED__"))
                    }
                    Err(message) => Ok(Value::named_error("ProcessError", message)),
                }
            }
            _ => Err(bad_arity()),
        }
    }

    fn interpolate(
        &self,
        literal: &crate::lexer::StringLiteral,
        position: Position,
    ) -> Result<Value, RuntimeError> {
        let mut output = String::new();
        for part in &literal.parts {
            match part {
                StringPart::Text(text) => output.push_str(text),
                StringPart::Interpolation(name) => {
                    let value = self.lookup(name).ok_or_else(|| {
                        self.error(
                            position,
                            format!("unknown variable `{name}` in string interpolation"),
                        )
                    })?;
                    output.push_str(&value.display());
                }
            }
        }
        Ok(Value::String(output))
    }

    fn lookup(&self, name: &str) -> Option<Value> {
        self.lookup_ref(name).cloned()
    }

    fn lookup_ref(&self, name: &str) -> Option<&Value> {
        self.scopes.iter().rev().find_map(|scope| scope.get(name))
    }

    fn field_value(
        &self,
        value: &Value,
        name: &str,
        position: Position,
    ) -> Result<Value, RuntimeError> {
        match value {
            Value::Struct { fields, .. } => fields
                .iter()
                .find(|(field, _)| field == name)
                .map(|(_, value)| value.clone())
                .ok_or_else(|| self.error(position, format!("unknown structure field `{name}`"))),
            _ => Err(self.error(position, "field access requires a structure")),
        }
    }

    fn bind_or_assign(
        &mut self,
        name: &str,
        value: Value,
        position: Position,
    ) -> Result<(), RuntimeError> {
        for scope in self.scopes.iter_mut().rev() {
            if let Some(existing) = scope.get_mut(name) {
                *existing = value;
                return Ok(());
            }
        }
        let scope = self.scopes.last_mut().ok_or_else(|| RuntimeError {
            message: "variable binding outside function".to_owned(),
            position,
        })?;
        scope.insert(name.to_owned(), value);
        Ok(())
    }

    fn safe_existing_path(&self, path: &str, position: Position) -> Result<PathBuf, RuntimeError> {
        let requested = Path::new(path);
        if requested.is_absolute()
            || requested.components().any(|component| {
                matches!(
                    component,
                    Component::ParentDir | Component::RootDir | Component::Prefix(_)
                )
            })
        {
            return Err(self.error(position, "file path must remain inside the project root"));
        }
        let resolved = self.root.join(requested).canonicalize().map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                self.error(position, "path does not exist")
            } else {
                self.error(position, error.to_string())
            }
        })?;
        if !resolved.starts_with(&self.root) {
            return Err(self.error(position, "file path must remain inside the project root"));
        }
        Ok(resolved)
    }

    fn safe_write_path(&self, path: &str, position: Position) -> Result<PathBuf, RuntimeError> {
        let requested = Path::new(path);
        if requested.as_os_str().is_empty()
            || requested.is_absolute()
            || requested.components().any(|component| {
                matches!(
                    component,
                    Component::ParentDir | Component::RootDir | Component::Prefix(_)
                )
            })
        {
            return Err(self.error(position, "file path must remain inside the project root"));
        }
        let target = self.root.join(requested);
        if let Ok(meta) = fs::symlink_metadata(&target) {
            if meta.file_type().is_symlink() {
                return Err(self.error(position, "refusing to write through symlink"));
            }
            return self.safe_existing_path(path, position);
        }
        let parent = target
            .parent()
            .unwrap_or(&self.root)
            .canonicalize()
            .map_err(|error| self.error(position, error.to_string()))?;
        if !parent.starts_with(&self.root) {
            return Err(self.error(position, "file path must remain inside the project root"));
        }
        Ok(parent.join(target.file_name().unwrap_or_default()))
    }

    fn safe_create_path(&self, path: &str, position: Position) -> Result<PathBuf, RuntimeError> {
        let requested = Path::new(path);
        if requested.as_os_str().is_empty()
            || requested.is_absolute()
            || requested.components().any(|component| {
                matches!(
                    component,
                    Component::ParentDir | Component::RootDir | Component::Prefix(_)
                )
            })
        {
            return Err(self.error(position, "file path must remain inside the project root"));
        }

        let mut candidate = self.root.clone();
        for component in requested.components() {
            let Component::Normal(name) = component else {
                continue;
            };
            candidate.push(name);
            match fs::symlink_metadata(&candidate) {
                Ok(_) => {
                    candidate = candidate.canonicalize().map_err(|error| {
                        self.error(position, format!("cannot resolve directory path: {error}"))
                    })?;
                    if !candidate.starts_with(&self.root) {
                        return Err(
                            self.error(position, "file path must remain inside the project root")
                        );
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(self.error(position, error.to_string())),
            }
        }
        Ok(candidate)
    }
}

fn checked_int<R: BufRead, W: Write, E: Write>(
    value: Option<i64>,
    runtime: &Runtime<'_, R, W, E>,
    position: Position,
) -> Result<Value, RuntimeError> {
    value
        .map(Value::Int)
        .ok_or_else(|| runtime.error(position, "integer overflow"))
}

fn string_arg(value: &Value) -> Option<&str> {
    if let Value::String(value) = value {
        Some(value)
    } else {
        None
    }
}

fn set_value_cmp(left: &Value, right: &Value) -> Option<Ordering> {
    match (left, right) {
        (Value::Int(left), Value::Int(right)) => Some(left.cmp(right)),
        (Value::String(left), Value::String(right)) => Some(left.cmp(right)),
        (
            Value::Struct {
                name: left_name,
                fields: left_fields,
            },
            Value::Struct {
                name: right_name,
                fields: right_fields,
            },
        ) if left_name == right_name && left_fields.len() == right_fields.len() => {
            for ((left_field, left_value), (right_field, right_value)) in
                left_fields.iter().zip(right_fields)
            {
                if left_field != right_field {
                    return None;
                }
                let ordering = set_value_cmp(left_value, right_value)?;
                if ordering != Ordering::Equal {
                    return Some(ordering);
                }
            }
            Some(Ordering::Equal)
        }
        _ => None,
    }
}

fn is_orderable_value(value: &Value) -> bool {
    match value {
        Value::Int(_) | Value::String(_) => true,
        Value::Struct { fields, .. } => fields.iter().all(|(_, value)| is_orderable_value(value)),
        _ => false,
    }
}

fn priority_queue_push(values: &mut Vec<Value>, value: Value) -> Result<(), &'static str> {
    if !matches!(&value, Value::Int(_) | Value::String(_)) {
        return Err("priority queue elements must be int or string");
    }
    if values
        .iter()
        .any(|existing| set_value_cmp(existing, &value).is_none())
    {
        return Err("priority queue elements must have the same type");
    }

    values.push(value);
    let mut index = values.len() - 1;
    while index > 0 {
        let parent = (index - 1) / 2;
        if set_value_cmp(&values[index], &values[parent])
            .ok_or("priority queue elements must have the same type")?
            != Ordering::Greater
        {
            break;
        }
        values.swap(index, parent);
        index = parent;
    }
    Ok(())
}

fn priority_queue_remove_max(values: &mut Vec<Value>) -> Result<Option<Value>, &'static str> {
    if values.is_empty() {
        return Ok(None);
    }

    let maximum = values.swap_remove(0);
    let mut index = 0;
    while index < values.len() {
        let left = index * 2 + 1;
        if left >= values.len() {
            break;
        }
        let right = left + 1;
        let larger_child = if right < values.len()
            && set_value_cmp(&values[right], &values[left])
                .ok_or("priority queue elements must have the same type")?
                == Ordering::Greater
        {
            right
        } else {
            left
        };
        if set_value_cmp(&values[larger_child], &values[index])
            .ok_or("priority queue elements must have the same type")?
            != Ordering::Greater
        {
            break;
        }
        values.swap(index, larger_child);
        index = larger_child;
    }
    Ok(Some(maximum))
}

fn priority_queue_values(values: &[Value]) -> Result<Vec<Value>, &'static str> {
    let mut heap = values.to_vec();
    let mut ordered = Vec::with_capacity(heap.len());
    while let Some(maximum) = priority_queue_remove_max(&mut heap)? {
        ordered.push(maximum);
    }
    Ok(ordered)
}

fn set_search(values: &[Value], value: &Value) -> Result<Result<usize, usize>, &'static str> {
    if !is_orderable_value(value) {
        return Err("set elements must be int, string, or orderable structs");
    }
    let mut matching_type = true;
    let result = values.binary_search_by(|existing| {
        set_value_cmp(existing, value).unwrap_or_else(|| {
            matching_type = false;
            Ordering::Equal
        })
    });
    if matching_type {
        Ok(result)
    } else {
        Err("set elements must have the same type")
    }
}

fn set_insert(values: &mut Vec<Value>, value: Value) -> Result<(), &'static str> {
    match set_search(values, &value)? {
        Ok(_) => {}
        Err(index) => values.insert(index, value),
    }
    Ok(())
}

fn set_contains(values: &[Value], value: &Value) -> Result<bool, &'static str> {
    Ok(set_search(values, value)?.is_ok())
}

fn set_combine(
    operation: &str,
    left: &[Value],
    right: &[Value],
) -> Result<Vec<Value>, &'static str> {
    let mut result = Vec::with_capacity(match operation {
        "set_union" => left.len().saturating_add(right.len()),
        "set_intersection" => left.len().min(right.len()),
        "set_difference" => left.len(),
        _ => unreachable!("matched set algebra operation"),
    });
    let (mut left_index, mut right_index) = (0, 0);

    while left_index < left.len() && right_index < right.len() {
        match set_value_cmp(&left[left_index], &right[right_index])
            .ok_or("set elements must have the same type")?
        {
            Ordering::Less => {
                if operation != "set_intersection" {
                    result.push(left[left_index].clone());
                }
                left_index += 1;
            }
            Ordering::Equal => {
                if operation != "set_difference" {
                    result.push(left[left_index].clone());
                }
                left_index += 1;
                right_index += 1;
            }
            Ordering::Greater => {
                if operation == "set_union" {
                    result.push(right[right_index].clone());
                }
                right_index += 1;
            }
        }
    }
    if operation != "set_intersection" {
        result.extend(left[left_index..].iter().cloned());
    }
    if operation == "set_union" {
        result.extend(right[right_index..].iter().cloned());
    }
    Ok(result)
}

fn single_char(value: &str) -> Option<char> {
    let mut characters = value.chars();
    let character = characters.next()?;
    characters.next().is_none().then_some(character)
}

fn float_to_int_result(value: f64, operation: &str) -> Value {
    if value.is_finite() && value >= i64::MIN as f64 && value < -(i64::MIN as f64) {
        Value::Result(Ok(Box::new(Value::Int(value as i64))))
    } else {
        Value::named_error(
            "RangeError",
            format!("{operation} value is outside int range"),
        )
    }
}

fn numeric_min_max(name: &str, left: &Value, right: &Value) -> Option<Value> {
    match (left, right) {
        (Value::Int(a), Value::Int(b)) => Some(Value::Int(if name == "min" {
            (*a).min(*b)
        } else {
            (*a).max(*b)
        })),
        (Value::Float(a), Value::Float(b)) => {
            let ordering = a.total_cmp(b);
            Some(Value::Float(
                if (name == "min" && ordering.is_le()) || (name == "max" && ordering.is_ge()) {
                    *a
                } else {
                    *b
                },
            ))
        }
        _ => None,
    }
}

fn read_pipe_capped<R: Read>(pipe: Option<R>) -> (Vec<u8>, bool) {
    let Some(mut pipe) = pipe else {
        return (Vec::new(), false);
    };
    let mut buf = Vec::new();
    let mut chunk = [0_u8; 8192];
    let mut overflow = false;
    loop {
        match pipe.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                if !overflow {
                    let remaining = MAX_PROCESS_OUTPUT_BYTES.saturating_sub(buf.len());
                    if n > remaining {
                        buf.extend_from_slice(&chunk[..remaining]);
                        overflow = true;
                    } else {
                        buf.extend_from_slice(&chunk[..n]);
                    }
                }
            }
            Err(_) => break,
        }
    }
    (buf, overflow)
}

/// Safe minimal environment variables forwarded to `sys.run` child processes.
/// Prevents accidental leakage of secrets/tokens from the host environment.
pub const SUBPROCESS_ENV_ALLOWLIST: &[&str] =
    &["PATH", "LANG", "LC_ALL", "LC_CTYPE", "TERM", "TZ", "TMPDIR"];

/// Executes an argv-only child process with an allowlisted environment,
/// wall-clock timeout (sending kill on expiry), and capped pipe capture.
pub fn run_subprocess_with_limits(
    program: &str,
    arguments: &[&str],
    root: &Path,
    timeout_ms: u64,
) -> Result<(i32, Vec<u8>, Vec<u8>), String> {
    run_subprocess_with_limits_and_cancel(program, arguments, root, timeout_ms, None)
}

/// Same as `run_subprocess_with_limits`, plus optional cooperative caller cancellation
/// that kills the child process immediately and returns `Err("__FLOW_CANCELLED__")`.
pub fn run_subprocess_with_limits_and_cancel(
    program: &str,
    arguments: &[&str],
    root: &Path,
    timeout_ms: u64,
    cancel_flag: Option<&AtomicBool>,
) -> Result<(i32, Vec<u8>, Vec<u8>), String> {
    if cancel_flag.is_some_and(|flag| flag.load(AtomicOrdering::Relaxed)) {
        return Err("__FLOW_CANCELLED__".to_owned());
    }
    let mut cmd = Command::new(program);
    cmd.args(arguments)
        .current_dir(root)
        .env_clear()
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for key in SUBPROCESS_ENV_ALLOWLIST {
        if let Ok(value) = std::env::var(key) {
            cmd.env(key, value);
        }
    }
    let mut child = cmd.spawn().map_err(|error| error.to_string())?;
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let stdout_handle = thread::spawn(move || read_pipe_capped(stdout_pipe));
    let stderr_handle = thread::spawn(move || read_pipe_capped(stderr_pipe));
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    let status = loop {
        if cancel_flag.is_some_and(|flag| flag.load(AtomicOrdering::Relaxed)) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = stdout_handle.join();
            let _ = stderr_handle.join();
            return Err("__FLOW_CANCELLED__".to_owned());
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_handle.join();
                let _ = stderr_handle.join();
                return Err(format!("process exceeded timeout limit ({timeout_ms} ms)"));
            }
            Ok(None) => thread::sleep(Duration::from_millis(5)),
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_handle.join();
                let _ = stderr_handle.join();
                return Err(error.to_string());
            }
        }
    };
    let (stdout_bytes, stdout_overflow) = stdout_handle.join().unwrap_or_default();
    let (stderr_bytes, stderr_overflow) = stderr_handle.join().unwrap_or_default();
    if stdout_overflow || stderr_overflow {
        return Err(format!(
            "process output exceeded capture limit ({MAX_PROCESS_OUTPUT_BYTES} bytes)"
        ));
    }
    Ok((status.code().unwrap_or(-1), stdout_bytes, stderr_bytes))
}
