use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::artifact::{
    BytecodeProgram, CallTarget, ConstValue, EnumMeta, EnumVariantMeta, FormatSegment,
    FunctionCode, Opcode, StructMeta,
};
use crate::ir::{
    self, IrCallTarget, IrError, IrExpr, IrExprKind, IrFunction, IrModule, IrStmt, IrStringPart,
    Span,
};
use crate::lexer::Position;
use crate::parser::{BinaryOperator, OptionResultOperation, UnaryOperator};
use crate::runtime::{RuntimeError, Value, VmHost};

const MAX_CALL_DEPTH: usize = 256;
const MAX_EXECUTION_STEPS: usize = 1_000_000;

/// Compiles a validated Typed IR module into a serializable `BytecodeProgram`.
/// Refuses unverified IR explicitly via `ir::verify`.
pub fn compile_ir(module: &IrModule) -> Result<BytecodeProgram, IrError> {
    ir::verify(module)?;

    let mut interner = Interner::new();
    let structs = module
        .structs
        .iter()
        .map(|s| StructMeta {
            name: s.name.clone(),
            fields: s.fields.iter().map(|f| f.name.clone()).collect(),
        })
        .collect();

    let mut functions = Vec::with_capacity(module.functions.len());
    for func in &module.functions {
        functions.push(compile_function(func, &mut interner)?);
    }

    let enums: Vec<EnumMeta> = module
        .enums
        .iter()
        .map(|e| EnumMeta {
            name: e.name.clone(),
            variants: e
                .variants
                .iter()
                .map(|v| EnumVariantMeta {
                    name: v.name.clone(),
                    field_count: v.fields.len() as u32,
                })
                .collect(),
        })
        .collect();
    let format_version = if enums.is_empty() {
        crate::artifact::FORMAT_VERSION
    } else {
        crate::artifact::FORMAT_VERSION_V2
    };
    Ok(BytecodeProgram {
        format_version,
        abi_version: crate::artifact::ABI_VERSION,
        capabilities: module.capabilities,
        entry: module.entry.0 as u32,
        strings: interner.strings,
        constants: interner.constants,
        structs,
        enums,
        functions,
    })
}

struct Interner {
    strings: Vec<String>,
    string_map: HashMap<String, u32>,
    constants: Vec<ConstValue>,
}

impl Interner {
    fn new() -> Self {
        Self {
            strings: Vec::new(),
            string_map: HashMap::new(),
            constants: Vec::new(),
        }
    }

    fn string(&mut self, value: &str) -> u32 {
        if let Some(id) = self.string_map.get(value) {
            return *id;
        }
        let id = self.strings.len() as u32;
        self.strings.push(value.to_owned());
        self.string_map.insert(value.to_owned(), id);
        id
    }

    fn constant(&mut self, value: ConstValue) -> u32 {
        // Deduplicate deterministic constants (match floats by raw bits).
        for (idx, existing) in self.constants.iter().enumerate() {
            let same = match (existing, &value) {
                (ConstValue::Unit, ConstValue::Unit) => true,
                (ConstValue::Int(a), ConstValue::Int(b)) => a == b,
                (ConstValue::Float(a), ConstValue::Float(b)) => a.to_bits() == b.to_bits(),
                (ConstValue::Bool(a), ConstValue::Bool(b)) => a == b,
                (ConstValue::String(a), ConstValue::String(b)) => a == b,
                _ => false,
            };
            if same {
                return idx as u32;
            }
        }
        let id = self.constants.len() as u32;
        self.constants.push(value);
        id
    }

    fn target(&mut self, target: &IrCallTarget) -> CallTarget {
        match target {
            IrCallTarget::User(fid) => CallTarget::User(fid.0 as u32),
            IrCallTarget::StructCtor(sid) => CallTarget::StructCtor(sid.0 as u32),
            IrCallTarget::EnumCtor {
                enum_id,
                variant_idx,
            } => CallTarget::EnumCtor {
                enum_id: enum_id.0 as u32,
                variant_idx: *variant_idx as u32,
            },
            IrCallTarget::Std { module, member } => CallTarget::Std {
                module: self.string(module),
                member: self.string(member),
            },
        }
    }
}

struct LoopPatch {
    has_runtime_frame: bool,
    break_jumps: Vec<usize>,
    continue_jumps: Vec<usize>,
}

struct FailPatch {
    return_jumps: Vec<usize>,
}

struct FnCompiler<'a> {
    interner: &'a mut Interner,
    instructions: Vec<Opcode>,
    spans: Vec<Span>,
    loops: Vec<LoopPatch>,
    fail_stack: Vec<FailPatch>,
}

impl<'a> FnCompiler<'a> {
    fn new(interner: &'a mut Interner) -> Self {
        Self {
            interner,
            instructions: Vec::new(),
            spans: Vec::new(),
            loops: Vec::new(),
            fail_stack: Vec::new(),
        }
    }

    fn emit(&mut self, op: Opcode, span: Span) -> usize {
        let ip = self.instructions.len();
        self.instructions.push(op);
        self.spans.push(span);
        ip
    }

    fn here(&self) -> u32 {
        self.instructions.len() as u32
    }

    fn patch_jump(&mut self, ip: usize, target: u32) {
        match &mut self.instructions[ip] {
            Opcode::Jump(dst)
            | Opcode::JumpIfFalse(dst)
            | Opcode::JumpIfTrue(dst)
            | Opcode::LoopCountInit { end_ip: dst }
            | Opcode::LoopEachInit { end_ip: dst, .. } => *dst = target,
            _ => unreachable!("attempted to patch non-jump opcode"),
        }
    }

    fn compile_statements(&mut self, statements: &[IrStmt]) -> Result<(), IrError> {
        for stmt in statements {
            match stmt {
                IrStmt::Expr(expr) => {
                    self.compile_expr(expr)?;
                    self.emit(Opcode::Pop, expr.span);
                }
                IrStmt::Bind {
                    local, value, span, ..
                }
                | IrStmt::Assign { local, value, span } => {
                    self.compile_expr(value)?;
                    self.emit(Opcode::StoreLocal(local.0 as u32), *span);
                }
                IrStmt::If {
                    condition,
                    yes,
                    no,
                    span,
                } => {
                    self.compile_expr(condition)?;
                    let jf = self.emit(Opcode::JumpIfFalse(0), *span);
                    self.compile_statements(yes)?;
                    if no.is_empty() {
                        let end = self.here();
                        self.patch_jump(jf, end);
                    } else {
                        let jmp_end = self.emit(Opcode::Jump(0), *span);
                        let else_ip = self.here();
                        self.patch_jump(jf, else_ip);
                        self.compile_statements(no)?;
                        let end = self.here();
                        self.patch_jump(jmp_end, end);
                    }
                }
                IrStmt::LoopCount { count, body, span } => {
                    self.compile_expr(count)?;
                    let init_ip = self.emit(Opcode::LoopCountInit { end_ip: 0 }, *span);
                    let start_ip = self.here();
                    self.loops.push(LoopPatch {
                        has_runtime_frame: true,
                        break_jumps: Vec::new(),
                        continue_jumps: Vec::new(),
                    });
                    self.compile_statements(body)?;
                    let loop_patch = self.loops.pop().expect("loop frame exists");
                    let next_ip = self.here();
                    self.emit(Opcode::LoopCountNext { start_ip }, *span);
                    let end_ip = self.here();
                    self.patch_jump(init_ip, end_ip);
                    for j in loop_patch.continue_jumps {
                        self.patch_jump(j, next_ip);
                    }
                    for j in loop_patch.break_jumps {
                        self.patch_jump(j, end_ip);
                    }
                }
                IrStmt::LoopWhile {
                    condition,
                    body,
                    span,
                } => {
                    let start_ip = self.here();
                    self.compile_expr(condition)?;
                    let jf = self.emit(Opcode::JumpIfFalse(0), *span);
                    self.loops.push(LoopPatch {
                        has_runtime_frame: false,
                        break_jumps: Vec::new(),
                        continue_jumps: Vec::new(),
                    });
                    self.compile_statements(body)?;
                    let loop_patch = self.loops.pop().expect("loop frame exists");
                    self.emit(Opcode::Jump(start_ip), *span);
                    let end_ip = self.here();
                    self.patch_jump(jf, end_ip);
                    for j in loop_patch.continue_jumps {
                        self.patch_jump(j, start_ip);
                    }
                    for j in loop_patch.break_jumps {
                        self.patch_jump(j, end_ip);
                    }
                }
                IrStmt::LoopEach {
                    collection,
                    item,
                    body,
                    span,
                } => {
                    self.compile_expr(collection)?;
                    let init_ip = self.emit(
                        Opcode::LoopEachInit {
                            item_slot: item.0 as u32,
                            end_ip: 0,
                        },
                        *span,
                    );
                    let start_ip = self.here();
                    self.loops.push(LoopPatch {
                        has_runtime_frame: true,
                        break_jumps: Vec::new(),
                        continue_jumps: Vec::new(),
                    });
                    self.compile_statements(body)?;
                    let loop_patch = self.loops.pop().expect("loop frame exists");
                    let next_ip = self.here();
                    self.emit(
                        Opcode::LoopEachNext {
                            item_slot: item.0 as u32,
                            start_ip,
                        },
                        *span,
                    );
                    let end_ip = self.here();
                    self.patch_jump(init_ip, end_ip);
                    for j in loop_patch.continue_jumps {
                        self.patch_jump(j, next_ip);
                    }
                    for j in loop_patch.break_jumps {
                        self.patch_jump(j, end_ip);
                    }
                }
                IrStmt::Match {
                    target,
                    target_local,
                    arms,
                    span,
                    ..
                } => {
                    self.compile_expr(target)?;
                    self.emit(Opcode::StoreLocal(target_local.0 as u32), *span);
                    let mut end_jumps = Vec::new();
                    for arm in arms {
                        match arm.variant_idx {
                            Some(vidx) => {
                                self.emit(Opcode::LoadLocal(target_local.0 as u32), arm.span);
                                self.emit(Opcode::GetEnumTag, arm.span);
                                let tag_const =
                                    self.interner.constant(ConstValue::Int(vidx as i64));
                                self.emit(Opcode::Const(tag_const), arm.span);
                                self.emit(Opcode::Binary(BinaryOperator::Equal), arm.span);
                                let skip = self.emit(Opcode::JumpIfFalse(0), arm.span);
                                for (fidx, bsym) in arm.bindings.iter().enumerate() {
                                    self.emit(Opcode::LoadLocal(target_local.0 as u32), arm.span);
                                    self.emit(Opcode::GetEnumField(fidx as u32), arm.span);
                                    self.emit(Opcode::StoreLocal(bsym.0 as u32), arm.span);
                                }
                                self.compile_statements(&arm.body)?;
                                end_jumps.push(self.emit(Opcode::Jump(0), arm.span));
                                let next_ip = self.here();
                                self.patch_jump(skip, next_ip);
                            }
                            None => {
                                self.compile_statements(&arm.body)?;
                                end_jumps.push(self.emit(Opcode::Jump(0), arm.span));
                            }
                        }
                    }
                    let end_ip = self.here();
                    for j in end_jumps {
                        self.patch_jump(j, end_ip);
                    }
                }
                IrStmt::Stop { span } => {
                    if !self.fail_stack.is_empty() && self.loops.is_empty() {
                        return Err(IrError::new(
                            *span,
                            "loop control cannot escape fail handler",
                        ));
                    }
                    let has_frame = self
                        .loops
                        .last()
                        .ok_or_else(|| IrError::new(*span, "`stop` outside loop"))?
                        .has_runtime_frame;
                    if has_frame {
                        self.emit(Opcode::LoopPop, *span);
                    }
                    let j = self.emit(Opcode::Jump(0), *span);
                    self.loops.last_mut().expect("loop").break_jumps.push(j);
                }
                IrStmt::Next { span } => {
                    if !self.fail_stack.is_empty() && self.loops.is_empty() {
                        return Err(IrError::new(
                            *span,
                            "loop control cannot escape fail handler",
                        ));
                    }
                    if self.loops.is_empty() {
                        return Err(IrError::new(*span, "`next` outside loop"));
                    }
                    let j = self.emit(Opcode::Jump(0), *span);
                    self.loops.last_mut().expect("loop").continue_jumps.push(j);
                }
                IrStmt::Return { value, span } => {
                    if let Some(expr) = value {
                        self.compile_expr(expr)?;
                    } else if !self.fail_stack.is_empty() {
                        let c = self.interner.constant(ConstValue::Unit);
                        self.emit(Opcode::Const(c), *span);
                    }
                    if let Some(fail_patch) = self.fail_stack.last_mut() {
                        let ip = self.instructions.len();
                        self.instructions.push(Opcode::Jump(0));
                        self.spans.push(*span);
                        fail_patch.return_jumps.push(ip);
                    } else if value.is_some() {
                        self.emit(Opcode::Return, *span);
                    } else {
                        self.emit(Opcode::ReturnUnit, *span);
                    }
                }
            }
        }
        Ok(())
    }

    fn compile_expr(&mut self, expr: &IrExpr) -> Result<(), IrError> {
        let span = expr.span;
        match &expr.kind {
            IrExprKind::Unit => {
                let id = self.interner.constant(ConstValue::Unit);
                self.emit(Opcode::Const(id), span);
            }
            IrExprKind::Int(v) => {
                let id = self.interner.constant(ConstValue::Int(*v));
                self.emit(Opcode::Const(id), span);
            }
            IrExprKind::Float(v) => {
                let id = self.interner.constant(ConstValue::Float(*v));
                self.emit(Opcode::Const(id), span);
            }
            IrExprKind::Bool(v) => {
                let id = self.interner.constant(ConstValue::Bool(*v));
                self.emit(Opcode::Const(id), span);
            }
            IrExprKind::String(s) => {
                let id = self.interner.constant(ConstValue::String(s.clone()));
                self.emit(Opcode::Const(id), span);
            }
            IrExprKind::FormatString(parts) => {
                let segs = parts
                    .iter()
                    .map(|p| match p {
                        IrStringPart::Text(t) => FormatSegment::Text(self.interner.string(t)),
                        IrStringPart::Local(id) => FormatSegment::Local(id.0 as u32),
                    })
                    .collect();
                self.emit(Opcode::FormatString(segs), span);
            }
            IrExprKind::Local(id) => {
                self.emit(Opcode::LoadLocal(id.0 as u32), span);
            }
            IrExprKind::List(items) => {
                for item in items {
                    self.compile_expr(item)?;
                }
                self.emit(Opcode::MakeList(items.len() as u32), span);
            }
            IrExprKind::Map(entries) => {
                let mut keys = Vec::with_capacity(entries.len());
                for (k, v) in entries {
                    keys.push(self.interner.string(k));
                    self.compile_expr(v)?;
                }
                self.emit(Opcode::MakeMap(keys), span);
            }
            IrExprKind::Field {
                target,
                struct_id,
                field_id,
            } => {
                self.compile_expr(target)?;
                self.emit(
                    Opcode::GetField {
                        struct_id: struct_id.0 as u32,
                        field_id: field_id.0 as u32,
                    },
                    span,
                );
            }
            IrExprKind::Unary { operator, operand } => {
                self.compile_expr(operand)?;
                self.emit(Opcode::Unary(*operator), span);
            }
            IrExprKind::Binary {
                left,
                operator: BinaryOperator::And,
                right,
            } => {
                self.compile_expr(left)?;
                self.emit(Opcode::Dup, span);
                let jf = self.emit(Opcode::JumpIfFalse(0), span);
                self.emit(Opcode::Pop, span);
                self.compile_expr(right)?;
                let end = self.here();
                self.patch_jump(jf, end);
            }
            IrExprKind::Binary {
                left,
                operator: BinaryOperator::Or,
                right,
            } => {
                self.compile_expr(left)?;
                self.emit(Opcode::Dup, span);
                let jt = self.emit(Opcode::JumpIfTrue(0), span);
                self.emit(Opcode::Pop, span);
                self.compile_expr(right)?;
                let end = self.here();
                self.patch_jump(jt, end);
            }
            IrExprKind::Binary {
                left,
                operator,
                right,
            } => {
                self.compile_expr(left)?;
                self.compile_expr(right)?;
                self.emit(Opcode::Binary(*operator), span);
            }
            IrExprKind::Call { target, arguments } => {
                for arg in arguments {
                    self.compile_expr(arg)?;
                }
                let tgt = self.interner.target(target);
                self.emit(
                    Opcode::Call {
                        target: tgt,
                        argc: arguments.len() as u32,
                    },
                    span,
                );
            }
            IrExprKind::Fallback { value, fallback } => {
                self.compile_expr(value)?;
                self.emit(Opcode::Dup, span);
                self.emit(Opcode::IsSuccess, span);
                let j_ok = self.emit(Opcode::JumpIfTrue(0), span);
                self.emit(Opcode::Pop, span);
                self.compile_expr(fallback)?;
                let j_end = self.emit(Opcode::Jump(0), span);
                let ok_ip = self.here();
                self.patch_jump(j_ok, ok_ip);
                self.emit(Opcode::UnwrapSuccess, span);
                let end_ip = self.here();
                self.patch_jump(j_end, end_ip);
            }
            IrExprKind::FallbackCall {
                value,
                target,
                arguments,
            } => {
                self.compile_expr(value)?;
                self.emit(Opcode::Dup, span);
                self.emit(Opcode::IsSuccess, span);
                let j_ok = self.emit(Opcode::JumpIfTrue(0), span);
                self.emit(Opcode::Pop, span);
                for arg in arguments {
                    self.compile_expr(arg)?;
                }
                let tgt = self.interner.target(target);
                self.emit(
                    Opcode::FallbackCall {
                        target: tgt,
                        argc: arguments.len() as u32,
                    },
                    span,
                );
                let j_end = self.emit(Opcode::Jump(0), span);
                let ok_ip = self.here();
                self.patch_jump(j_ok, ok_ip);
                self.emit(Opcode::UnwrapSuccess, span);
                let end_ip = self.here();
                self.patch_jump(j_end, end_ip);
            }
            IrExprKind::OptionResultCall {
                operation,
                value,
                target,
                arguments,
            } => {
                self.compile_expr(value)?;
                for arg in arguments {
                    self.compile_expr(arg)?;
                }
                let tgt = self.interner.target(target);
                self.emit(
                    Opcode::OptionResultCall {
                        operation: *operation,
                        target: tgt,
                        argc: arguments.len() as u32,
                    },
                    span,
                );
            }
            IrExprKind::FilterCall {
                value,
                target,
                arguments,
            } => {
                self.compile_expr(value)?;
                for arg in arguments {
                    self.compile_expr(arg)?;
                }
                let tgt = self.interner.target(target);
                self.emit(
                    Opcode::FilterCall {
                        target: tgt,
                        argc: arguments.len() as u32,
                    },
                    span,
                );
            }
            IrExprKind::FilterMapCall {
                value,
                target,
                arguments,
            } => {
                self.compile_expr(value)?;
                for arg in arguments {
                    self.compile_expr(arg)?;
                }
                let tgt = self.interner.target(target);
                self.emit(
                    Opcode::FilterMapCall {
                        target: tgt,
                        argc: arguments.len() as u32,
                    },
                    span,
                );
            }
            IrExprKind::ForEachCall {
                value,
                target,
                arguments,
            } => {
                self.compile_expr(value)?;
                for arg in arguments {
                    self.compile_expr(arg)?;
                }
                let tgt = self.interner.target(target);
                self.emit(
                    Opcode::ForEachCall {
                        target: tgt,
                        argc: arguments.len() as u32,
                    },
                    span,
                );
            }
            IrExprKind::FoldCall {
                value,
                target,
                initial,
                arguments,
            } => {
                self.compile_expr(value)?;
                self.compile_expr(initial)?;
                for arg in arguments {
                    self.compile_expr(arg)?;
                }
                let tgt = self.interner.target(target);
                self.emit(
                    Opcode::FoldCall {
                        target: tgt,
                        argc: arguments.len() as u32,
                    },
                    span,
                );
            }
            IrExprKind::Propagate { value } => {
                self.compile_expr(value)?;
                self.emit(Opcode::Propagate, span);
            }
            IrExprKind::Fail {
                value,
                error_local,
                body,
            } => {
                self.compile_expr(value)?;
                self.emit(Opcode::Dup, span);
                self.emit(Opcode::IsOk, span);
                let j_ok = self.emit(Opcode::JumpIfTrue(0), span);
                self.emit(Opcode::UnwrapError, span);
                self.emit(Opcode::BindError(error_local.0 as u32), span);
                self.fail_stack.push(FailPatch {
                    return_jumps: Vec::new(),
                });
                self.compile_statements(body)?;
                let fail_patch = self.fail_stack.pop().expect("fail patch exists");
                // If control falls through without `-> back`, report error by returning Unit.
                let unit_c = self.interner.constant(ConstValue::Unit);
                self.emit(Opcode::Const(unit_c), span);
                let j_fall = self.emit(Opcode::Jump(0), span);
                let ok_ip = self.here();
                self.patch_jump(j_ok, ok_ip);
                self.emit(Opcode::UnwrapSuccess, span);
                let end_ip = self.here();
                self.patch_jump(j_fall, end_ip);
                for rj in fail_patch.return_jumps {
                    self.patch_jump(rj, end_ip);
                }
            }
            IrExprKind::PipelineTemp { .. } => {
                return Err(IrError::new(
                    span,
                    "unexpected PipelineTemp node in bytecode lowering",
                ));
            }
        }
        Ok(())
    }
}

fn compile_function(func: &IrFunction, interner: &mut Interner) -> Result<FunctionCode, IrError> {
    let mut compiler = FnCompiler::new(interner);
    compiler.compile_statements(&func.body)?;
    compiler.emit(Opcode::ReturnUnit, func.span);
    Ok(FunctionCode {
        name: func.name.clone(),
        param_count: func.parameters.len() as u32,
        local_count: func.locals.len() as u32,
        local_names: func.locals.iter().map(|l| l.name.clone()).collect(),
        instructions: compiler.instructions,
        spans: compiler.spans,
    })
}

enum LoopState {
    Count { remaining: i64 },
    Each { items: Vec<Value>, index: usize },
}

struct CallFrame {
    ip: usize,
    locals: Vec<Value>,
    loops: Vec<LoopState>,
}

/// A single call-stack frame captured during debugging or runtime error unwinding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StackFrame {
    pub function: String,
    pub position: Position,
    pub locals: Vec<(String, String)>,
}

/// Runtime error accompanied by the unwound FlowCode call stack (innermost frame first).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DebugExecutionError {
    pub error: RuntimeError,
    pub frames: Vec<StackFrame>,
}

/// Action returned by a debugger hook after pausing execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DebugAction {
    Continue,
    StepInto,
    StepOver,
    StepOut,
    Abort,
}

/// Hook invoked by the standalone VM when running under `flow debug`.
pub trait DebugHook {
    fn should_pause(
        &mut self,
        func_idx: usize,
        func_name: &str,
        depth: usize,
        pos: Position,
    ) -> Option<&'static str>;

    fn on_pause(&mut self, reason: &str, frames: &[StackFrame]) -> DebugAction;
}

fn validate_program(program: &BytecodeProgram) -> Result<(), RuntimeError> {
    crate::artifact::validate_program(program).map_err(|error| RuntimeError {
        message: format!("invalid bytecode program: {error}"),
        position: Position {
            source_id: 0,
            line: 1,
            column: 1,
        },
    })
}

/// Executes a decoded `.flowc` `BytecodeProgram` on the standalone FlowCode stack VM.
#[allow(clippy::too_many_arguments)]
pub fn run<R: BufRead, W: Write, E: Write>(
    program: &BytecodeProgram,
    input: R,
    output: W,
    error_output: E,
    project_root: impl AsRef<Path>,
    allow_process: bool,
    arguments: Vec<String>,
    sources: Vec<PathBuf>,
) -> Result<(), RuntimeError> {
    run_function(
        program,
        program.entry as usize,
        input,
        output,
        error_output,
        project_root,
        allow_process,
        arguments,
        sources,
    )
}

/// Executes a specific zero-argument function index inside a decoded `.flowc` artifact.
#[allow(clippy::too_many_arguments)]
pub fn run_function<R: BufRead, W: Write, E: Write>(
    program: &BytecodeProgram,
    func_idx: usize,
    input: R,
    output: W,
    error_output: E,
    project_root: impl AsRef<Path>,
    allow_process: bool,
    arguments: Vec<String>,
    sources: Vec<PathBuf>,
) -> Result<(), RuntimeError> {
    validate_program(program)?;
    let mut vm = Vm {
        program,
        host: VmHost::new(
            input,
            output,
            error_output,
            project_root.as_ref().to_path_buf(),
            allow_process,
            arguments,
            sources,
        ),
        steps: 0,
        step_budget: MAX_EXECUTION_STEPS,
        cancel_flag: None,
        debugger: None,
        capture_trace: false,
        active_frames: Vec::new(),
        error_frames: Vec::new(),
    };
    let _ = vm.invoke_function(
        func_idx,
        Vec::new(),
        Position {
            source_id: 0,
            line: 1,
            column: 1,
        },
    )?;
    Ok(())
}

/// Executes a `.flowc` program while capturing structured call-stack frames on runtime error.
#[allow(clippy::too_many_arguments)]
pub fn run_traced<R: BufRead, W: Write, E: Write>(
    program: &BytecodeProgram,
    input: R,
    output: W,
    error_output: E,
    project_root: impl AsRef<Path>,
    allow_process: bool,
    arguments: Vec<String>,
    sources: Vec<PathBuf>,
) -> Result<(), DebugExecutionError> {
    validate_program(program).map_err(|error| DebugExecutionError {
        error,
        frames: Vec::new(),
    })?;
    let mut vm = Vm {
        program,
        host: VmHost::new(
            input,
            output,
            error_output,
            project_root.as_ref().to_path_buf(),
            allow_process,
            arguments,
            sources,
        ),
        steps: 0,
        step_budget: MAX_EXECUTION_STEPS,
        cancel_flag: None,
        debugger: None,
        capture_trace: true,
        active_frames: Vec::new(),
        error_frames: Vec::new(),
    };
    let res = vm.invoke_function(
        program.entry as usize,
        Vec::new(),
        Position {
            source_id: 0,
            line: 1,
            column: 1,
        },
    );
    match res {
        Ok(_) => Ok(()),
        Err(error) => Err(DebugExecutionError {
            error,
            frames: vm.error_frames,
        }),
    }
}

/// Executes a `.flowc` program under an interactive or scripted `DebugHook`.
#[allow(clippy::too_many_arguments)]
pub fn run_with_debug_hook<R: BufRead, W: Write, E: Write>(
    program: &BytecodeProgram,
    input: R,
    output: W,
    error_output: E,
    project_root: impl AsRef<Path>,
    allow_process: bool,
    arguments: Vec<String>,
    sources: Vec<PathBuf>,
    hook: &mut dyn DebugHook,
) -> Result<(), DebugExecutionError> {
    validate_program(program).map_err(|error| DebugExecutionError {
        error,
        frames: Vec::new(),
    })?;
    let mut vm = Vm {
        program,
        host: VmHost::new(
            input,
            output,
            error_output,
            project_root.as_ref().to_path_buf(),
            allow_process,
            arguments,
            sources,
        ),
        steps: 0,
        step_budget: MAX_EXECUTION_STEPS,
        cancel_flag: None,
        debugger: Some(hook),
        capture_trace: true,
        active_frames: Vec::new(),
        error_frames: Vec::new(),
    };
    let res = vm.invoke_function(
        program.entry as usize,
        Vec::new(),
        Position {
            source_id: 0,
            line: 1,
            column: 1,
        },
    );
    match res {
        Ok(_) => Ok(()),
        Err(error) => Err(DebugExecutionError {
            error,
            frames: vm.error_frames,
        }),
    }
}

#[derive(Debug)]
pub(crate) enum VmEmbedFailure {
    Cancelled,
    BudgetExceeded { limit: usize },
    Runtime(DebugExecutionError),
}

/// Executes an arbitrary function with explicit arguments, step budget, and optional cancellation.
#[allow(clippy::too_many_arguments)]
pub(crate) fn invoke_value_with_limits<R: BufRead, W: Write, E: Write>(
    program: &BytecodeProgram,
    func_idx: usize,
    args: Vec<Value>,
    input: R,
    output: W,
    error_output: E,
    project_root: impl AsRef<Path>,
    allow_process: bool,
    arguments: Vec<String>,
    sources: Vec<PathBuf>,
    step_budget: usize,
    cancel_flag: Option<Arc<AtomicBool>>,
) -> Result<Value, VmEmbedFailure> {
    validate_program(program).map_err(|error| {
        VmEmbedFailure::Runtime(DebugExecutionError {
            error,
            frames: Vec::new(),
        })
    })?;
    let mut host = VmHost::new(
        input,
        output,
        error_output,
        project_root.as_ref().to_path_buf(),
        allow_process,
        arguments,
        sources,
    );
    host.set_cancel_flag(cancel_flag.clone());
    let mut vm = Vm {
        program,
        host,
        steps: 0,
        step_budget,
        cancel_flag: cancel_flag.as_deref(),
        debugger: None,
        capture_trace: true,
        active_frames: Vec::new(),
        error_frames: Vec::new(),
    };
    match vm.invoke_function(
        func_idx,
        args,
        Position {
            source_id: 0,
            line: 1,
            column: 1,
        },
    ) {
        Ok(value) => Ok(value),
        Err(error) => {
            if error.message == "__FLOW_CANCELLED__" {
                Err(VmEmbedFailure::Cancelled)
            } else if error.message == "__FLOW_BUDGET_EXCEEDED__" {
                Err(VmEmbedFailure::BudgetExceeded { limit: step_budget })
            } else {
                Err(VmEmbedFailure::Runtime(DebugExecutionError {
                    error,
                    frames: vm.error_frames,
                }))
            }
        }
    }
}

struct Vm<'a, 'd, R, W, E> {
    program: &'a BytecodeProgram,
    host: VmHost<R, W, E>,
    steps: usize,
    step_budget: usize,
    cancel_flag: Option<&'d AtomicBool>,
    debugger: Option<&'d mut dyn DebugHook>,
    capture_trace: bool,
    active_frames: Vec<StackFrame>,
    error_frames: Vec<StackFrame>,
}

fn snapshot_locals(func: &FunctionCode, locals: &[Value]) -> Vec<(String, String)> {
    locals
        .iter()
        .enumerate()
        .map(|(idx, value)| {
            let name = func
                .local_names
                .get(idx)
                .cloned()
                .unwrap_or_else(|| format!("_local{idx}"));
            (name, value.debug_format())
        })
        .collect()
}

impl<'a, 'd, R: BufRead, W: Write, E: Write> Vm<'a, 'd, R, W, E> {
    fn step(&mut self, pos: Position) -> Result<(), RuntimeError> {
        if let Some(flag) = self.cancel_flag
            && flag.load(Ordering::Relaxed)
        {
            return Err(RuntimeError {
                message: "__FLOW_CANCELLED__".to_owned(),
                position: pos,
            });
        }
        if self.steps >= self.step_budget {
            let message = if self.step_budget == MAX_EXECUTION_STEPS {
                format!("maximum execution step limit ({MAX_EXECUTION_STEPS}) exceeded")
            } else {
                "__FLOW_BUDGET_EXCEEDED__".to_owned()
            };
            return Err(RuntimeError {
                message,
                position: pos,
            });
        }
        self.steps += 1;
        Ok(())
    }

    fn err(pos: Position, message: impl Into<String>) -> RuntimeError {
        RuntimeError {
            message: message.into(),
            position: pos,
        }
    }

    fn pop(stack: &mut Vec<Value>, pos: Position) -> Result<Value, RuntimeError> {
        stack
            .pop()
            .ok_or_else(|| Self::err(pos, "VM stack underflow"))
    }

    fn invoke_target(
        &mut self,
        target: &CallTarget,
        args: Vec<Value>,
        depth: usize,
        pos: Position,
    ) -> Result<Value, RuntimeError> {
        match target {
            CallTarget::User(id) => self.invoke_function_depth(*id as usize, args, depth + 1, pos),
            CallTarget::EnumCtor {
                enum_id,
                variant_idx,
            } => {
                let en = self
                    .program
                    .enums
                    .get(*enum_id as usize)
                    .ok_or_else(|| Self::err(pos, "invalid EnumId in bytecode"))?;
                let variant = en
                    .variants
                    .get(*variant_idx as usize)
                    .ok_or_else(|| Self::err(pos, "invalid enum variant in bytecode"))?;
                if args.len() != variant.field_count as usize {
                    return Err(Self::err(
                        pos,
                        format!("invalid payload count for `{}.{}`", en.name, variant.name),
                    ));
                }
                Ok(Value::Enum {
                    name: en.name.clone(),
                    variant: variant.name.clone(),
                    tag: *variant_idx as usize,
                    payload: args,
                })
            }
            CallTarget::StructCtor(sid) => {
                let meta = self
                    .program
                    .structs
                    .get(*sid as usize)
                    .ok_or_else(|| Self::err(pos, "invalid StructId in bytecode"))?;
                if args.len() != meta.fields.len() {
                    return Err(Self::err(
                        pos,
                        format!("invalid field count for `#{}`", meta.name),
                    ));
                }
                let fields = meta.fields.iter().cloned().zip(args).collect();
                Ok(Value::Struct {
                    name: meta.name.clone(),
                    fields,
                })
            }
            CallTarget::Std { module, member } => {
                let m = self
                    .program
                    .strings
                    .get(*module as usize)
                    .ok_or_else(|| Self::err(pos, "invalid module string index"))?;
                let name = self
                    .program
                    .strings
                    .get(*member as usize)
                    .ok_or_else(|| Self::err(pos, "invalid member string index"))?;
                self.host.call_standard(m, name, args, pos)
            }
        }
    }

    fn invoke_function(
        &mut self,
        func_idx: usize,
        args: Vec<Value>,
        call_pos: Position,
    ) -> Result<Value, RuntimeError> {
        self.invoke_function_depth(func_idx, args, 0, call_pos)
    }

    fn invoke_function_depth(
        &mut self,
        func_idx: usize,
        args: Vec<Value>,
        depth: usize,
        call_pos: Position,
    ) -> Result<Value, RuntimeError> {
        if depth >= MAX_CALL_DEPTH {
            return Err(Self::err(
                call_pos,
                format!("maximum function call depth ({MAX_CALL_DEPTH}) exceeded"),
            ));
        }
        let func = self
            .program
            .functions
            .get(func_idx)
            .ok_or_else(|| Self::err(call_pos, "invalid FunctionId in bytecode"))?;
        if args.len() != func.param_count as usize {
            return Err(Self::err(
                call_pos,
                format!(
                    "expected {} arguments for `{}`, found {}",
                    func.param_count,
                    func.name,
                    args.len()
                ),
            ));
        }
        let mut locals = vec![Value::Unit; func.local_count as usize];
        for (i, arg) in args.into_iter().enumerate() {
            locals[i] = arg;
        }
        let initial_pos = func
            .spans
            .first()
            .copied()
            .map(Position::from)
            .unwrap_or(call_pos);
        if self.capture_trace {
            let locals_snap = if self.debugger.is_some() {
                snapshot_locals(func, &locals)
            } else {
                Vec::new()
            };
            self.active_frames.push(StackFrame {
                function: func.name.clone(),
                position: initial_pos,
                locals: locals_snap,
            });
        }
        let mut frame = CallFrame {
            ip: 0,
            locals,
            loops: Vec::new(),
        };
        let result = self.exec_frame(func_idx, func, depth, &mut frame);
        if self.capture_trace {
            let last_pos = frame
                .ip
                .checked_sub(1)
                .and_then(|idx| func.spans.get(idx))
                .copied()
                .map(Position::from)
                .unwrap_or(initial_pos);
            if let Some(mut popped) = self.active_frames.pop()
                && result.is_err()
            {
                popped.position = last_pos;
                if self.debugger.is_some() {
                    popped.locals = snapshot_locals(func, &frame.locals);
                }
                self.error_frames.push(popped);
            }
        }
        result
    }

    fn exec_frame(
        &mut self,
        func_idx: usize,
        func: &'a FunctionCode,
        depth: usize,
        frame: &mut CallFrame,
    ) -> Result<Value, RuntimeError> {
        let mut stack: Vec<Value> = Vec::new();

        while frame.ip < func.instructions.len() {
            let cur_ip = frame.ip;
            let op = &func.instructions[cur_ip];
            let pos: Position = func.spans[cur_ip].into();
            if self.capture_trace
                && let Some(active) = self.active_frames.last_mut()
            {
                active.position = pos;
                if self.debugger.is_some() {
                    active.locals = snapshot_locals(func, &frame.locals);
                }
            }
            if let Some(hook) = self.debugger.as_deref_mut()
                && let Some(reason) = hook.should_pause(func_idx, &func.name, depth, pos)
            {
                // Expose frames innermost-first so frame 0 is the current pause location.
                let mut frames_view = self.active_frames.clone();
                frames_view.reverse();
                if hook.on_pause(reason, &frames_view) == DebugAction::Abort {
                    return Err(Self::err(pos, "debug session aborted"));
                }
            }
            frame.ip += 1;
            self.step(pos)?;

            match op {
                Opcode::Const(cid) => {
                    let c = self
                        .program
                        .constants
                        .get(*cid as usize)
                        .ok_or_else(|| Self::err(pos, "invalid constant index"))?;
                    stack.push(match c {
                        ConstValue::Unit => Value::Unit,
                        ConstValue::Int(v) => Value::Int(*v),
                        ConstValue::Float(v) => Value::Float(*v),
                        ConstValue::Bool(v) => Value::Bool(*v),
                        ConstValue::String(s) => Value::String(s.clone()),
                    });
                }
                Opcode::LoadLocal(slot) => {
                    let val = frame
                        .locals
                        .get(*slot as usize)
                        .cloned()
                        .ok_or_else(|| Self::err(pos, "invalid local slot load"))?;
                    stack.push(val);
                }
                Opcode::MakeEnum {
                    enum_id,
                    variant_idx,
                    argc,
                } => {
                    let count = *argc as usize;
                    if stack.len() < count {
                        return Err(Self::err(pos, "VM stack underflow in MakeEnum"));
                    }
                    let split = stack.len() - count;
                    let payload = stack.split_off(split);
                    let en = self
                        .program
                        .enums
                        .get(*enum_id as usize)
                        .ok_or_else(|| Self::err(pos, "invalid EnumId in MakeEnum"))?;
                    let variant = en
                        .variants
                        .get(*variant_idx as usize)
                        .ok_or_else(|| Self::err(pos, "invalid variant in MakeEnum"))?;
                    stack.push(Value::Enum {
                        name: en.name.clone(),
                        variant: variant.name.clone(),
                        tag: *variant_idx as usize,
                        payload,
                    });
                }
                Opcode::GetEnumTag => {
                    let val = Self::pop(&mut stack, pos)?;
                    let Value::Enum { tag, .. } = val else {
                        return Err(Self::err(pos, "GetEnumTag expects an enum value"));
                    };
                    stack.push(Value::Int(tag as i64));
                }
                Opcode::GetEnumField(field_idx) => {
                    let val = Self::pop(&mut stack, pos)?;
                    let Value::Enum { payload, .. } = val else {
                        return Err(Self::err(pos, "GetEnumField expects an enum value"));
                    };
                    let item = payload
                        .get(*field_idx as usize)
                        .cloned()
                        .ok_or_else(|| Self::err(pos, "enum payload field index out of bounds"))?;
                    stack.push(item);
                }
                Opcode::StoreLocal(slot) | Opcode::BindError(slot) => {
                    let val = Self::pop(&mut stack, pos)?;
                    let dst = frame
                        .locals
                        .get_mut(*slot as usize)
                        .ok_or_else(|| Self::err(pos, "invalid local slot store"))?;
                    *dst = val;
                }
                Opcode::FormatString(segs) => {
                    let mut out = String::new();
                    for seg in segs {
                        match seg {
                            FormatSegment::Text(sid) => {
                                let text = self
                                    .program
                                    .strings
                                    .get(*sid as usize)
                                    .ok_or_else(|| Self::err(pos, "invalid string index"))?;
                                out.push_str(text);
                            }
                            FormatSegment::Local(slot) => {
                                let val = frame
                                    .locals
                                    .get(*slot as usize)
                                    .ok_or_else(|| Self::err(pos, "invalid local in format"))?;
                                out.push_str(&val.display());
                            }
                        }
                    }
                    stack.push(Value::String(out));
                }
                Opcode::MakeList(count) => {
                    let n = *count as usize;
                    if stack.len() < n {
                        return Err(Self::err(pos, "VM stack underflow building list"));
                    }
                    let start = stack.len() - n;
                    let items = stack.split_off(start);
                    stack.push(Value::List(items));
                }
                Opcode::MakeMap(keys) => {
                    let n = keys.len();
                    if stack.len() < n {
                        return Err(Self::err(pos, "VM stack underflow building map"));
                    }
                    let start = stack.len() - n;
                    let values = stack.split_off(start);
                    let mut map = BTreeMap::new();
                    for (kid, val) in keys.iter().zip(values) {
                        let key = self
                            .program
                            .strings
                            .get(*kid as usize)
                            .ok_or_else(|| Self::err(pos, "invalid map key string index"))?;
                        map.insert(key.clone(), val);
                    }
                    stack.push(Value::Map(Arc::new(map)));
                }
                Opcode::GetField {
                    struct_id,
                    field_id,
                } => {
                    let target = Self::pop(&mut stack, pos)?;
                    let meta = self
                        .program
                        .structs
                        .get(*struct_id as usize)
                        .ok_or_else(|| Self::err(pos, "invalid struct id in GetField"))?;
                    let fname = meta
                        .fields
                        .get(*field_id as usize)
                        .ok_or_else(|| Self::err(pos, "invalid field id in GetField"))?;
                    match target {
                        Value::Struct { fields, .. } => {
                            let val = fields
                                .into_iter()
                                .find_map(|(k, v)| if k == *fname { Some(v) } else { None })
                                .ok_or_else(|| {
                                    Self::err(pos, format!("missing field `{fname}` at runtime"))
                                })?;
                            stack.push(val);
                        }
                        _ => return Err(Self::err(pos, "field access on non-struct value")),
                    }
                }
                Opcode::Unary(operator) => {
                    let val = Self::pop(&mut stack, pos)?;
                    let res = match (operator, val) {
                        (UnaryOperator::Negate, Value::Int(v)) => {
                            v.checked_neg()
                                .map(Value::Int)
                                .ok_or_else(|| Self::err(pos, "integer overflow"))?
                        }
                        (UnaryOperator::Negate, Value::Float(v)) => Value::Float(-v),
                        (UnaryOperator::Not, Value::Bool(v)) => Value::Bool(!v),
                        _ => return Err(Self::err(pos, "invalid unary operand")),
                    };
                    stack.push(res);
                }
                Opcode::Binary(operator) => {
                    let right = Self::pop(&mut stack, pos)?;
                    let left = Self::pop(&mut stack, pos)?;
                    let res = self.host.eval_binary(left, *operator, right, pos)?;
                    stack.push(res);
                }
                Opcode::Call { target, argc } | Opcode::FallbackCall { target, argc } => {
                    let n = *argc as usize;
                    if stack.len() < n {
                        return Err(Self::err(pos, "VM stack underflow in call"));
                    }
                    let start = stack.len() - n;
                    let args = stack.split_off(start);
                    let res = self.invoke_target(target, args, depth, pos)?;
                    stack.push(res);
                }
                Opcode::Jump(dst) => frame.ip = *dst as usize,
                Opcode::JumpIfFalse(dst) => {
                    let cond = Self::pop(&mut stack, pos)?;
                    match cond {
                        Value::Bool(false) => frame.ip = *dst as usize,
                        Value::Bool(true) => {}
                        _ => return Err(Self::err(pos, "JumpIfFalse expected bool")),
                    }
                }
                Opcode::JumpIfTrue(dst) => {
                    let cond = Self::pop(&mut stack, pos)?;
                    match cond {
                        Value::Bool(true) => frame.ip = *dst as usize,
                        Value::Bool(false) => {}
                        _ => return Err(Self::err(pos, "JumpIfTrue expected bool")),
                    }
                }
                Opcode::Pop => {
                    Self::pop(&mut stack, pos)?;
                }
                Opcode::Dup => {
                    let top = stack
                        .last()
                        .cloned()
                        .ok_or_else(|| Self::err(pos, "VM stack underflow in Dup"))?;
                    stack.push(top);
                }
                Opcode::Return => {
                    return Self::pop(&mut stack, pos);
                }
                Opcode::ReturnUnit => {
                    return Ok(Value::Unit);
                }
                Opcode::LoopCountInit { end_ip } => {
                    let count = match Self::pop(&mut stack, pos)? {
                        Value::Int(n) => n,
                        _ => return Err(Self::err(pos, "loop count expected int")),
                    };
                    if count < 0 {
                        return Err(Self::err(pos, "loop count cannot be negative"));
                    }
                    if count == 0 {
                        frame.ip = *end_ip as usize;
                    } else {
                        frame.loops.push(LoopState::Count {
                            remaining: count - 1,
                        });
                    }
                }
                Opcode::LoopCountNext { start_ip } => match frame.loops.last_mut() {
                    Some(LoopState::Count { remaining }) if *remaining > 0 => {
                        *remaining -= 1;
                        frame.ip = *start_ip as usize;
                    }
                    Some(LoopState::Count { .. }) => {
                        frame.loops.pop();
                    }
                    _ => return Err(Self::err(pos, "corrupt LoopCount state")),
                },
                Opcode::LoopEachInit { item_slot, end_ip } => {
                    let items = match Self::pop(&mut stack, pos)? {
                        Value::List(v) | Value::Set(v) => v,
                        Value::PriorityQueue(mut v) => {
                            v.sort_by(compare_pq_desc);
                            v
                        }
                        _ => return Err(Self::err(pos, "LoopEach expected collection")),
                    };
                    if items.is_empty() {
                        frame.ip = *end_ip as usize;
                    } else {
                        frame.locals[*item_slot as usize] = items[0].clone();
                        frame.loops.push(LoopState::Each { items, index: 1 });
                    }
                }
                Opcode::LoopEachNext {
                    item_slot,
                    start_ip,
                } => match frame.loops.last_mut() {
                    Some(LoopState::Each { items, index }) if *index < items.len() => {
                        frame.locals[*item_slot as usize] = items[*index].clone();
                        *index += 1;
                        frame.ip = *start_ip as usize;
                    }
                    Some(LoopState::Each { .. }) => {
                        frame.loops.pop();
                    }
                    _ => return Err(Self::err(pos, "corrupt LoopEach state")),
                },
                Opcode::LoopPop => {
                    frame.loops.pop();
                }
                Opcode::IsSuccess => {
                    let val = Self::pop(&mut stack, pos)?;
                    let ok = matches!(val, Value::Option(Some(_)) | Value::Result(Ok(_)));
                    stack.push(Value::Bool(ok));
                }
                Opcode::IsOk => {
                    let val = Self::pop(&mut stack, pos)?;
                    let ok = matches!(val, Value::Result(Ok(_)));
                    stack.push(Value::Bool(ok));
                }
                Opcode::UnwrapSuccess => {
                    let val = Self::pop(&mut stack, pos)?;
                    match val {
                        Value::Option(Some(v)) | Value::Result(Ok(v)) => stack.push(*v),
                        _ => return Err(Self::err(pos, "expected Some/Ok value")),
                    }
                }
                Opcode::UnwrapError => {
                    let val = Self::pop(&mut stack, pos)?;
                    match val {
                        Value::Result(Err(e)) => stack.push(*e),
                        _ => return Err(Self::err(pos, "expected Err value")),
                    }
                }
                Opcode::WrapSome => {
                    let v = Self::pop(&mut stack, pos)?;
                    stack.push(Value::Option(Some(Box::new(v))));
                }
                Opcode::WrapOk => {
                    let v = Self::pop(&mut stack, pos)?;
                    stack.push(Value::Result(Ok(Box::new(v))));
                }
                Opcode::WrapErr => {
                    let v = Self::pop(&mut stack, pos)?;
                    stack.push(Value::Result(Err(Box::new(v))));
                }
                Opcode::MakeNone => stack.push(Value::Option(None)),
                Opcode::Propagate => {
                    let val = Self::pop(&mut stack, pos)?;
                    match val {
                        Value::Option(Some(v)) | Value::Result(Ok(v)) => stack.push(*v),
                        other @ (Value::Option(None) | Value::Result(Err(_))) => {
                            return Ok(other);
                        }
                        _ => return Err(Self::err(pos, "propagate requires Option or Result")),
                    }
                }
                Opcode::OptionResultCall {
                    operation,
                    target,
                    argc,
                } => {
                    let n = *argc as usize;
                    let start = stack.len().saturating_sub(n);
                    let extra = stack.split_off(start);
                    let val = Self::pop(&mut stack, pos)?;
                    let res = match (operation, val) {
                        (OptionResultOperation::Map, Value::List(items)) => {
                            let mut mapped = Vec::with_capacity(items.len());
                            for item in items {
                                let mut args = vec![item];
                                args.extend(extra.iter().cloned());
                                mapped.push(self.invoke_target(target, args, depth, pos)?);
                            }
                            Value::List(mapped)
                        }
                        (OptionResultOperation::Map, Value::Option(Some(v))) => {
                            let mut args = vec![*v];
                            args.extend(extra);
                            Value::Option(Some(Box::new(
                                self.invoke_target(target, args, depth, pos)?,
                            )))
                        }
                        (OptionResultOperation::Map, Value::Option(None)) => Value::Option(None),
                        (OptionResultOperation::Map, Value::Result(Ok(v))) => {
                            let mut args = vec![*v];
                            args.extend(extra);
                            Value::Result(Ok(Box::new(
                                self.invoke_target(target, args, depth, pos)?,
                            )))
                        }
                        (OptionResultOperation::Map, Value::Result(Err(e))) => {
                            Value::Result(Err(e))
                        }
                        (OptionResultOperation::MapError, Value::Result(Ok(v))) => {
                            Value::Result(Ok(v))
                        }
                        (OptionResultOperation::MapError, Value::Result(Err(e))) => {
                            let mut args = vec![*e];
                            args.extend(extra);
                            Value::Result(Err(Box::new(
                                self.invoke_target(target, args, depth, pos)?,
                            )))
                        }
                        (OptionResultOperation::AndThen, Value::Option(Some(v))) => {
                            let mut args = vec![*v];
                            args.extend(extra);
                            self.invoke_target(target, args, depth, pos)?
                        }
                        (OptionResultOperation::AndThen, Value::Option(None)) => {
                            Value::Option(None)
                        }
                        (OptionResultOperation::AndThen, Value::Result(Ok(v))) => {
                            let mut args = vec![*v];
                            args.extend(extra);
                            self.invoke_target(target, args, depth, pos)?
                        }
                        (OptionResultOperation::AndThen, Value::Result(Err(e))) => {
                            Value::Result(Err(e))
                        }
                        _ => return Err(Self::err(pos, "invalid Option/Result callback value")),
                    };
                    stack.push(res);
                }
                Opcode::FilterCall { target, argc } => {
                    let n = *argc as usize;
                    let start = stack.len().saturating_sub(n);
                    let extra = stack.split_off(start);
                    let Value::List(items) = Self::pop(&mut stack, pos)? else {
                        return Err(Self::err(pos, "filter requires a list"));
                    };
                    let mut out = Vec::new();
                    for item in items {
                        let mut args = vec![item.clone()];
                        args.extend(extra.iter().cloned());
                        match self.invoke_target(target, args, depth, pos)? {
                            Value::Bool(true) => out.push(item),
                            Value::Bool(false) => {}
                            _ => return Err(Self::err(pos, "filter predicate must return bool")),
                        }
                    }
                    stack.push(Value::List(out));
                }
                Opcode::FilterMapCall { target, argc } => {
                    let n = *argc as usize;
                    let start = stack.len().saturating_sub(n);
                    let extra = stack.split_off(start);
                    let Value::List(items) = Self::pop(&mut stack, pos)? else {
                        return Err(Self::err(pos, "filter_map requires a list"));
                    };
                    let mut out = Vec::new();
                    for item in items {
                        let mut args = vec![item];
                        args.extend(extra.iter().cloned());
                        match self.invoke_target(target, args, depth, pos)? {
                            Value::Option(Some(v)) => out.push(*v),
                            Value::Option(None) => {}
                            _ => {
                                return Err(Self::err(
                                    pos,
                                    "filter_map callback must return Option",
                                ));
                            }
                        }
                    }
                    stack.push(Value::List(out));
                }
                Opcode::ForEachCall { target, argc } => {
                    let n = *argc as usize;
                    let start = stack.len().saturating_sub(n);
                    let extra = stack.split_off(start);
                    let Value::List(items) = Self::pop(&mut stack, pos)? else {
                        return Err(Self::err(pos, "for_each requires a list"));
                    };
                    for item in items {
                        let mut args = vec![item];
                        args.extend(extra.iter().cloned());
                        let _ = self.invoke_target(target, args, depth, pos)?;
                    }
                    stack.push(Value::Unit);
                }
                Opcode::FoldCall { target, argc } => {
                    let n = *argc as usize;
                    let start = stack.len().saturating_sub(n);
                    let extra = stack.split_off(start);
                    let mut acc = Self::pop(&mut stack, pos)?;
                    let Value::List(items) = Self::pop(&mut stack, pos)? else {
                        return Err(Self::err(pos, "fold requires a list"));
                    };
                    for item in items {
                        let mut args = vec![acc, item];
                        args.extend(extra.iter().cloned());
                        acc = self.invoke_target(target, args, depth, pos)?;
                    }
                    stack.push(acc);
                }
            }
        }
        Ok(Value::Unit)
    }
}

fn compare_pq_desc(left: &Value, right: &Value) -> std::cmp::Ordering {
    match (left, right) {
        (Value::Int(a), Value::Int(b)) => b.cmp(a),
        (Value::String(a), Value::String(b)) => b.cmp(a),
        _ => std::cmp::Ordering::Equal,
    }
}
