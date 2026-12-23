use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::io::{BufRead, Write};
use std::path::PathBuf;

use crate::artifact::BytecodeProgram;
use crate::lexer::Position;
use crate::vm::{self, DebugAction, DebugExecutionError, DebugHook, StackFrame};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum BreakpointTarget {
    Line { file: Option<String>, line: usize },
    Function(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StepMode {
    Start,
    Continue,
    StepInto,
    StepOver { depth: usize, line: (usize, usize) },
    StepOut { depth: usize },
}

pub struct DebugSession<R, W> {
    cmd_in: R,
    cmd_out: W,
    source_names: Vec<String>,
    breakpoints: BTreeSet<(usize, BreakpointTarget)>,
    next_bp_id: usize,
    mode: StepMode,
    last_location: Option<(usize, usize, usize)>,
    last_func_bp: Option<(usize, String)>,
    json: bool,
}

impl<R: BufRead, W: Write> DebugSession<R, W> {
    pub fn new(cmd_in: R, cmd_out: W, source_paths: Vec<PathBuf>, json: bool) -> Self {
        let source_names = source_paths
            .into_iter()
            .map(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .map(str::to_owned)
                    .unwrap_or_else(|| p.display().to_string())
            })
            .collect();
        Self {
            cmd_in,
            cmd_out,
            source_names,
            breakpoints: BTreeSet::new(),
            next_bp_id: 1,
            mode: StepMode::Start,
            last_location: None,
            last_func_bp: None,
            json,
        }
    }

    pub fn source_label(&self, source_id: usize) -> String {
        self.source_names
            .get(source_id)
            .cloned()
            .unwrap_or_else(|| format!("<source:{source_id}>"))
    }

    fn emit(&mut self, text: &str) {
        let _ = writeln!(self.cmd_out, "{text}");
        let _ = self.cmd_out.flush();
    }

    fn add_breakpoint(&mut self, spec: &str) -> String {
        let target = if let Some((file, line_str)) = spec.rsplit_once(':') {
            match line_str.parse::<usize>() {
                Ok(line) => BreakpointTarget::Line {
                    file: if file.is_empty() {
                        None
                    } else {
                        Some(file.to_owned())
                    },
                    line,
                },
                Err(_) => return format!("invalid breakpoint line: {spec}"),
            }
        } else if let Ok(line) = spec.parse::<usize>() {
            BreakpointTarget::Line { file: None, line }
        } else {
            BreakpointTarget::Function(spec.trim_start_matches('@').to_owned())
        };
        let id = self.next_bp_id;
        self.next_bp_id += 1;
        let desc = match &target {
            BreakpointTarget::Line {
                file: Some(f),
                line,
            } => format!("{f}:{line}"),
            BreakpointTarget::Line { file: None, line } => format!("line {line}"),
            BreakpointTarget::Function(name) => format!("@{name}"),
        };
        self.breakpoints.insert((id, target));
        if self.json {
            format!(
                "{{\"event\":\"breakpoint_set\",\"id\":{id},\"target\":{}}}",
                json_string(&desc)
            )
        } else {
            format!("breakpoint #{id} set at {desc}")
        }
    }

    fn delete_breakpoint(&mut self, id_str: &str) -> String {
        let Ok(id) = id_str.parse::<usize>() else {
            return format!("invalid breakpoint id: {id_str}");
        };
        let before = self.breakpoints.len();
        self.breakpoints.retain(|(bp_id, _)| *bp_id != id);
        if self.breakpoints.len() < before {
            if self.json {
                format!("{{\"event\":\"breakpoint_deleted\",\"id\":{id}}}")
            } else {
                format!("deleted breakpoint #{id}")
            }
        } else {
            format!("breakpoint #{id} not found")
        }
    }

    fn matches_breakpoint(&self, func_name: &str, pos: Position) -> Option<usize> {
        let cur_file = self.source_label(pos.source_id);
        for (id, target) in &self.breakpoints {
            match target {
                BreakpointTarget::Function(name) => {
                    if func_name == name
                        && self.last_func_bp.as_ref().map(|(_, n)| n.as_str())
                            != Some(name.as_str())
                    {
                        return Some(*id);
                    }
                }
                BreakpointTarget::Line { file, line } => {
                    if pos.line == *line {
                        let file_ok = match file {
                            None => true,
                            Some(f) => cur_file == *f || cur_file.ends_with(f.as_str()),
                        };
                        if file_ok {
                            return Some(*id);
                        }
                    }
                }
            }
        }
        None
    }

    fn format_frames(&self, frames: &[StackFrame]) -> String {
        if self.json {
            let mut out = String::from("[");
            for (idx, frame) in frames.iter().enumerate() {
                if idx > 0 {
                    out.push(',');
                }
                let file = self.source_label(frame.position.source_id);
                let _ = write!(
                    out,
                    "{{\"index\":{idx},\"function\":{},\"file\":{},\"line\":{},\"column\":{},\"locals\":[",
                    json_string(&frame.function),
                    json_string(&file),
                    frame.position.line,
                    frame.position.column
                );
                for (lidx, (name, value)) in frame.locals.iter().enumerate() {
                    if lidx > 0 {
                        out.push(',');
                    }
                    let _ = write!(
                        out,
                        "{{\"name\":{},\"value\":{}}}",
                        json_string(name),
                        json_string(value)
                    );
                }
                out.push_str("]}");
            }
            out.push(']');
            out
        } else {
            let mut out = String::new();
            for (idx, frame) in frames.iter().enumerate() {
                let file = self.source_label(frame.position.source_id);
                let _ = writeln!(
                    out,
                    "  #{idx} @{} at {}:{}:{}",
                    frame.function, file, frame.position.line, frame.position.column
                );
            }
            out.trim_end().to_owned()
        }
    }

    fn format_locals(&self, frames: &[StackFrame], index: usize) -> String {
        let Some(frame) = frames.get(index) else {
            return format!("invalid frame index: {index}");
        };
        if self.json {
            let mut out = String::new();
            let _ = write!(out, "{{\"event\":\"locals\",\"frame\":{index},\"locals\":[");
            for (lidx, (name, value)) in frame.locals.iter().enumerate() {
                if lidx > 0 {
                    out.push(',');
                }
                let _ = write!(
                    out,
                    "{{\"name\":{},\"value\":{}}}",
                    json_string(name),
                    json_string(value)
                );
            }
            out.push_str("]}");
            out
        } else if frame.locals.is_empty() {
            format!("frame #{index} (@{}): (no locals)", frame.function)
        } else {
            let mut out = format!("frame #{index} (@{}):", frame.function);
            for (name, value) in &frame.locals {
                let _ = write!(out, "\n  {name} = {value}");
            }
            out
        }
    }
}

impl<R: BufRead, W: Write> DebugHook for DebugSession<R, W> {
    fn should_pause(
        &mut self,
        _func_idx: usize,
        func_name: &str,
        depth: usize,
        pos: Position,
    ) -> Option<&'static str> {
        let loc = (pos.source_id, pos.line, depth);
        if self.last_location == Some(loc) {
            return None;
        }
        if let Some((bp_depth, ref bp_name)) = self.last_func_bp
            && (depth != bp_depth || bp_name != func_name)
        {
            self.last_func_bp = None;
        }
        let reason = match self.mode {
            StepMode::Start => Some("entry"),
            StepMode::StepInto => Some("step"),
            StepMode::StepOver {
                depth: target,
                line,
            } => {
                if depth < target || (depth == target && (pos.source_id, pos.line) != line) {
                    Some("next")
                } else {
                    self.matches_breakpoint(func_name, pos)
                        .map(|_| "breakpoint")
                }
            }
            StepMode::StepOut { depth: target } => {
                if depth < target {
                    Some("out")
                } else {
                    self.matches_breakpoint(func_name, pos)
                        .map(|_| "breakpoint")
                }
            }
            StepMode::Continue => self
                .matches_breakpoint(func_name, pos)
                .map(|_| "breakpoint"),
        };
        if let Some(r) = reason {
            self.last_location = Some(loc);
            if r == "breakpoint" {
                self.last_func_bp = Some((depth, func_name.to_owned()));
            }
        }
        reason
    }

    fn on_pause(&mut self, reason: &str, frames: &[StackFrame]) -> DebugAction {
        let top = frames.first();
        if let Some(frame) = top {
            let file = self.source_label(frame.position.source_id);
            if self.json {
                let msg = format!(
                    "{{\"event\":\"stopped\",\"reason\":{},\"function\":{},\"file\":{},\"line\":{},\"column\":{},\"frames\":{}}}",
                    json_string(reason),
                    json_string(&frame.function),
                    json_string(&file),
                    frame.position.line,
                    frame.position.column,
                    self.format_frames(frames)
                );
                self.emit(&msg);
            } else {
                self.emit(&format!(
                    "stopped ({reason}) in @{} at {}:{}:{}",
                    frame.function, file, frame.position.line, frame.position.column
                ));
            }
        }

        let current_depth = frames.len().saturating_sub(1);
        let current_line = top
            .map(|f| (f.position.source_id, f.position.line))
            .unwrap_or((0, 0));

        let mut line = String::new();
        loop {
            if !self.json {
                let _ = write!(self.cmd_out, "(flow-debug) ");
                let _ = self.cmd_out.flush();
            }
            line.clear();
            match self.cmd_in.read_line(&mut line) {
                Ok(0) => return DebugAction::Abort,
                Ok(_) => {}
                Err(_) => return DebugAction::Abort,
            }
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let mut parts = trimmed.split_whitespace();
            let cmd = parts.next().unwrap_or_default();
            let arg = parts.next();

            match cmd {
                "c" | "continue" => {
                    self.mode = StepMode::Continue;
                    return DebugAction::Continue;
                }
                "s" | "step" | "step-into" => {
                    self.mode = StepMode::StepInto;
                    return DebugAction::StepInto;
                }
                "n" | "next" | "step-over" => {
                    self.mode = StepMode::StepOver {
                        depth: current_depth,
                        line: current_line,
                    };
                    return DebugAction::StepOver;
                }
                "o" | "out" | "step-out" => {
                    self.mode = StepMode::StepOut {
                        depth: current_depth,
                    };
                    return DebugAction::StepOut;
                }
                "b" | "break" => {
                    if let Some(spec) = arg {
                        let msg = self.add_breakpoint(spec);
                        self.emit(&msg);
                    } else {
                        self.emit("usage: break <line|file:line|function>");
                    }
                }
                "d" | "delete" => {
                    if let Some(id) = arg {
                        let msg = self.delete_breakpoint(id);
                        self.emit(&msg);
                    } else {
                        self.emit("usage: delete <breakpoint-id>");
                    }
                }
                "bt" | "backtrace" => {
                    let msg = if self.json {
                        format!(
                            "{{\"event\":\"backtrace\",\"frames\":{}}}",
                            self.format_frames(frames)
                        )
                    } else {
                        self.format_frames(frames)
                    };
                    self.emit(&msg);
                }
                "locals" | "vars" => {
                    let idx = arg.and_then(|s| s.parse::<usize>().ok()).unwrap_or(0);
                    let msg = self.format_locals(frames, idx);
                    self.emit(&msg);
                }
                "q" | "quit" | "abort" => {
                    return DebugAction::Abort;
                }
                "h" | "help" => {
                    self.emit("commands: continue (c), step (s), next (n), out (o), break <line|file:line|fn>, delete <id>, backtrace (bt), locals [frame], quit (q)");
                }
                other => {
                    self.emit(&format!("unknown debug command: {other} (type `help`)"));
                }
            }
        }
    }
}

/// Runs a decoded `.flowc` artifact under a `DebugSession`.
#[allow(clippy::too_many_arguments)]
pub fn run_program<DR, DW, R, W, E>(
    program: &BytecodeProgram,
    session: &mut DebugSession<DR, DW>,
    input: R,
    output: W,
    error_output: E,
    project_root: impl AsRef<std::path::Path>,
    allow_process: bool,
    arguments: Vec<String>,
    sources: Vec<PathBuf>,
) -> Result<(), DebugExecutionError>
where
    DR: BufRead,
    DW: Write,
    R: BufRead,
    W: Write,
    E: Write,
{
    vm::run_with_debug_hook(
        program,
        input,
        output,
        error_output,
        project_root,
        allow_process,
        arguments,
        sources,
        session,
    )
}

/// Formats a structured call-stack trace for runtime errors (foundation for `#221`).
pub fn format_stack_trace(frames: &[StackFrame], source_paths: &[PathBuf]) -> String {
    if frames.is_empty() {
        return String::new();
    }
    let mut out = String::from("stack trace:\n");
    for (idx, frame) in frames.iter().enumerate() {
        let file = source_paths
            .get(frame.position.source_id)
            .and_then(|p| p.file_name().and_then(|n| n.to_str()))
            .map(str::to_owned)
            .unwrap_or_else(|| format!("<source:{}>", frame.position.source_id));
        let _ = writeln!(
            out,
            "  #{idx} @{} at {}:{}:{}",
            frame.function, file, frame.position.line, frame.position.column
        );
    }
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
