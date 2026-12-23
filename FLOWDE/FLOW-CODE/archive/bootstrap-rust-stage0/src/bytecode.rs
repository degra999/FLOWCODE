use std::collections::HashMap;
use std::io::Write;

use crate::lexer::Position;
use crate::parser::{BinaryOperator, Expression, LoopKind, Module, PipelineStage, Statement};
use crate::runtime::RuntimeError;

const MAX_EXECUTION_STEPS: usize = 1_000_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompileError {
    pub message: String,
    pub position: Position,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Instruction {
    Push(i64, Position),
    Load(usize, Position),
    Store(usize, Position),
    Add(Position),
    AddImmediateStore {
        slot: usize,
        value: i64,
        position: Position,
    },
    CountedAdd {
        slot: usize,
        count: Option<i64>,
        increment: i64,
        loop_position: Position,
        body_position: Position,
    },
    Show(Position),
    ShowSlot(usize, Position),
    LoopStart {
        slot: usize,
        end: usize,
        position: Position,
    },
    LoopNext {
        slot: usize,
        start: usize,
        position: Position,
    },
}

#[derive(Debug)]
pub struct Program {
    instructions: Vec<Instruction>,
    slots: Vec<String>,
}

pub fn compile(module: &Module) -> Result<Program, CompileError> {
    crate::checker::check(module).map_err(|error| CompileError {
        message: format!("type check failed: {}", error.message),
        position: error.position,
    })?;
    let main = module
        .functions
        .iter()
        .find(|function| function.name == "main")
        .ok_or_else(|| CompileError {
            message: "missing `@main`".to_owned(),
            position: Position {
                source_id: 0,
                line: 1,
                column: 1,
            },
        })?;
    if !main.parameters.is_empty() {
        return Err(CompileError {
            message: "integer bytecode entry point cannot have parameters".to_owned(),
            position: Position {
                source_id: 0,
                line: 1,
                column: 1,
            },
        });
    }

    let mut compiler = Compiler {
        instructions: Vec::new(),
        slots: Vec::new(),
        slot_indices: HashMap::new(),
        loop_slots: 0,
    };
    compiler.statements(&main.body)?;
    Ok(Program {
        instructions: compiler.instructions,
        slots: compiler.slots,
    })
}

pub fn run<W: Write>(program: &Program, output: &mut W) -> Result<(), RuntimeError> {
    let mut stack = Vec::new();
    let mut slots = vec![None; program.slots.len()];
    let mut pc = 0;
    let mut steps = 0;
    while let Some(instruction) = program.instructions.get(pc) {
        if steps >= MAX_EXECUTION_STEPS {
            return Err(runtime_error(
                instruction.position(),
                format!("maximum execution step limit ({MAX_EXECUTION_STEPS}) exceeded"),
            ));
        }
        steps += 1;
        match instruction {
            Instruction::Push(value, _) => stack.push(*value),
            Instruction::Load(slot, position) => {
                let value = slots[*slot].ok_or_else(|| {
                    runtime_error(
                        *position,
                        format!("uninitialized bytecode slot `{}`", program.slots[*slot]),
                    )
                })?;
                stack.push(value);
            }
            Instruction::Store(slot, position) => {
                slots[*slot] = Some(pop(&mut stack, *position)?);
            }
            Instruction::Add(position) => {
                let right = pop(&mut stack, *position)?;
                let left = pop(&mut stack, *position)?;
                let value = left
                    .checked_add(right)
                    .ok_or_else(|| runtime_error(*position, "integer overflow"))?;
                stack.push(value);
            }
            Instruction::AddImmediateStore {
                slot,
                value: increment,
                position,
            } => {
                let current = slots[*slot].ok_or_else(|| {
                    runtime_error(
                        *position,
                        format!("uninitialized bytecode slot `{}`", program.slots[*slot]),
                    )
                })?;
                let updated = current
                    .checked_add(*increment)
                    .ok_or_else(|| runtime_error(*position, "integer overflow"))?;
                slots[*slot] = Some(updated);
            }
            Instruction::CountedAdd {
                slot,
                count,
                increment,
                loop_position,
                body_position,
            } => {
                let count = match count {
                    Some(count) => {
                        if steps >= MAX_EXECUTION_STEPS {
                            return Err(runtime_error(
                                *loop_position,
                                format!(
                                    "maximum execution step limit ({MAX_EXECUTION_STEPS}) exceeded"
                                ),
                            ));
                        }
                        steps += 1;
                        *count
                    }
                    None => pop(&mut stack, *loop_position)?,
                };
                if count < 0 {
                    return Err(runtime_error(
                        *loop_position,
                        "loop count cannot be negative",
                    ));
                }
                if count > 0 {
                    let available_steps = MAX_EXECUTION_STEPS - steps;
                    if available_steps == 0 {
                        return Err(runtime_error(
                            *body_position,
                            format!(
                                "maximum execution step limit ({MAX_EXECUTION_STEPS}) exceeded"
                            ),
                        ));
                    }
                    let current = slots[*slot].ok_or_else(|| {
                        runtime_error(
                            *body_position,
                            format!("uninitialized bytecode slot `{}`", program.slots[*slot]),
                        )
                    })?;
                    let count = usize::try_from(count).unwrap_or(usize::MAX);
                    let full_iterations = (available_steps / 2).min(count);
                    let partial_iteration = count > full_iterations && available_steps % 2 == 1;
                    let executed_iterations = full_iterations + usize::from(partial_iteration);
                    let updated =
                        i128::from(current) + i128::from(*increment) * executed_iterations as i128;
                    if !(i64::MIN as i128..=i64::MAX as i128).contains(&updated) {
                        return Err(runtime_error(*body_position, "integer overflow"));
                    }
                    if partial_iteration {
                        return Err(runtime_error(
                            *loop_position,
                            format!(
                                "maximum execution step limit ({MAX_EXECUTION_STEPS}) exceeded"
                            ),
                        ));
                    }
                    if count > full_iterations {
                        return Err(runtime_error(
                            *body_position,
                            format!(
                                "maximum execution step limit ({MAX_EXECUTION_STEPS}) exceeded"
                            ),
                        ));
                    }
                    slots[*slot] = Some(updated as i64);
                    steps += full_iterations * 2;
                }
            }
            Instruction::Show(position) => {
                let value = pop(&mut stack, *position)?;
                writeln!(output, "{value}").map_err(|error| {
                    runtime_error(*position, format!("cannot write stdout: {error}"))
                })?;
            }
            Instruction::ShowSlot(slot, position) => {
                let value = slots[*slot].ok_or_else(|| {
                    runtime_error(
                        *position,
                        format!("uninitialized bytecode slot `{}`", program.slots[*slot]),
                    )
                })?;
                writeln!(output, "{value}").map_err(|error| {
                    runtime_error(*position, format!("cannot write stdout: {error}"))
                })?;
            }
            Instruction::LoopStart {
                slot,
                end,
                position,
            } => {
                let count = pop(&mut stack, *position)?;
                if count < 0 {
                    return Err(runtime_error(*position, "loop count cannot be negative"));
                }
                slots[*slot] = Some(count);
                if count == 0 {
                    pc = *end;
                    continue;
                }
            }
            Instruction::LoopNext {
                slot,
                start,
                position,
            } => {
                let count = slots[*slot].ok_or_else(|| {
                    runtime_error(*position, "uninitialized bytecode loop counter")
                })?;
                let remaining = count - 1;
                slots[*slot] = Some(remaining);
                if remaining > 0 {
                    pc = *start;
                    continue;
                }
            }
        }
        pc += 1;
    }
    Ok(())
}

struct Compiler {
    instructions: Vec<Instruction>,
    slots: Vec<String>,
    slot_indices: HashMap<String, usize>,
    loop_slots: usize,
}

impl Compiler {
    fn statements(&mut self, statements: &[Statement]) -> Result<(), CompileError> {
        for statement in statements {
            match statement {
                Statement::Expression {
                    expression,
                    position,
                } => self.expression_statement(expression, *position)?,
                Statement::Loop {
                    kind: LoopKind::Expression(count),
                    body,
                    position,
                } => {
                    if let [
                        Statement::Expression {
                            expression: Expression::Pipeline { input, stages },
                            position: body_position,
                        },
                    ] = body.as_slice()
                        && let [PipelineStage::Bind { name, .. }] = stages.as_slice()
                        && let Expression::Binary {
                            left,
                            operator: BinaryOperator::Add,
                            right,
                        } = input.as_ref()
                        && let (Expression::Name(source), Expression::Integer(increment)) =
                            (left.as_ref(), right.as_ref())
                        && source == name
                    {
                        let slot = self.slot(name);
                        let count = if let Expression::Integer(value) = count {
                            Some(*value)
                        } else {
                            self.expression(count, *position)?;
                            None
                        };
                        self.instructions.push(Instruction::CountedAdd {
                            slot,
                            count,
                            increment: *increment,
                            loop_position: *position,
                            body_position: *body_position,
                        });
                        continue;
                    }
                    let slot = self.slots.len();
                    self.slots.push(format!("<loop:{}>", self.loop_slots));
                    self.loop_slots += 1;
                    self.expression(count, *position)?;
                    let start_instruction = self.instructions.len();
                    self.instructions.push(Instruction::LoopStart {
                        slot,
                        end: usize::MAX,
                        position: *position,
                    });
                    let body_start = self.instructions.len();
                    self.statements(body)?;
                    self.instructions.push(Instruction::LoopNext {
                        slot,
                        start: body_start,
                        position: *position,
                    });
                    let end = self.instructions.len();
                    self.instructions[start_instruction] = Instruction::LoopStart {
                        slot,
                        end,
                        position: *position,
                    };
                }
                Statement::Loop {
                    kind: LoopKind::Each { .. },
                    position,
                    ..
                } => return Err(self.unsupported(*position, "collection loops")),
                Statement::If { position, .. } => {
                    return Err(self.unsupported(*position, "conditionals"));
                }
                Statement::Match { position, .. } => {
                    return Err(CompileError {
                        message: "match is not supported by experimental bytecode backend"
                            .to_owned(),
                        position: *position,
                    });
                }
                Statement::Stop { position } => {
                    return Err(self.unsupported(*position, "`stop`"));
                }
                Statement::Next { position } => {
                    return Err(self.unsupported(*position, "`next`"));
                }
            }
        }
        Ok(())
    }

    fn expression_statement(
        &mut self,
        expression: &Expression,
        position: Position,
    ) -> Result<(), CompileError> {
        match expression {
            Expression::Pipeline { input, stages } => {
                if let Expression::Name(name) = input.as_ref()
                    && let [PipelineStage::Call { callee, arguments }] = stages.as_slice()
                    && arguments.is_empty()
                    && matches!(
                        callee,
                        Expression::Field { target, name }
                            if matches!(target.as_ref(), Expression::Name(module) if module == "io")
                                && name == "show"
                    )
                {
                    let slot = self.slot(name);
                    self.instructions
                        .push(Instruction::ShowSlot(slot, position));
                    return Ok(());
                }
                if let [PipelineStage::Bind { name, .. }] = stages.as_slice()
                    && let Expression::Binary {
                        left,
                        operator: BinaryOperator::Add,
                        right,
                    } = input.as_ref()
                    && let (Expression::Name(source), Expression::Integer(increment)) =
                        (left.as_ref(), right.as_ref())
                    && source == name
                {
                    let slot = self.slot(name);
                    self.instructions.push(Instruction::AddImmediateStore {
                        slot,
                        value: *increment,
                        position,
                    });
                    return Ok(());
                }
                self.expression(input, position)?;
                for (index, stage) in stages.iter().enumerate() {
                    match stage {
                        PipelineStage::Bind { name, .. } => {
                            if index + 1 != stages.len() {
                                return Err(self.unsupported(position, "stages after a binding"));
                            }
                            let slot = self.slot(name);
                            self.instructions.push(Instruction::Store(slot, position));
                        }
                        PipelineStage::Call { callee, arguments }
                            if arguments.is_empty()
                                && matches!(
                                    callee,
                                    Expression::Field { target, name }
                                        if matches!(target.as_ref(), Expression::Name(module) if module == "io")
                                            && name == "show"
                                ) =>
                        {
                            if index + 1 != stages.len() {
                                return Err(self.unsupported(position, "stages after `io.show`"));
                            }
                            self.instructions.push(Instruction::Show(position));
                        }
                        _ => {
                            return Err(self.unsupported(position, "pipeline stage"));
                        }
                    }
                }
                Ok(())
            }
            _ => {
                self.expression(expression, position)?;
                Err(self.unsupported(position, "standalone integer expression"))
            }
        }
    }

    fn expression(
        &mut self,
        expression: &Expression,
        position: Position,
    ) -> Result<(), CompileError> {
        match expression {
            Expression::Integer(value) => {
                self.instructions.push(Instruction::Push(*value, position));
                Ok(())
            }
            Expression::Name(name) => {
                let slot = self.slot(name);
                self.instructions.push(Instruction::Load(slot, position));
                Ok(())
            }
            Expression::Binary {
                left,
                operator: BinaryOperator::Add,
                right,
            } => {
                self.expression(left, position)?;
                self.expression(right, position)?;
                self.instructions.push(Instruction::Add(position));
                Ok(())
            }
            _ => Err(self.unsupported(position, "expression")),
        }
    }

    fn slot(&mut self, name: &str) -> usize {
        if let Some(slot) = self.slot_indices.get(name) {
            return *slot;
        }
        let slot = self.slots.len();
        self.slots.push(name.to_owned());
        self.slot_indices.insert(name.to_owned(), slot);
        slot
    }

    fn unsupported(&self, position: Position, feature: &str) -> CompileError {
        CompileError {
            message: format!("integer bytecode backend does not support {feature} yet"),
            position,
        }
    }
}

impl Instruction {
    fn position(&self) -> Position {
        match self {
            Self::Push(_, position) | Self::Load(_, position) | Self::Store(_, position) => {
                *position
            }
            Self::Add(position) | Self::Show(position) | Self::ShowSlot(_, position) => *position,
            Self::AddImmediateStore { position, .. } => *position,
            Self::CountedAdd { loop_position, .. } => *loop_position,
            Self::LoopStart { position, .. } | Self::LoopNext { position, .. } => *position,
        }
    }
}

fn pop(stack: &mut Vec<i64>, position: Position) -> Result<i64, RuntimeError> {
    stack
        .pop()
        .ok_or_else(|| runtime_error(position, "invalid bytecode stack state"))
}

fn runtime_error(position: Position, message: impl Into<String>) -> RuntimeError {
    RuntimeError {
        message: message.into(),
        position,
    }
}
