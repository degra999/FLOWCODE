use std::collections::HashSet;
use std::collections::{BTreeMap, HashMap};
use std::error::Error;
use std::fmt;

use crate::checker::{self, Binding, Checker, Type};
use crate::compiler::CheckedProject;
use crate::lexer::{Position, StringLiteral, StringPart};
use crate::parser::{
    BinaryOperator, Expression, FunctionDecl, LoopKind, Module, OptionResultOperation,
    PipelineStage, Statement, UnaryOperator,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SymbolId(pub usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FunctionId(pub usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StructId(pub usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EnumId(pub usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FieldId(pub usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub source_id: usize,
    pub line: usize,
    pub column: usize,
}

impl From<Position> for Span {
    fn from(position: Position) -> Self {
        Self {
            source_id: position.source_id,
            line: position.line,
            column: position.column,
        }
    }
}

impl From<Span> for Position {
    fn from(span: Span) -> Self {
        Self {
            source_id: span.source_id,
            line: span.line,
            column: span.column,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IrError {
    pub message: String,
    pub span: Span,
}

impl IrError {
    pub fn new(span: impl Into<Span>, message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            span: span.into(),
        }
    }
}

impl fmt::Display for IrError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} at {}:{}",
            self.message, self.span.line, self.span.column
        )
    }
}

impl Error for IrError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IrType {
    Int,
    Float,
    Bool,
    String,
    Unit,
    /// Element type of an empty collection/wrapper before specialization (only permitted nested in containers).
    Uninhabited,
    List(Box<IrType>),
    Set(Box<IrType>),
    PriorityQueue(Box<IrType>),
    Map(Box<IrType>),
    Option(Box<IrType>),
    Result(Box<IrType>, Box<IrType>),
    Struct(StructId),
    Enum(EnumId),
}

impl IrType {
    pub fn display_name(&self, module: &IrModule) -> String {
        match self {
            Self::Int => "int".to_owned(),
            Self::Float => "float".to_owned(),
            Self::Bool => "bool".to_owned(),
            Self::String => "string".to_owned(),
            Self::Unit => "unit".to_owned(),
            Self::Uninhabited => "!".to_owned(),
            Self::List(inner) => format!("list<{}>", inner.display_name(module)),
            Self::Set(inner) => format!("Set<{}>", inner.display_name(module)),
            Self::PriorityQueue(inner) => format!("PriorityQueue<{}>", inner.display_name(module)),
            Self::Map(inner) => format!("map<string, {}>", inner.display_name(module)),
            Self::Option(inner) => format!("Option<{}>", inner.display_name(module)),
            Self::Result(ok, err) => {
                format!(
                    "Result<{}, {}>",
                    ok.display_name(module),
                    err.display_name(module)
                )
            }
            Self::Struct(id) => module
                .structs
                .get(id.0)
                .map(|decl| format!("#{}", decl.name))
                .unwrap_or_else(|| format!("#<invalid:{}>", id.0)),
            Self::Enum(id) => module
                .enums
                .get(id.0)
                .map(|e| format!("#{}", e.name))
                .unwrap_or_else(|| format!("#<invalid-enum:{}>", id.0)),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CapabilitySet {
    pub filesystem: bool,
    pub process: bool,
    pub stdin: bool,
    pub stdout: bool,
    pub stderr: bool,
    pub clock: bool,
    pub cli_args: bool,
}

impl CapabilitySet {
    pub const BIT_FILESYSTEM: u32 = 1 << 0;
    pub const BIT_PROCESS: u32 = 1 << 1;
    pub const BIT_STDIN: u32 = 1 << 2;
    pub const BIT_STDOUT: u32 = 1 << 3;
    pub const BIT_STDERR: u32 = 1 << 4;
    pub const BIT_CLOCK: u32 = 1 << 5;
    pub const BIT_CLI_ARGS: u32 = 1 << 6;

    pub fn to_bits(self) -> u32 {
        let mut bits = 0;
        if self.filesystem {
            bits |= Self::BIT_FILESYSTEM;
        }
        if self.process {
            bits |= Self::BIT_PROCESS;
        }
        if self.stdin {
            bits |= Self::BIT_STDIN;
        }
        if self.stdout {
            bits |= Self::BIT_STDOUT;
        }
        if self.stderr {
            bits |= Self::BIT_STDERR;
        }
        if self.clock {
            bits |= Self::BIT_CLOCK;
        }
        if self.cli_args {
            bits |= Self::BIT_CLI_ARGS;
        }
        bits
    }

    pub fn from_bits(bits: u32) -> Self {
        Self {
            filesystem: bits & Self::BIT_FILESYSTEM != 0,
            process: bits & Self::BIT_PROCESS != 0,
            stdin: bits & Self::BIT_STDIN != 0,
            stdout: bits & Self::BIT_STDOUT != 0,
            stderr: bits & Self::BIT_STDERR != 0,
            clock: bits & Self::BIT_CLOCK != 0,
            cli_args: bits & Self::BIT_CLI_ARGS != 0,
        }
    }

    fn record_std(&mut self, module: &str, member: &str) {
        match (module, member) {
            ("fs", _) => self.filesystem = true,
            ("sys", "run") => self.process = true,
            ("sys", "args") => self.cli_args = true,
            ("sys", "now") | ("sys", "wait") => self.clock = true,
            ("io", "ask") => self.stdin = true,
            ("io", "show") | ("io", "write") | ("io", "flush") => self.stdout = true,
            ("io", "show_error") | ("debug", "print") => self.stderr = true,
            _ => {}
        }
    }

    /// Returns `true` when the program requires zero host/OS capabilities
    /// (safe for pure portable / WebAssembly sandbox execution).
    pub fn is_pure_portable(&self) -> bool {
        self.to_bits() == 0
    }

    /// Returns `true` when calling `module.member` requires no OS/host capability.
    pub fn is_portable_std_call(module: &str, member: &str) -> bool {
        let mut caps = Self::default();
        caps.record_std(module, member);
        caps.is_pure_portable()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IrField {
    pub name: String,
    pub ty: IrType,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IrStruct {
    pub id: StructId,
    pub name: String,
    pub builtin: bool,
    pub fields: Vec<IrField>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IrVariant {
    pub name: String,
    pub tag: usize,
    pub fields: Vec<IrField>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IrEnum {
    pub id: EnumId,
    pub name: String,
    pub variants: Vec<IrVariant>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IrLocal {
    pub id: SymbolId,
    pub name: String,
    pub ty: IrType,
    pub mutable: bool,
    pub is_parameter: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct IrFunction {
    pub id: FunctionId,
    pub name: String,
    pub parameters: Vec<SymbolId>,
    pub return_type: IrType,
    pub locals: Vec<IrLocal>,
    pub body: Vec<IrStmt>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct IrModule {
    pub structs: Vec<IrStruct>,
    pub enums: Vec<IrEnum>,
    pub functions: Vec<IrFunction>,
    pub entry: FunctionId,
    pub capabilities: CapabilitySet,
}

#[derive(Debug, Clone, PartialEq)]
pub enum IrCallTarget {
    User(FunctionId),
    StructCtor(StructId),
    EnumCtor { enum_id: EnumId, variant_idx: usize },
    Std { module: String, member: String },
}

#[derive(Debug, Clone, PartialEq)]
pub enum IrStringPart {
    Text(String),
    Local(SymbolId),
}

#[derive(Debug, Clone, PartialEq)]
pub enum IrStmt {
    Expr(IrExpr),
    Bind {
        local: SymbolId,
        mutable: bool,
        value: IrExpr,
        span: Span,
    },
    Assign {
        local: SymbolId,
        value: IrExpr,
        span: Span,
    },
    If {
        condition: IrExpr,
        yes: Vec<IrStmt>,
        no: Vec<IrStmt>,
        span: Span,
    },
    LoopCount {
        count: IrExpr,
        body: Vec<IrStmt>,
        span: Span,
    },
    LoopWhile {
        condition: IrExpr,
        body: Vec<IrStmt>,
        span: Span,
    },
    LoopEach {
        collection: IrExpr,
        item: SymbolId,
        body: Vec<IrStmt>,
        span: Span,
    },
    Stop {
        span: Span,
    },
    Next {
        span: Span,
    },
    Return {
        value: Option<IrExpr>,
        span: Span,
    },
    Match {
        target: IrExpr,
        target_local: SymbolId,
        enum_id: EnumId,
        arms: Vec<IrMatchArm>,
        span: Span,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct IrMatchArm {
    /// `None` represents wildcard `_`.
    pub variant_idx: Option<usize>,
    pub bindings: Vec<SymbolId>,
    pub body: Vec<IrStmt>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct IrExpr {
    pub ty: IrType,
    pub span: Span,
    pub kind: IrExprKind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum IrExprKind {
    Unit,
    Int(i64),
    Float(f64),
    Bool(bool),
    String(String),
    FormatString(Vec<IrStringPart>),
    Local(SymbolId),
    List(Vec<IrExpr>),
    Map(Vec<(String, IrExpr)>),
    Field {
        target: Box<IrExpr>,
        struct_id: StructId,
        field_id: FieldId,
    },
    Unary {
        operator: UnaryOperator,
        operand: Box<IrExpr>,
    },
    Binary {
        left: Box<IrExpr>,
        operator: BinaryOperator,
        right: Box<IrExpr>,
    },
    Call {
        target: IrCallTarget,
        arguments: Vec<IrExpr>,
    },
    Fallback {
        value: Box<IrExpr>,
        fallback: Box<IrExpr>,
    },
    FallbackCall {
        value: Box<IrExpr>,
        target: IrCallTarget,
        arguments: Vec<IrExpr>,
    },
    OptionResultCall {
        operation: OptionResultOperation,
        value: Box<IrExpr>,
        target: IrCallTarget,
        arguments: Vec<IrExpr>,
    },
    FilterCall {
        value: Box<IrExpr>,
        target: IrCallTarget,
        arguments: Vec<IrExpr>,
    },
    FilterMapCall {
        value: Box<IrExpr>,
        target: IrCallTarget,
        arguments: Vec<IrExpr>,
    },
    ForEachCall {
        value: Box<IrExpr>,
        target: IrCallTarget,
        arguments: Vec<IrExpr>,
    },
    FoldCall {
        value: Box<IrExpr>,
        target: IrCallTarget,
        initial: Box<IrExpr>,
        arguments: Vec<IrExpr>,
    },
    Propagate {
        value: Box<IrExpr>,
    },
    Fail {
        value: Box<IrExpr>,
        error_local: SymbolId,
        body: Vec<IrStmt>,
    },
    PipelineTemp {
        value: Box<IrExpr>,
        stages: Vec<IrPipelineStage>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum IrPipelineStage {
    Bind {
        local: SymbolId,
        mutable: bool,
        span: Span,
    },
    Assign {
        local: SymbolId,
        span: Span,
    },
    LoopEach {
        item: SymbolId,
        body: Vec<IrStmt>,
        span: Span,
    },
}

const BUILTIN_STRUCTS: &[(&str, &[(&str, &str)])] = &[
    ("IoError", &[("message", "string")]),
    ("BoundsError", &[("message", "string")]),
    ("ParseError", &[("message", "string")]),
    ("OverflowError", &[("message", "string")]),
    ("MathError", &[("message", "string")]),
    ("RangeError", &[("message", "string")]),
    ("CapacityError", &[("message", "string")]),
    ("ProcessError", &[("message", "string")]),
    ("CapabilityDenied", &[("message", "string")]),
    (
        "ProcessOutput",
        &[
            ("status", "int"),
            ("stdout", "string"),
            ("stderr", "string"),
        ],
    ),
    (
        "FileMetadata",
        &[
            ("is_file", "bool"),
            ("is_dir", "bool"),
            ("is_readonly", "bool"),
            ("size_bytes", "int"),
            ("modified_ms", "int"),
        ],
    ),
];

pub fn lower_project(project: &CheckedProject) -> Result<IrModule, IrError> {
    lower_module(project.module())
}

pub fn lower_module(module: &Module) -> Result<IrModule, IrError> {
    let checker = checker::resolve_module_types(module)
        .map_err(|error| IrError::new(error.position, error.message))?;

    let mut struct_ids: HashMap<String, StructId> = HashMap::new();
    let mut structs: Vec<IrStruct> = Vec::new();

    // Canonical order: user structs sorted by name, then builtin nominal structs.
    let mut sorted_user_structs: Vec<_> = module.structs.iter().collect();
    sorted_user_structs.sort_by(|a, b| a.name.cmp(&b.name));
    for decl in &sorted_user_structs {
        let id = StructId(structs.len());
        struct_ids.insert(decl.name.clone(), id);
        structs.push(IrStruct {
            id,
            name: decl.name.clone(),
            builtin: false,
            fields: Vec::new(),
        });
    }
    for (name, _) in BUILTIN_STRUCTS {
        if !struct_ids.contains_key(*name) {
            let id = StructId(structs.len());
            struct_ids.insert((*name).to_owned(), id);
            structs.push(IrStruct {
                id,
                name: (*name).to_owned(),
                builtin: true,
                fields: Vec::new(),
            });
        }
    }

    // Populate fields after all StructIds are assigned to handle nested/mutually referencing structs.
    // Canonical order: user enums sorted by name (IDs registered before struct fields so structs can hold #Enum).
    let mut enum_ids: HashMap<String, EnumId> = HashMap::new();
    let mut enums: Vec<IrEnum> = Vec::new();
    let mut sorted_user_enums: Vec<_> = module.enums.iter().collect();
    sorted_user_enums.sort_by(|a, b| a.name.cmp(&b.name));
    for decl in &sorted_user_enums {
        let id = EnumId(enums.len());
        enum_ids.insert(decl.name.clone(), id);
        enums.push(IrEnum {
            id,
            name: decl.name.clone(),
            variants: Vec::new(),
        });
    }
    for decl in &sorted_user_structs {
        let sid = struct_ids[&decl.name];
        let mut fields = Vec::with_capacity(decl.fields.len());
        for field in &decl.fields {
            let ty = Type::from_ref(&field.ty)
                .map_err(|message| IrError::new(field.ty.position, message))?;
            let ir_ty = convert_type(&ty, &struct_ids, &enum_ids, field.ty.position.into())?;
            fields.push(IrField {
                name: field.name.clone(),
                ty: ir_ty,
            });
        }
        structs[sid.0].fields = fields;
    }
    for (name, field_specs) in BUILTIN_STRUCTS {
        let sid = struct_ids[*name];
        if structs[sid.0].builtin {
            structs[sid.0].fields = field_specs
                .iter()
                .map(|(fname, ftype)| IrField {
                    name: (*fname).to_owned(),
                    ty: match *ftype {
                        "int" => IrType::Int,
                        "bool" => IrType::Bool,
                        "string" => IrType::String,
                        _ => unreachable!("builtin struct field type must be known"),
                    },
                })
                .collect();
        }
    }

    for decl in &sorted_user_enums {
        let eid = enum_ids[&decl.name];
        let mut variants = Vec::with_capacity(decl.variants.len());
        for (tag, v) in decl.variants.iter().enumerate() {
            let mut fields = Vec::with_capacity(v.fields.len());
            for field in &v.fields {
                let ty = Type::from_ref(&field.ty)
                    .map_err(|message| IrError::new(field.ty.position, message))?;
                let ir_ty = convert_type(&ty, &struct_ids, &enum_ids, field.ty.position.into())?;
                fields.push(IrField {
                    name: field.name.clone(),
                    ty: ir_ty,
                });
            }
            variants.push(IrVariant {
                name: v.name.clone(),
                tag,
                fields,
            });
        }
        enums[eid.0].variants = variants;
    }

    // Canonical order: functions sorted by name for deterministic symbol assignment.
    let mut sorted_functions: Vec<&FunctionDecl> = module.functions.iter().collect();
    sorted_functions.sort_by(|a, b| a.name.cmp(&b.name));
    let mut function_ids: HashMap<String, FunctionId> = HashMap::new();
    for (index, decl) in sorted_functions.iter().enumerate() {
        function_ids.insert(decl.name.clone(), FunctionId(index));
    }

    let entry = *function_ids.get("main").ok_or_else(|| {
        IrError::new(
            Position {
                source_id: 0,
                line: 1,
                column: 1,
            },
            "missing `@main` function",
        )
    })?;

    let mut capabilities = CapabilitySet::default();
    let mut ir_functions = Vec::with_capacity(sorted_functions.len());

    for decl in sorted_functions {
        let mut lowerer = FunctionLowerer {
            checker: &checker,
            struct_ids: &struct_ids,
            structs: &structs,
            enum_ids: &enum_ids,
            enums: &enums,
            function_ids: &function_ids,
            capabilities: &mut capabilities,
            locals: Vec::new(),
            type_env: HashMap::new(),
            scopes: vec![HashMap::new()],
        };
        let fid = function_ids[&decl.name];
        let sig = checker
            .functions
            .get(decl.name.as_str())
            .expect("function signature exists after checking");
        let return_span = first_span(decl);
        let return_type = convert_type(&sig.return_type, &struct_ids, &enum_ids, return_span)?;
        let mut parameters = Vec::with_capacity(decl.parameters.len());
        for (param, param_ty) in decl.parameters.iter().zip(&sig.parameters) {
            let ir_ty = convert_type(param_ty, &struct_ids, &enum_ids, param.ty.position.into())?;
            let sym = lowerer.declare_local(&param.name, ir_ty, false, true);
            lowerer.type_env.insert(
                param.name.clone(),
                Binding {
                    ty: param_ty.clone(),
                    mutable: false,
                },
            );
            parameters.push(sym);
        }
        let back_target = Some(&sig.return_type);
        let body = lowerer.lower_statements(&decl.body, back_target, decl)?;
        ir_functions.push(IrFunction {
            id: fid,
            name: decl.name.clone(),
            parameters,
            return_type,
            locals: lowerer.locals,
            body,
            span: return_span,
        });
    }

    let ir = IrModule {
        structs,
        enums,
        functions: ir_functions,
        entry,
        capabilities,
    };
    verify(&ir)?;
    Ok(ir)
}

fn first_span(function: &FunctionDecl) -> Span {
    if let Some(stmt) = function.body.first() {
        return statement_position(stmt).into();
    }
    if let Some(param) = function.parameters.first() {
        return param.ty.position.into();
    }
    Span {
        source_id: 0,
        line: 1,
        column: 1,
    }
}

fn statement_position(statement: &Statement) -> Position {
    match statement {
        Statement::Expression { position, .. }
        | Statement::If { position, .. }
        | Statement::Loop { position, .. }
        | Statement::Match { position, .. }
        | Statement::Stop { position }
        | Statement::Next { position } => *position,
    }
}

fn convert_type(
    ty: &Type,
    struct_ids: &HashMap<String, StructId>,
    enum_ids: &HashMap<String, EnumId>,
    span: Span,
) -> Result<IrType, IrError> {
    convert_type_inner(ty, struct_ids, enum_ids, span, false)
}

fn convert_type_inner(
    ty: &Type,
    struct_ids: &HashMap<String, StructId>,
    enum_ids: &HashMap<String, EnumId>,
    span: Span,
    allow_uninhabited: bool,
) -> Result<IrType, IrError> {
    match ty {
        Type::Unknown if allow_uninhabited => Ok(IrType::Uninhabited),
        Type::Unknown => Err(IrError::new(
            span,
            "unresolved type encountered during Typed IR lowering",
        )),
        Type::Int => Ok(IrType::Int),
        Type::Float => Ok(IrType::Float),
        Type::Bool => Ok(IrType::Bool),
        Type::String => Ok(IrType::String),
        Type::Unit => Ok(IrType::Unit),
        Type::List(inner) => Ok(IrType::List(Box::new(convert_type_inner(
            inner, struct_ids, enum_ids, span, true,
        )?))),
        Type::Set(inner) => Ok(IrType::Set(Box::new(convert_type_inner(
            inner, struct_ids, enum_ids, span, true,
        )?))),
        Type::PriorityQueue(inner) => Ok(IrType::PriorityQueue(Box::new(convert_type_inner(
            inner, struct_ids, enum_ids, span, true,
        )?))),
        Type::Map(inner) => Ok(IrType::Map(Box::new(convert_type_inner(
            inner, struct_ids, enum_ids, span, true,
        )?))),
        Type::Option(inner) => Ok(IrType::Option(Box::new(convert_type_inner(
            inner, struct_ids, enum_ids, span, true,
        )?))),
        Type::Result(ok, err) => Ok(IrType::Result(
            Box::new(convert_type_inner(ok, struct_ids, enum_ids, span, true)?),
            Box::new(convert_type_inner(err, struct_ids, enum_ids, span, true)?),
        )),
        Type::Struct(name) => {
            if let Some(eid) = enum_ids.get(name).copied() {
                return Ok(IrType::Enum(eid));
            }
            let sid = struct_ids
                .get(name)
                .copied()
                .ok_or_else(|| IrError::new(span, format!("unknown structure `#{name}`")))?;
            Ok(IrType::Struct(sid))
        }
    }
}

struct FunctionLowerer<'a> {
    checker: &'a Checker<'a>,
    struct_ids: &'a HashMap<String, StructId>,
    structs: &'a [IrStruct],
    enum_ids: &'a HashMap<String, EnumId>,
    enums: &'a [IrEnum],
    function_ids: &'a HashMap<String, FunctionId>,
    capabilities: &'a mut CapabilitySet,
    locals: Vec<IrLocal>,
    type_env: HashMap<String, Binding>,
    scopes: Vec<HashMap<String, SymbolId>>,
}

impl<'a> FunctionLowerer<'a> {
    fn declare_local(
        &mut self,
        name: &str,
        ty: IrType,
        mutable: bool,
        is_parameter: bool,
    ) -> SymbolId {
        let id = SymbolId(self.locals.len());
        self.locals.push(IrLocal {
            id,
            name: name.to_owned(),
            ty,
            mutable,
            is_parameter,
        });
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name.to_owned(), id);
        }
        id
    }

    fn lookup_local(&self, name: &str, span: Span) -> Result<SymbolId, IrError> {
        for scope in self.scopes.iter().rev() {
            if let Some(id) = scope.get(name) {
                return Ok(*id);
            }
        }
        Err(IrError::new(span, format!("unresolved local `{name}`")))
    }

    fn resolve_target(&mut self, callee: &Expression, span: Span) -> Result<IrCallTarget, IrError> {
        match callee {
            Expression::Name(name) => {
                if let Some(fid) = self.function_ids.get(name) {
                    Ok(IrCallTarget::User(*fid))
                } else if let Some(sid) = self.struct_ids.get(name) {
                    Ok(IrCallTarget::StructCtor(*sid))
                } else {
                    Err(IrError::new(
                        span,
                        format!("unresolved call target `{name}`"),
                    ))
                }
            }
            Expression::Field { target, name } => {
                if let Expression::Name(module) = target.as_ref() {
                    if let Some(eid) = self.enum_ids.get(module).copied() {
                        let variant_idx = self.enums[eid.0]
                            .variants
                            .iter()
                            .position(|v| v.name == *name)
                            .ok_or_else(|| {
                                IrError::new(
                                    span,
                                    format!("enum `#{module}` has no variant `{name}`"),
                                )
                            })?;
                        return Ok(IrCallTarget::EnumCtor {
                            enum_id: eid,
                            variant_idx,
                        });
                    }
                    self.capabilities.record_std(module, name);
                    Ok(IrCallTarget::Std {
                        module: module.clone(),
                        member: name.clone(),
                    })
                } else {
                    Err(IrError::new(span, "invalid qualified call target"))
                }
            }
            _ => Err(IrError::new(span, "invalid call target")),
        }
    }

    fn infer_expr_type(
        &self,
        expression: &Expression,
        position: Position,
        back_target: Option<&Type>,
        function: &FunctionDecl,
    ) -> Result<Type, IrError> {
        let mut temp_env = self.type_env.clone();
        let mut dummy_returns = Vec::new();
        self.checker
            .check_expression(
                expression,
                &mut temp_env,
                position,
                back_target,
                &mut dummy_returns,
                function,
                false,
            )
            .map_err(|error| IrError::new(error.position, error.message))
    }

    fn lower_statements(
        &mut self,
        statements: &[Statement],
        back_target: Option<&Type>,
        function: &FunctionDecl,
    ) -> Result<Vec<IrStmt>, IrError> {
        let mut out = Vec::new();
        for statement in statements {
            match statement {
                Statement::Expression {
                    expression,
                    position,
                } => {
                    self.lower_expression_statement(
                        expression,
                        *position,
                        back_target,
                        function,
                        &mut out,
                    )?;
                }
                Statement::If {
                    condition,
                    yes,
                    no,
                    position,
                } => {
                    let cond_ir =
                        self.lower_expr(condition, *position, back_target, function, None)?;
                    let saved_env = self.type_env.clone();
                    self.scopes.push(HashMap::new());
                    let yes_ir = self.lower_statements(yes, back_target, function)?;
                    self.scopes.pop();
                    self.type_env = saved_env.clone();
                    self.scopes.push(HashMap::new());
                    let no_ir = self.lower_statements(no, back_target, function)?;
                    self.scopes.pop();
                    self.type_env = saved_env;
                    out.push(IrStmt::If {
                        condition: cond_ir,
                        yes: yes_ir,
                        no: no_ir,
                        span: (*position).into(),
                    });
                }
                Statement::Loop {
                    kind,
                    body,
                    position,
                } => {
                    let saved_env = self.type_env.clone();
                    match kind {
                        LoopKind::Expression(expr) => {
                            let cond_or_count =
                                self.lower_expr(expr, *position, back_target, function, None)?;
                            self.scopes.push(HashMap::new());
                            let body_ir = self.lower_statements(body, back_target, function)?;
                            self.scopes.pop();
                            self.type_env = saved_env;
                            match cond_or_count.ty {
                                IrType::Int => out.push(IrStmt::LoopCount {
                                    count: cond_or_count,
                                    body: body_ir,
                                    span: (*position).into(),
                                }),
                                IrType::Bool => out.push(IrStmt::LoopWhile {
                                    condition: cond_or_count,
                                    body: body_ir,
                                    span: (*position).into(),
                                }),
                                _ => {
                                    return Err(IrError::new(
                                        *position,
                                        "loop header must be int or bool",
                                    ));
                                }
                            }
                        }
                        LoopKind::Each { collection, item } => {
                            let coll_ty =
                                self.infer_expr_type(collection, *position, back_target, function)?;
                            let coll_ir = self.lower_expr(
                                collection,
                                *position,
                                back_target,
                                function,
                                None,
                            )?;
                            let item_ty = match coll_ty {
                                Type::List(inner)
                                | Type::Set(inner)
                                | Type::PriorityQueue(inner) => *inner,
                                _ => {
                                    return Err(IrError::new(
                                        *position,
                                        "collection loop requires list, set, or priority queue",
                                    ));
                                }
                            };
                            let item_ir_ty = convert_type(
                                &item_ty,
                                self.struct_ids,
                                self.enum_ids,
                                (*position).into(),
                            )?;
                            self.scopes.push(HashMap::new());
                            let item_sym = self.declare_local(item, item_ir_ty, false, false);
                            self.type_env.insert(
                                item.clone(),
                                Binding {
                                    ty: item_ty,
                                    mutable: false,
                                },
                            );
                            let body_ir = self.lower_statements(body, back_target, function)?;
                            self.scopes.pop();
                            self.type_env = saved_env;
                            out.push(IrStmt::LoopEach {
                                collection: coll_ir,
                                item: item_sym,
                                body: body_ir,
                                span: (*position).into(),
                            });
                        }
                    }
                }
                Statement::Match {
                    target,
                    arms,
                    position,
                } => {
                    let span = (*position).into();
                    let target_ir =
                        self.lower_expr(target, *position, back_target, function, None)?;
                    let IrType::Enum(enum_id) = target_ir.ty else {
                        return Err(IrError::new(
                            span,
                            "match target must lower to an enum type",
                        ));
                    };
                    let target_local =
                        self.declare_local("$match_target", IrType::Enum(enum_id), false, false);
                    let mut ir_arms = Vec::with_capacity(arms.len());
                    for arm in arms {
                        let arm_span: Span = arm.position.into();
                        let saved_env = self.type_env.clone();
                        self.scopes.push(HashMap::new());
                        let (variant_idx, bindings) = match &arm.variant {
                            None => (None, Vec::new()),
                            Some(variant_name) => {
                                let vidx = self.enums[enum_id.0]
                                    .variants
                                    .iter()
                                    .position(|v| v.name == *variant_name)
                                    .ok_or_else(|| {
                                        IrError::new(
                                            arm_span,
                                            format!("unknown variant `{variant_name}`"),
                                        )
                                    })?;
                                let variant_fields =
                                    self.enums[enum_id.0].variants[vidx].fields.clone();
                                let mut bsyms = Vec::with_capacity(arm.bindings.len());
                                for (bname, f) in arm.bindings.iter().zip(&variant_fields) {
                                    let sym = self.declare_local(bname, f.ty.clone(), false, false);
                                    self.scopes
                                        .last_mut()
                                        .expect("arm scope")
                                        .insert(bname.clone(), sym);
                                    let checker_ty = self
                                        .checker
                                        .enums
                                        .get(self.enums[enum_id.0].name.as_str())
                                        .and_then(|e| e.variants.get(vidx))
                                        .and_then(|v| v.fields.iter().find(|df| df.name == f.name))
                                        .and_then(|df| Type::from_ref(&df.ty).ok())
                                        .unwrap_or(Type::Unknown);
                                    self.type_env.insert(
                                        bname.clone(),
                                        Binding {
                                            ty: checker_ty,
                                            mutable: false,
                                        },
                                    );
                                    bsyms.push(sym);
                                }
                                (Some(vidx), bsyms)
                            }
                        };
                        let body = self.lower_statements(&arm.body, back_target, function)?;
                        self.scopes.pop();
                        self.type_env = saved_env;
                        ir_arms.push(IrMatchArm {
                            variant_idx,
                            bindings,
                            body,
                            span: arm_span,
                        });
                    }
                    out.push(IrStmt::Match {
                        target: target_ir,
                        target_local,
                        enum_id,
                        arms: ir_arms,
                        span,
                    });
                }
                Statement::Stop { position } => out.push(IrStmt::Stop {
                    span: (*position).into(),
                }),
                Statement::Next { position } => out.push(IrStmt::Next {
                    span: (*position).into(),
                }),
            }
        }
        Ok(out)
    }

    fn lower_expression_statement(
        &mut self,
        expression: &Expression,
        position: Position,
        back_target: Option<&Type>,
        function: &FunctionDecl,
        out: &mut Vec<IrStmt>,
    ) -> Result<(), IrError> {
        let span: Span = position.into();
        if let Expression::Pipeline { input, stages } = expression {
            // Check simple statement-level pipeline endings (Bind, Return, LoopEach)
            if let Some(last) = stages.last() {
                match last {
                    PipelineStage::Bind { name, mutable } => {
                        let prefix_expr = if stages.len() == 1 {
                            input.as_ref().clone()
                        } else {
                            Expression::Pipeline {
                                input: input.clone(),
                                stages: stages[..stages.len() - 1].to_vec(),
                            }
                        };
                        let value_ty =
                            self.infer_expr_type(&prefix_expr, position, back_target, function)?;
                        let value_ir =
                            self.lower_expr(&prefix_expr, position, back_target, function, None)?;
                        let ir_ty = convert_type(&value_ty, self.struct_ids, self.enum_ids, span)?;
                        if let Some(existing) = self.type_env.get(name)
                            && !*mutable
                            && existing.mutable
                            && self.lookup_local(name, span).is_ok()
                        {
                            let sym = self.lookup_local(name, span)?;
                            out.push(IrStmt::Assign {
                                local: sym,
                                value: value_ir,
                                span,
                            });
                            return Ok(());
                        }
                        if let Some(existing) = self.type_env.get(name)
                            && *mutable
                            && existing.mutable
                            && self.lookup_local(name, span).is_ok()
                        {
                            let sym = self.lookup_local(name, span)?;
                            out.push(IrStmt::Assign {
                                local: sym,
                                value: value_ir,
                                span,
                            });
                            return Ok(());
                        }
                        let sym = self.declare_local(name, ir_ty, *mutable, false);
                        self.type_env.insert(
                            name.clone(),
                            Binding {
                                ty: value_ty,
                                mutable: *mutable,
                            },
                        );
                        out.push(IrStmt::Bind {
                            local: sym,
                            mutable: *mutable,
                            value: value_ir,
                            span,
                        });
                        return Ok(());
                    }
                    PipelineStage::Return => {
                        let prefix_expr = if stages.len() == 1 {
                            input.as_ref().clone()
                        } else {
                            Expression::Pipeline {
                                input: input.clone(),
                                stages: stages[..stages.len() - 1].to_vec(),
                            }
                        };
                        let value_ir =
                            self.lower_expr(&prefix_expr, position, back_target, function, None)?;
                        let ret_val = if value_ir.ty == IrType::Unit {
                            out.push(IrStmt::Expr(value_ir));
                            None
                        } else {
                            Some(value_ir)
                        };
                        out.push(IrStmt::Return {
                            value: ret_val,
                            span,
                        });
                        return Ok(());
                    }
                    _ => {}
                }
            }
        }
        let expr_ir = self.lower_expr(expression, position, back_target, function, None)?;
        out.push(IrStmt::Expr(expr_ir));
        Ok(())
    }

    fn lower_expr(
        &mut self,
        expression: &Expression,
        position: Position,
        back_target: Option<&Type>,
        function: &FunctionDecl,
        expected: Option<&Type>,
    ) -> Result<IrExpr, IrError> {
        let span: Span = position.into();
        match expression {
            Expression::Integer(value) => Ok(IrExpr {
                ty: IrType::Int,
                span,
                kind: IrExprKind::Int(*value),
            }),
            Expression::Float(value) => Ok(IrExpr {
                ty: IrType::Float,
                span,
                kind: IrExprKind::Float(*value),
            }),
            Expression::Boolean(value) => Ok(IrExpr {
                ty: IrType::Bool,
                span,
                kind: IrExprKind::Bool(*value),
            }),
            Expression::String(literal) => Ok(self.lower_string(literal, span)?),
            Expression::Name(name) => {
                if let Ok(sym) = self.lookup_local(name, span) {
                    let ty = self.locals[sym.0].ty.clone();
                    Ok(IrExpr {
                        ty,
                        span,
                        kind: IrExprKind::Local(sym),
                    })
                } else {
                    // Zero-arg call target? Checker handles this in Call; if reached here, error cleanly.
                    Err(IrError::new(span, format!("unresolved variable `{name}`")))
                }
            }
            Expression::Field { target, name } => {
                if let Expression::Name(enum_name) = target.as_ref()
                    && let Some(eid) = self.enum_ids.get(enum_name).copied()
                {
                    let variant_idx = self.enums[eid.0]
                        .variants
                        .iter()
                        .position(|v| v.name == *name)
                        .ok_or_else(|| {
                            IrError::new(
                                span,
                                format!("enum `#{enum_name}` has no variant `{name}`"),
                            )
                        })?;
                    return Ok(IrExpr {
                        ty: IrType::Enum(eid),
                        span,
                        kind: IrExprKind::Call {
                            target: IrCallTarget::EnumCtor {
                                enum_id: eid,
                                variant_idx,
                            },
                            arguments: Vec::new(),
                        },
                    });
                }
                let target_ty = self.infer_expr_type(target, position, back_target, function)?;
                let target_ir = self.lower_expr(target, position, back_target, function, None)?;
                let IrType::Struct(sid) = target_ir.ty else {
                    return Err(IrError::new(
                        span,
                        format!("cannot access field `{name}` on non-struct"),
                    ));
                };
                let fid = self.structs[sid.0]
                    .fields
                    .iter()
                    .position(|f| f.name == *name)
                    .map(FieldId)
                    .ok_or_else(|| {
                        IrError::new(
                            span,
                            format!(
                                "struct `#{}` has no field `{name}`",
                                self.structs[sid.0].name
                            ),
                        )
                    })?;
                let field_ty = self
                    .checker
                    .field_type(&target_ty, name, position)
                    .map_err(|error| IrError::new(error.position, error.message))?;
                let field_ir_ty = convert_type(&field_ty, self.struct_ids, self.enum_ids, span)?;
                Ok(IrExpr {
                    ty: field_ir_ty,
                    span,
                    kind: IrExprKind::Field {
                        target: Box::new(target_ir),
                        struct_id: sid,
                        field_id: fid,
                    },
                })
            }
            Expression::List(items) => {
                let mut item_ir_list = Vec::with_capacity(items.len());
                let hint_item = match expected {
                    Some(Type::List(inner)) => Some(inner.as_ref()),
                    _ => None,
                };
                for item in items {
                    item_ir_list.push(self.lower_expr(
                        item,
                        position,
                        back_target,
                        function,
                        hint_item,
                    )?);
                }
                let list_ty = self.infer_expr_type(expression, position, back_target, function)?;
                let concrete_ty = if matches!(list_ty, Type::List(ref inner) if **inner == Type::Unknown)
                {
                    if let Some(hint) = expected {
                        hint.clone()
                    } else {
                        list_ty
                    }
                } else {
                    list_ty
                };
                let ir_ty = convert_type(&concrete_ty, self.struct_ids, self.enum_ids, span)?;
                Ok(IrExpr {
                    ty: ir_ty,
                    span,
                    kind: IrExprKind::List(item_ir_list),
                })
            }
            Expression::Map(entries) => {
                let mut map_ir = Vec::with_capacity(entries.len());
                let hint_val = match expected {
                    Some(Type::Map(inner)) => Some(inner.as_ref()),
                    _ => None,
                };
                for (key, value) in entries {
                    let val_ir =
                        self.lower_expr(value, position, back_target, function, hint_val)?;
                    map_ir.push((key.clone(), val_ir));
                }
                let map_ty = self.infer_expr_type(expression, position, back_target, function)?;
                let concrete_ty = if matches!(map_ty, Type::Map(ref inner) if **inner == Type::Unknown)
                {
                    if let Some(hint) = expected {
                        hint.clone()
                    } else {
                        map_ty
                    }
                } else {
                    map_ty
                };
                let ir_ty = convert_type(&concrete_ty, self.struct_ids, self.enum_ids, span)?;
                Ok(IrExpr {
                    ty: ir_ty,
                    span,
                    kind: IrExprKind::Map(map_ir),
                })
            }
            Expression::Unary { operator, operand } => {
                let op_ir = self.lower_expr(operand, position, back_target, function, None)?;
                let ty = op_ir.ty.clone();
                Ok(IrExpr {
                    ty,
                    span,
                    kind: IrExprKind::Unary {
                        operator: *operator,
                        operand: Box::new(op_ir),
                    },
                })
            }
            Expression::Binary {
                left,
                operator,
                right,
            } => {
                let lty = self.infer_expr_type(left, position, back_target, function)?;
                let rty = self.infer_expr_type(right, position, back_target, function)?;
                let result_ty = self
                    .checker
                    .check_binary(*operator, &lty, &rty, position, false)
                    .map_err(|error| IrError::new(error.position, error.message))?;
                let left_ir = self.lower_expr(left, position, back_target, function, Some(&rty))?;
                let right_ir =
                    self.lower_expr(right, position, back_target, function, Some(&lty))?;
                let result_ir_ty = convert_type(&result_ty, self.struct_ids, self.enum_ids, span)?;
                Ok(IrExpr {
                    ty: result_ir_ty,
                    span,
                    kind: IrExprKind::Binary {
                        left: Box::new(left_ir),
                        operator: *operator,
                        right: Box::new(right_ir),
                    },
                })
            }
            Expression::Call { callee, arguments } => {
                let result_ty =
                    self.infer_expr_type(expression, position, back_target, function)?;
                let result_ir_ty = convert_type(&result_ty, self.struct_ids, self.enum_ids, span)?;
                let target = self.resolve_target(callee, span)?;
                let mut args_ir = Vec::with_capacity(arguments.len());
                for arg in arguments {
                    args_ir.push(self.lower_expr(arg, position, back_target, function, None)?);
                }
                Ok(IrExpr {
                    ty: result_ir_ty,
                    span,
                    kind: IrExprKind::Call {
                        target,
                        arguments: args_ir,
                    },
                })
            }
            Expression::Pipeline { input, stages } => {
                let mut current_ty =
                    self.infer_expr_type(input, position, back_target, function)?;
                let mut current = self.lower_expr(input, position, back_target, function, None)?;
                for stage in stages {
                    match stage {
                        PipelineStage::Call { callee, arguments } => {
                            let target = self.resolve_target(callee, span)?;
                            let mut args_ir = Vec::with_capacity(arguments.len() + 1);
                            args_ir.push(current);
                            let mut arg_types = vec![current_ty.clone()];
                            for arg in arguments {
                                let aty =
                                    self.infer_expr_type(arg, position, back_target, function)?;
                                let air =
                                    self.lower_expr(arg, position, back_target, function, None)?;
                                arg_types.push(aty);
                                args_ir.push(air);
                            }
                            let next_ty = match &target {
                                IrCallTarget::User(fid) => {
                                    let fname = &self.function_name(*fid);
                                    self.checker.functions[fname.as_str()].return_type.clone()
                                }
                                IrCallTarget::StructCtor(sid) => {
                                    Type::Struct(self.structs[sid.0].name.clone())
                                }
                                IrCallTarget::EnumCtor { enum_id, .. } => {
                                    Type::Struct(self.enums[enum_id.0].name.clone())
                                }
                                IrCallTarget::Std { module, member } => self
                                    .checker
                                    .standard_call(module, member, &arg_types, position, false)
                                    .map_err(|error| IrError::new(error.position, error.message))?,
                            };
                            let next_ir_ty =
                                convert_type(&next_ty, self.struct_ids, self.enum_ids, span)?;
                            current_ty = next_ty;
                            current = IrExpr {
                                ty: next_ir_ty,
                                span,
                                kind: IrExprKind::Call {
                                    target,
                                    arguments: args_ir,
                                },
                            };
                        }
                        PipelineStage::Fallback(fallback_expr) => {
                            let (ok_ty, _) = unwrap_wrapper(&current_ty, span)?;
                            let fb_hint = if ok_ty == Type::Unknown {
                                None
                            } else {
                                Some(&ok_ty)
                            };
                            let fb_ir = self.lower_expr(
                                fallback_expr,
                                position,
                                back_target,
                                function,
                                fb_hint,
                            )?;
                            let (resolved_ok_ty, ok_ir_ty) = if ok_ty == Type::Unknown {
                                let fb_ty = self.infer_expr_type(
                                    fallback_expr,
                                    position,
                                    back_target,
                                    function,
                                )?;
                                (fb_ty, fb_ir.ty.clone())
                            } else {
                                let ir_ty =
                                    convert_type(&ok_ty, self.struct_ids, self.enum_ids, span)?;
                                (ok_ty, ir_ty)
                            };
                            current_ty = resolved_ok_ty;
                            current = IrExpr {
                                ty: ok_ir_ty,
                                span,
                                kind: IrExprKind::Fallback {
                                    value: Box::new(current),
                                    fallback: Box::new(fb_ir),
                                },
                            };
                        }
                        PipelineStage::FallbackCall { callee, arguments } => {
                            let (ok_ty, _) = unwrap_wrapper(&current_ty, span)?;
                            let target = self.resolve_target(callee, span)?;
                            let mut args_ir = Vec::with_capacity(arguments.len());
                            for arg in arguments {
                                args_ir.push(self.lower_expr(
                                    arg,
                                    position,
                                    back_target,
                                    function,
                                    None,
                                )?);
                            }
                            let ok_ir_ty =
                                convert_type(&ok_ty, self.struct_ids, self.enum_ids, span)?;
                            current_ty = ok_ty;
                            current = IrExpr {
                                ty: ok_ir_ty,
                                span,
                                kind: IrExprKind::FallbackCall {
                                    value: Box::new(current),
                                    target,
                                    arguments: args_ir,
                                },
                            };
                        }
                        PipelineStage::OptionResultCall {
                            operation,
                            callee,
                            arguments,
                        } => {
                            let target = self.resolve_target(callee, span)?;
                            let mut args_ir = Vec::with_capacity(arguments.len());
                            let mut arg_types = Vec::with_capacity(arguments.len() + 1);
                            let payload_ty = match (&current_ty, operation) {
                                (Type::List(inner), OptionResultOperation::Map) => *inner.clone(),
                                (Type::Option(inner), OptionResultOperation::Map) => *inner.clone(),
                                (Type::Result(ok, _), OptionResultOperation::Map) => *ok.clone(),
                                (Type::Result(_, err), OptionResultOperation::MapError) => {
                                    *err.clone()
                                }
                                (Type::Option(inner), OptionResultOperation::AndThen) => {
                                    *inner.clone()
                                }
                                (Type::Result(ok, _), OptionResultOperation::AndThen) => {
                                    *ok.clone()
                                }
                                _ => {
                                    return Err(IrError::new(
                                        span,
                                        "invalid Option/Result/list callback target",
                                    ));
                                }
                            };
                            arg_types.push(payload_ty);
                            for arg in arguments {
                                arg_types.push(self.infer_expr_type(
                                    arg,
                                    position,
                                    back_target,
                                    function,
                                )?);
                                args_ir.push(self.lower_expr(
                                    arg,
                                    position,
                                    back_target,
                                    function,
                                    None,
                                )?);
                            }
                            let cb_ret =
                                self.callback_return_type(&target, &arg_types, position, span)?;
                            let next_ty = match (&current_ty, operation) {
                                (Type::List(_), OptionResultOperation::Map) => {
                                    Type::List(Box::new(cb_ret))
                                }
                                (Type::Option(_), OptionResultOperation::Map) => {
                                    Type::Option(Box::new(cb_ret))
                                }
                                (Type::Result(_, err), OptionResultOperation::Map) => {
                                    Type::Result(Box::new(cb_ret), err.clone())
                                }
                                (Type::Result(ok, _), OptionResultOperation::MapError) => {
                                    Type::Result(ok.clone(), Box::new(cb_ret))
                                }
                                (_, OptionResultOperation::AndThen) => cb_ret,
                                _ => unreachable!(),
                            };
                            let next_ir_ty =
                                convert_type(&next_ty, self.struct_ids, self.enum_ids, span)?;
                            current_ty = next_ty;
                            current = IrExpr {
                                ty: next_ir_ty,
                                span,
                                kind: IrExprKind::OptionResultCall {
                                    operation: *operation,
                                    value: Box::new(current),
                                    target,
                                    arguments: args_ir,
                                },
                            };
                        }
                        PipelineStage::FilterCall { callee, arguments } => {
                            let target = self.resolve_target(callee, span)?;
                            let mut args_ir = Vec::with_capacity(arguments.len());
                            for arg in arguments {
                                args_ir.push(self.lower_expr(
                                    arg,
                                    position,
                                    back_target,
                                    function,
                                    None,
                                )?);
                            }
                            current = IrExpr {
                                ty: current.ty.clone(),
                                span,
                                kind: IrExprKind::FilterCall {
                                    value: Box::new(current),
                                    target,
                                    arguments: args_ir,
                                },
                            };
                        }
                        PipelineStage::FilterMapCall { callee, arguments } => {
                            let Type::List(ref elem_ty) = current_ty else {
                                return Err(IrError::new(span, "filter_map requires a list"));
                            };
                            let target = self.resolve_target(callee, span)?;
                            let mut arg_types = vec![(**elem_ty).clone()];
                            let mut args_ir = Vec::with_capacity(arguments.len());
                            for arg in arguments {
                                arg_types.push(self.infer_expr_type(
                                    arg,
                                    position,
                                    back_target,
                                    function,
                                )?);
                                args_ir.push(self.lower_expr(
                                    arg,
                                    position,
                                    back_target,
                                    function,
                                    None,
                                )?);
                            }
                            let cb_ret =
                                self.callback_return_type(&target, &arg_types, position, span)?;
                            let Type::Option(out_elem) = cb_ret else {
                                return Err(IrError::new(
                                    span,
                                    "filter_map callback must return Option<T>",
                                ));
                            };
                            let next_ty = Type::List(out_elem);
                            let next_ir_ty =
                                convert_type(&next_ty, self.struct_ids, self.enum_ids, span)?;
                            current_ty = next_ty;
                            current = IrExpr {
                                ty: next_ir_ty,
                                span,
                                kind: IrExprKind::FilterMapCall {
                                    value: Box::new(current),
                                    target,
                                    arguments: args_ir,
                                },
                            };
                        }
                        PipelineStage::ForEachCall { callee, arguments } => {
                            let target = self.resolve_target(callee, span)?;
                            let mut args_ir = Vec::with_capacity(arguments.len());
                            for arg in arguments {
                                args_ir.push(self.lower_expr(
                                    arg,
                                    position,
                                    back_target,
                                    function,
                                    None,
                                )?);
                            }
                            current_ty = Type::Unit;
                            current = IrExpr {
                                ty: IrType::Unit,
                                span,
                                kind: IrExprKind::ForEachCall {
                                    value: Box::new(current),
                                    target,
                                    arguments: args_ir,
                                },
                            };
                        }
                        PipelineStage::FoldCall {
                            callee,
                            initial,
                            arguments,
                        } => {
                            let target = self.resolve_target(callee, span)?;
                            let init_ty =
                                self.infer_expr_type(initial, position, back_target, function)?;
                            let init_ir =
                                self.lower_expr(initial, position, back_target, function, None)?;
                            let mut args_ir = Vec::with_capacity(arguments.len());
                            for arg in arguments {
                                args_ir.push(self.lower_expr(
                                    arg,
                                    position,
                                    back_target,
                                    function,
                                    None,
                                )?);
                            }
                            let init_ir_ty = init_ir.ty.clone();
                            current_ty = init_ty;
                            current = IrExpr {
                                ty: init_ir_ty,
                                span,
                                kind: IrExprKind::FoldCall {
                                    value: Box::new(current),
                                    target,
                                    initial: Box::new(init_ir),
                                    arguments: args_ir,
                                },
                            };
                        }
                        PipelineStage::Propagate => {
                            let (ok_ty, _) = unwrap_wrapper(&current_ty, span)?;
                            let ok_ir_ty =
                                convert_type(&ok_ty, self.struct_ids, self.enum_ids, span)?;
                            current_ty = ok_ty;
                            current = IrExpr {
                                ty: ok_ir_ty,
                                span,
                                kind: IrExprKind::Propagate {
                                    value: Box::new(current),
                                },
                            };
                        }
                        PipelineStage::Fail { error_name, body } => {
                            let (ok_ty, err_opt) = unwrap_wrapper(&current_ty, span)?;
                            let err_ty = err_opt.ok_or_else(|| {
                                IrError::new(span, "`fail` handler requires Result")
                            })?;
                            let err_ir_ty =
                                convert_type(&err_ty, self.struct_ids, self.enum_ids, span)?;
                            let saved_env = self.type_env.clone();
                            self.scopes.push(HashMap::new());
                            let err_sym = self.declare_local(error_name, err_ir_ty, false, false);
                            self.type_env.insert(
                                error_name.clone(),
                                Binding {
                                    ty: err_ty,
                                    mutable: false,
                                },
                            );
                            let body_ir = self.lower_statements(body, back_target, function)?;
                            self.scopes.pop();
                            self.type_env = saved_env;
                            let ok_ir_ty =
                                convert_type(&ok_ty, self.struct_ids, self.enum_ids, span)?;
                            current_ty = ok_ty;
                            current = IrExpr {
                                ty: ok_ir_ty,
                                span,
                                kind: IrExprKind::Fail {
                                    value: Box::new(current),
                                    error_local: err_sym,
                                    body: body_ir,
                                },
                            };
                        }
                        PipelineStage::Bind { .. }
                        | PipelineStage::Return
                        | PipelineStage::LoopEach(_) => {
                            return Err(IrError::new(
                                span,
                                "statement-only pipeline stage cannot appear in expression position",
                            ));
                        }
                    }
                }
                Ok(current)
            }
        }
    }

    fn lower_string(&self, literal: &StringLiteral, span: Span) -> Result<IrExpr, IrError> {
        if let Some(static_text) = literal.static_value() {
            return Ok(IrExpr {
                ty: IrType::String,
                span,
                kind: IrExprKind::String(static_text.to_owned()),
            });
        }
        let mut parts = Vec::with_capacity(literal.parts.len());
        for part in &literal.parts {
            match part {
                StringPart::Text(text) => parts.push(IrStringPart::Text(text.clone())),
                StringPart::Interpolation(name) => {
                    let sym = self.lookup_local(name, span)?;
                    parts.push(IrStringPart::Local(sym));
                }
            }
        }
        Ok(IrExpr {
            ty: IrType::String,
            span,
            kind: IrExprKind::FormatString(parts),
        })
    }

    fn function_name(&self, id: FunctionId) -> String {
        self.function_ids
            .iter()
            .find_map(|(name, fid)| if *fid == id { Some(name.clone()) } else { None })
            .expect("FunctionId must exist")
    }

    fn callback_return_type(
        &self,
        target: &IrCallTarget,
        arg_types: &[Type],
        position: Position,
        span: Span,
    ) -> Result<Type, IrError> {
        match target {
            IrCallTarget::User(fid) => {
                let fname = self.function_name(*fid);
                Ok(self.checker.functions[fname.as_str()].return_type.clone())
            }
            IrCallTarget::StructCtor(sid) => Ok(Type::Struct(self.structs[sid.0].name.clone())),
            IrCallTarget::EnumCtor { enum_id, .. } => {
                Ok(Type::Struct(self.enums[enum_id.0].name.clone()))
            }
            IrCallTarget::Std { module, member } => self
                .checker
                .standard_call(module, member, arg_types, position, false)
                .map_err(|error| IrError::new(span, error.message)),
        }
    }
}

fn unwrap_wrapper(ty: &Type, span: Span) -> Result<(Type, Option<Type>), IrError> {
    match ty {
        Type::Option(inner) => Ok((*inner.clone(), None)),
        Type::Result(ok, err) => Ok((*ok.clone(), Some(*err.clone()))),
        _ => Err(IrError::new(
            span,
            format!("expected Option or Result, found {}", ty_label(ty)),
        )),
    }
}

fn ty_label(ty: &Type) -> String {
    match ty {
        Type::Unknown => "unknown".to_owned(),
        Type::Int => "int".to_owned(),
        Type::Float => "float".to_owned(),
        Type::Bool => "bool".to_owned(),
        Type::String => "string".to_owned(),
        Type::Unit => "unit".to_owned(),
        Type::List(_) => "list".to_owned(),
        Type::Set(_) => "Set".to_owned(),
        Type::PriorityQueue(_) => "PriorityQueue".to_owned(),
        Type::Map(_) => "map".to_owned(),
        Type::Option(_) => "Option".to_owned(),
        Type::Result(_, _) => "Result".to_owned(),
        Type::Struct(name) => format!("#{name}"),
    }
}

/// Validates every structural, symbol, type, and control-flow invariant of an `IrModule`.
/// Production backends MUST reject any IR that fails `verify`.
pub fn verify(module: &IrModule) -> Result<(), IrError> {
    let default_span = Span {
        source_id: 0,
        line: 1,
        column: 1,
    };
    if module.functions.is_empty() {
        return Err(IrError::new(default_span, "IR module has no functions"));
    }
    let Some(entry_fn) = module.functions.get(module.entry.0) else {
        return Err(IrError::new(
            default_span,
            format!("IR entry FunctionId {} out of bounds", module.entry.0),
        ));
    };
    if entry_fn.name != "main" {
        return Err(IrError::new(
            entry_fn.span,
            format!(
                "IR entry function must be `main`, found `{}`",
                entry_fn.name
            ),
        ));
    }
    if !entry_fn.parameters.is_empty() {
        return Err(IrError::new(
            entry_fn.span,
            "IR `@main` function must take zero parameters",
        ));
    }
    if entry_fn.return_type != IrType::Unit {
        return Err(IrError::new(
            entry_fn.span,
            "IR `@main` function must return unit",
        ));
    }

    // Validate struct IDs and field types
    for (index, decl) in module.structs.iter().enumerate() {
        if decl.id.0 != index {
            return Err(IrError::new(
                default_span,
                format!("IR struct `{}` ID mismatch", decl.name),
            ));
        }
        for field in &decl.fields {
            verify_type(&field.ty, module, default_span)?;
        }
    }

    // Validate enum IDs and variant field types
    for (index, decl) in module.enums.iter().enumerate() {
        if decl.id.0 != index {
            return Err(IrError::new(
                default_span,
                format!("IR enum `{}` ID mismatch", decl.name),
            ));
        }
        for (vidx, variant) in decl.variants.iter().enumerate() {
            if variant.tag != vidx {
                return Err(IrError::new(
                    default_span,
                    format!("IR enum `{}.{}` tag mismatch", decl.name, variant.name),
                ));
            }
            for field in &variant.fields {
                verify_type(&field.ty, module, default_span)?;
            }
        }
    }

    // Validate every function
    for (index, function) in module.functions.iter().enumerate() {
        if function.id.0 != index {
            return Err(IrError::new(
                function.span,
                format!("IR function `{}` ID mismatch", function.name),
            ));
        }
        verify_type(&function.return_type, module, function.span)?;
        for (lidx, local) in function.locals.iter().enumerate() {
            if local.id.0 != lidx {
                return Err(IrError::new(
                    function.span,
                    format!("IR local `{}` ID mismatch", local.name),
                ));
            }
            verify_type(&local.ty, module, function.span)?;
        }
        for param in &function.parameters {
            if param.0 >= function.locals.len() {
                return Err(IrError::new(
                    function.span,
                    format!("IR parameter SymbolId {} out of bounds", param.0),
                ));
            }
        }
        verify_statements(&function.body, function, module, 0, &function.return_type)?;
    }
    Ok(())
}

fn verify_type(ty: &IrType, module: &IrModule, span: Span) -> Result<(), IrError> {
    verify_type_inner(ty, module, span, false)
}

fn verify_type_inner(
    ty: &IrType,
    module: &IrModule,
    span: Span,
    allow_uninhabited: bool,
) -> Result<(), IrError> {
    match ty {
        IrType::Int | IrType::Float | IrType::Bool | IrType::String | IrType::Unit => Ok(()),
        IrType::Uninhabited if allow_uninhabited => Ok(()),
        IrType::Uninhabited => Err(IrError::new(
            span,
            "IR Uninhabited type is only permitted nested inside container/wrapper types",
        )),
        IrType::List(inner)
        | IrType::Set(inner)
        | IrType::PriorityQueue(inner)
        | IrType::Map(inner)
        | IrType::Option(inner) => verify_type_inner(inner, module, span, true),
        IrType::Result(ok, err) => {
            verify_type_inner(ok, module, span, true)?;
            verify_type_inner(err, module, span, true)
        }
        IrType::Struct(sid) => {
            if sid.0 >= module.structs.len() {
                Err(IrError::new(
                    span,
                    format!("IR references out-of-bounds StructId {}", sid.0),
                ))
            } else {
                Ok(())
            }
        }
        IrType::Enum(eid) => {
            if eid.0 >= module.enums.len() {
                Err(IrError::new(
                    span,
                    format!("IR references out-of-bounds EnumId {}", eid.0),
                ))
            } else {
                Ok(())
            }
        }
    }
}

fn verify_statements(
    statements: &[IrStmt],
    function: &IrFunction,
    module: &IrModule,
    loop_depth: usize,
    expected_return: &IrType,
) -> Result<(), IrError> {
    for statement in statements {
        match statement {
            IrStmt::Expr(expr) => verify_expr(expr, function, module)?,
            IrStmt::Bind {
                local, value, span, ..
            } => {
                let loc = function.locals.get(local.0).ok_or_else(|| {
                    IrError::new(*span, format!("IR Bind SymbolId {} out of bounds", local.0))
                })?;
                verify_expr(value, function, module)?;
                if loc.ty != value.ty {
                    return Err(IrError::new(
                        *span,
                        format!(
                            "IR Bind type mismatch for `{}`: expected {}, found {}",
                            loc.name,
                            loc.ty.display_name(module),
                            value.ty.display_name(module)
                        ),
                    ));
                }
            }
            IrStmt::Assign { local, value, span } => {
                let loc = function.locals.get(local.0).ok_or_else(|| {
                    IrError::new(
                        *span,
                        format!("IR Assign SymbolId {} out of bounds", local.0),
                    )
                })?;
                if !loc.mutable {
                    return Err(IrError::new(
                        *span,
                        format!("IR cannot assign to immutable local `{}`", loc.name),
                    ));
                }
                verify_expr(value, function, module)?;
                if loc.ty != value.ty {
                    return Err(IrError::new(
                        *span,
                        format!(
                            "IR Assign type mismatch for `{}`: expected {}, found {}",
                            loc.name,
                            loc.ty.display_name(module),
                            value.ty.display_name(module)
                        ),
                    ));
                }
            }
            IrStmt::If {
                condition,
                yes,
                no,
                span,
            } => {
                verify_expr(condition, function, module)?;
                if condition.ty != IrType::Bool {
                    return Err(IrError::new(*span, "IR If condition must have type bool"));
                }
                verify_statements(yes, function, module, loop_depth, expected_return)?;
                verify_statements(no, function, module, loop_depth, expected_return)?;
            }
            IrStmt::LoopCount { count, body, span } => {
                verify_expr(count, function, module)?;
                if count.ty != IrType::Int {
                    return Err(IrError::new(*span, "IR LoopCount must have type int"));
                }
                verify_statements(body, function, module, loop_depth + 1, expected_return)?;
            }
            IrStmt::LoopWhile {
                condition,
                body,
                span,
            } => {
                verify_expr(condition, function, module)?;
                if condition.ty != IrType::Bool {
                    return Err(IrError::new(*span, "IR LoopWhile must have type bool"));
                }
                verify_statements(body, function, module, loop_depth + 1, expected_return)?;
            }
            IrStmt::LoopEach {
                collection,
                item,
                body,
                span,
            } => {
                verify_expr(collection, function, module)?;
                if item.0 >= function.locals.len() {
                    return Err(IrError::new(
                        *span,
                        format!("IR LoopEach item SymbolId {} out of bounds", item.0),
                    ));
                }
                if !matches!(
                    collection.ty,
                    IrType::List(_) | IrType::Set(_) | IrType::PriorityQueue(_)
                ) {
                    return Err(IrError::new(
                        *span,
                        "IR LoopEach requires list, Set, or PriorityQueue",
                    ));
                }
                verify_statements(body, function, module, loop_depth + 1, expected_return)?;
            }
            IrStmt::Match {
                target,
                target_local,
                enum_id,
                arms,
                span,
            } => {
                verify_expr(target, function, module)?;
                let Some(enum_decl) = module.enums.get(enum_id.0) else {
                    return Err(IrError::new(*span, "IR Match references invalid EnumId"));
                };
                if target.ty != IrType::Enum(*enum_id) {
                    return Err(IrError::new(*span, "IR Match target type mismatch"));
                }
                let Some(slot) = function.locals.get(target_local.0) else {
                    return Err(IrError::new(*span, "IR Match target_local out of bounds"));
                };
                if slot.ty != IrType::Enum(*enum_id) {
                    return Err(IrError::new(*span, "IR Match target_local type mismatch"));
                }
                let mut covered = HashSet::new();
                let mut saw_wildcard = false;
                for arm in arms {
                    match arm.variant_idx {
                        None => {
                            saw_wildcard = true;
                            if !arm.bindings.is_empty() {
                                return Err(IrError::new(
                                    arm.span,
                                    "IR wildcard match arm cannot bind payload locals",
                                ));
                            }
                        }
                        Some(vidx) => {
                            let Some(variant) = enum_decl.variants.get(vidx) else {
                                return Err(IrError::new(
                                    arm.span,
                                    "IR Match arm variant out of bounds",
                                ));
                            };
                            if arm.bindings.len() != variant.fields.len() {
                                return Err(IrError::new(
                                    arm.span,
                                    "IR Match arm binding count mismatch",
                                ));
                            }
                            for (bsym, field) in arm.bindings.iter().zip(&variant.fields) {
                                let Some(bloc) = function.locals.get(bsym.0) else {
                                    return Err(IrError::new(
                                        arm.span,
                                        "IR Match arm binding SymbolId out of bounds",
                                    ));
                                };
                                if bloc.ty != field.ty {
                                    return Err(IrError::new(
                                        arm.span,
                                        "IR Match arm binding type mismatch",
                                    ));
                                }
                            }
                            covered.insert(vidx);
                        }
                    }
                    verify_statements(&arm.body, function, module, loop_depth, expected_return)?;
                }
                if !saw_wildcard && covered.len() != enum_decl.variants.len() {
                    return Err(IrError::new(*span, "IR Match is non-exhaustive"));
                }
            }
            IrStmt::Stop { span } | IrStmt::Next { span } => {
                if loop_depth == 0 {
                    return Err(IrError::new(*span, "IR stop/next outside of loop"));
                }
            }
            IrStmt::Return { value, span } => match value {
                None => {
                    if *expected_return != IrType::Unit {
                        return Err(IrError::new(
                            *span,
                            format!("IR empty return in non-unit context of `{}`", function.name),
                        ));
                    }
                }
                Some(expr) => {
                    verify_expr(expr, function, module)?;
                    if expr.ty != *expected_return {
                        return Err(IrError::new(
                            *span,
                            format!(
                                "IR return type mismatch in `{}`: expected {}, found {}",
                                function.name,
                                expected_return.display_name(module),
                                expr.ty.display_name(module)
                            ),
                        ));
                    }
                }
            },
        }
    }
    Ok(())
}

fn verify_target(target: &IrCallTarget, module: &IrModule, span: Span) -> Result<(), IrError> {
    match target {
        IrCallTarget::User(fid) => {
            if fid.0 >= module.functions.len() {
                Err(IrError::new(
                    span,
                    format!("IR Call targets out-of-bounds FunctionId {}", fid.0),
                ))
            } else {
                Ok(())
            }
        }
        IrCallTarget::StructCtor(sid) => {
            if sid.0 >= module.structs.len() {
                Err(IrError::new(
                    span,
                    format!("IR StructCtor targets out-of-bounds StructId {}", sid.0),
                ))
            } else {
                Ok(())
            }
        }
        IrCallTarget::EnumCtor {
            enum_id,
            variant_idx,
        } => {
            let Some(decl) = module.enums.get(enum_id.0) else {
                return Err(IrError::new(
                    span,
                    format!("IR EnumCtor targets out-of-bounds EnumId {}", enum_id.0),
                ));
            };
            if *variant_idx >= decl.variants.len() {
                return Err(IrError::new(
                    span,
                    format!(
                        "IR EnumCtor variant {variant_idx} out of bounds on `#{}`",
                        decl.name
                    ),
                ));
            }
            Ok(())
        }
        IrCallTarget::Std { module: m, member } => {
            if m.is_empty() || member.is_empty() {
                Err(IrError::new(span, "IR stdlib call target cannot be empty"))
            } else {
                Ok(())
            }
        }
    }
}

fn verify_expr(expr: &IrExpr, function: &IrFunction, module: &IrModule) -> Result<(), IrError> {
    verify_type(&expr.ty, module, expr.span)?;
    match &expr.kind {
        IrExprKind::Unit
        | IrExprKind::Int(_)
        | IrExprKind::Float(_)
        | IrExprKind::Bool(_)
        | IrExprKind::String(_) => Ok(()),
        IrExprKind::FormatString(parts) => {
            for part in parts {
                if let IrStringPart::Local(sym) = part
                    && sym.0 >= function.locals.len()
                {
                    return Err(IrError::new(
                        expr.span,
                        format!("IR FormatString SymbolId {} out of bounds", sym.0),
                    ));
                }
            }
            Ok(())
        }
        IrExprKind::Local(sym) => {
            let loc = function.locals.get(sym.0).ok_or_else(|| {
                IrError::new(
                    expr.span,
                    format!("IR Local SymbolId {} out of bounds", sym.0),
                )
            })?;
            if loc.ty != expr.ty {
                return Err(IrError::new(
                    expr.span,
                    format!("IR Local `{}` type mismatch", loc.name),
                ));
            }
            Ok(())
        }
        IrExprKind::List(items) => {
            for item in items {
                verify_expr(item, function, module)?;
            }
            Ok(())
        }
        IrExprKind::Map(entries) => {
            for (_, val) in entries {
                verify_expr(val, function, module)?;
            }
            Ok(())
        }
        IrExprKind::Field {
            target,
            struct_id,
            field_id,
        } => {
            verify_expr(target, function, module)?;
            let decl = module
                .structs
                .get(struct_id.0)
                .ok_or_else(|| IrError::new(expr.span, "IR Field references invalid StructId"))?;
            if field_id.0 >= decl.fields.len() {
                return Err(IrError::new(
                    expr.span,
                    format!(
                        "IR FieldId {} out of bounds on `#{}`",
                        field_id.0, decl.name
                    ),
                ));
            }
            Ok(())
        }
        IrExprKind::Unary { operand, .. } => verify_expr(operand, function, module),
        IrExprKind::Binary { left, right, .. } => {
            verify_expr(left, function, module)?;
            verify_expr(right, function, module)
        }
        IrExprKind::Call { target, arguments } => {
            verify_target(target, module, expr.span)?;
            for arg in arguments {
                verify_expr(arg, function, module)?;
            }
            Ok(())
        }
        IrExprKind::Fallback { value, fallback } => {
            verify_expr(value, function, module)?;
            verify_expr(fallback, function, module)
        }
        IrExprKind::FallbackCall {
            value,
            target,
            arguments,
        }
        | IrExprKind::OptionResultCall {
            value,
            target,
            arguments,
            ..
        }
        | IrExprKind::FilterCall {
            value,
            target,
            arguments,
        }
        | IrExprKind::FilterMapCall {
            value,
            target,
            arguments,
        }
        | IrExprKind::ForEachCall {
            value,
            target,
            arguments,
        } => {
            verify_expr(value, function, module)?;
            verify_target(target, module, expr.span)?;
            for arg in arguments {
                verify_expr(arg, function, module)?;
            }
            Ok(())
        }
        IrExprKind::FoldCall {
            value,
            target,
            initial,
            arguments,
        } => {
            verify_expr(value, function, module)?;
            verify_target(target, module, expr.span)?;
            verify_expr(initial, function, module)?;
            for arg in arguments {
                verify_expr(arg, function, module)?;
            }
            Ok(())
        }
        IrExprKind::Propagate { value } => {
            verify_expr(value, function, module)?;
            if function.id == module.entry {
                return Err(IrError::new(
                    expr.span,
                    "IR propagate cannot appear inside `@main`",
                ));
            }
            Ok(())
        }
        IrExprKind::Fail {
            value,
            error_local,
            body,
        } => {
            verify_expr(value, function, module)?;
            if error_local.0 >= function.locals.len() {
                return Err(IrError::new(
                    expr.span,
                    "IR Fail error_local SymbolId out of bounds",
                ));
            }
            verify_statements(body, function, module, 0, &expr.ty)
        }
        IrExprKind::PipelineTemp { value, .. } => verify_expr(value, function, module),
    }
}

/// Deterministic human-readable dump of an `IrModule` for diagnostics/tests.
pub fn format_ir(module: &IrModule) -> String {
    let mut out = String::new();
    let mut caps = BTreeMap::new();
    caps.insert("filesystem", module.capabilities.filesystem);
    caps.insert("process", module.capabilities.process);
    caps.insert("stdin", module.capabilities.stdin);
    caps.insert("stdout", module.capabilities.stdout);
    caps.insert("stderr", module.capabilities.stderr);
    caps.insert("clock", module.capabilities.clock);
    caps.insert("cli_args", module.capabilities.cli_args);
    let active_caps: Vec<_> = caps
        .into_iter()
        .filter_map(|(k, v)| if v { Some(k) } else { None })
        .collect();
    out.push_str(&format!(
        "ir module (entry=f{}, capabilities=[{}])\n",
        module.entry.0,
        active_caps.join(", ")
    ));
    for s in &module.structs {
        let tag = if s.builtin { "builtin " } else { "" };
        out.push_str(&format!("  {tag}struct s{} #{}\n", s.id.0, s.name));
    }
    for f in &module.functions {
        out.push_str(&format!(
            "  fn f{} @{}(params={}, locals={}) -> {}\n",
            f.id.0,
            f.name,
            f.parameters.len(),
            f.locals.len(),
            f.return_type.display_name(module)
        ));
    }
    out
}

/// Statistics returned by `optimize` for deterministic testing and diagnostics.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OptimizeStats {
    pub folded_constants: usize,
    pub simplified_identities: usize,
    pub eliminated_branches: usize,
    pub eliminated_dead_stmts: usize,
    pub eliminated_loops: usize,
}

impl OptimizeStats {
    pub fn total_changes(&self) -> usize {
        self.folded_constants
            + self.simplified_identities
            + self.eliminated_branches
            + self.eliminated_dead_stmts
            + self.eliminated_loops
    }
}

/// Runs semantics-preserving optimizations (overflow-safe constant folding,
/// safe algebraic identity simplification, constant-branch pruning, and
/// unreachable-statement elimination) and re-verifies every IR invariant.
pub fn optimize(module: &mut IrModule) -> Result<OptimizeStats, IrError> {
    verify(module)?;
    let mut stats = OptimizeStats::default();
    for function in &mut module.functions {
        optimize_block(&mut function.body, &mut stats);
    }
    verify(module)?;
    Ok(stats)
}

fn optimize_block(statements: &mut Vec<IrStmt>, stats: &mut OptimizeStats) {
    let mut out = Vec::with_capacity(statements.len());
    let mut terminated = false;

    for mut stmt in statements.drain(..) {
        if terminated {
            stats.eliminated_dead_stmts += 1;
            continue;
        }
        match stmt {
            IrStmt::If {
                ref mut condition,
                ref mut yes,
                ref mut no,
                ..
            } => {
                optimize_expr(condition, stats);
                if let IrExprKind::Bool(val) = condition.kind {
                    stats.eliminated_branches += 1;
                    let mut chosen = if val {
                        std::mem::take(yes)
                    } else {
                        std::mem::take(no)
                    };
                    optimize_block(&mut chosen, stats);
                    for inner in chosen {
                        if terminated {
                            stats.eliminated_dead_stmts += 1;
                            continue;
                        }
                        if is_terminator(&inner) {
                            terminated = true;
                        }
                        out.push(inner);
                    }
                    continue;
                }
                optimize_block(yes, stats);
                optimize_block(no, stats);
                out.push(stmt);
            }
            IrStmt::LoopWhile {
                ref mut condition,
                ref mut body,
                ..
            } => {
                optimize_expr(condition, stats);
                if matches!(condition.kind, IrExprKind::Bool(false)) {
                    stats.eliminated_loops += 1;
                    continue;
                }
                optimize_block(body, stats);
                out.push(stmt);
            }
            IrStmt::LoopCount {
                ref mut count,
                ref mut body,
                ..
            } => {
                optimize_expr(count, stats);
                if matches!(count.kind, IrExprKind::Int(0)) {
                    stats.eliminated_loops += 1;
                    continue;
                }
                optimize_block(body, stats);
                out.push(stmt);
            }
            IrStmt::LoopEach {
                ref mut collection,
                ref mut body,
                ..
            } => {
                optimize_expr(collection, stats);
                optimize_block(body, stats);
                out.push(stmt);
            }
            IrStmt::Expr(ref mut expr) => {
                optimize_expr(expr, stats);
                out.push(stmt);
            }
            IrStmt::Bind { ref mut value, .. } | IrStmt::Assign { ref mut value, .. } => {
                optimize_expr(value, stats);
                out.push(stmt);
            }
            IrStmt::Return { ref mut value, .. } => {
                if let Some(expr) = value {
                    optimize_expr(expr, stats);
                }
                out.push(stmt);
                terminated = true;
            }
            IrStmt::Match {
                ref mut target,
                ref mut arms,
                ..
            } => {
                optimize_expr(target, stats);
                for arm in arms {
                    optimize_block(&mut arm.body, stats);
                }
                out.push(stmt);
            }
            IrStmt::Stop { .. } | IrStmt::Next { .. } => {
                out.push(stmt);
                terminated = true;
            }
        }
    }
    *statements = out;
}

fn is_terminator(stmt: &IrStmt) -> bool {
    matches!(
        stmt,
        IrStmt::Return { .. } | IrStmt::Stop { .. } | IrStmt::Next { .. }
    )
}

fn optimize_expr(expr: &mut IrExpr, stats: &mut OptimizeStats) {
    match &mut expr.kind {
        IrExprKind::Unit
        | IrExprKind::Int(_)
        | IrExprKind::Float(_)
        | IrExprKind::Bool(_)
        | IrExprKind::String(_)
        | IrExprKind::FormatString(_)
        | IrExprKind::Local(_) => {}
        IrExprKind::List(items) => {
            for item in items {
                optimize_expr(item, stats);
            }
        }
        IrExprKind::Map(entries) => {
            for (_, val) in entries {
                optimize_expr(val, stats);
            }
        }
        IrExprKind::Field { target, .. } => optimize_expr(target, stats),
        IrExprKind::Unary { operator, operand } => {
            optimize_expr(operand, stats);
            let op = *operator;
            if let Some(folded) = fold_unary(op, &operand.kind) {
                expr.kind = folded;
                stats.folded_constants += 1;
                return;
            }
            if op == UnaryOperator::Not
                && let IrExprKind::Unary {
                    operator: UnaryOperator::Not,
                    operand: inner,
                } = &operand.kind
            {
                expr.kind = inner.kind.clone();
                stats.simplified_identities += 1;
            }
        }
        IrExprKind::Binary {
            left,
            operator,
            right,
        } => {
            optimize_expr(left, stats);
            optimize_expr(right, stats);
            let op = *operator;
            if let Some(folded) = fold_binary(op, &left.kind, &right.kind) {
                expr.kind = folded;
                stats.folded_constants += 1;
                return;
            }
            if let Some(simplified) = simplify_identity(op, &left.kind, &right.kind, &expr.ty) {
                expr.kind = simplified;
                stats.simplified_identities += 1;
            }
        }
        IrExprKind::Call { arguments, .. } => {
            for arg in arguments {
                optimize_expr(arg, stats);
            }
        }
        IrExprKind::Fallback { value, fallback } => {
            optimize_expr(value, stats);
            optimize_expr(fallback, stats);
        }
        IrExprKind::FallbackCall {
            value, arguments, ..
        }
        | IrExprKind::OptionResultCall {
            value, arguments, ..
        }
        | IrExprKind::FilterCall {
            value, arguments, ..
        }
        | IrExprKind::FilterMapCall {
            value, arguments, ..
        }
        | IrExprKind::ForEachCall {
            value, arguments, ..
        } => {
            optimize_expr(value, stats);
            for arg in arguments {
                optimize_expr(arg, stats);
            }
        }
        IrExprKind::FoldCall {
            value,
            initial,
            arguments,
            ..
        } => {
            optimize_expr(value, stats);
            optimize_expr(initial, stats);
            for arg in arguments {
                optimize_expr(arg, stats);
            }
        }
        IrExprKind::Propagate { value } => optimize_expr(value, stats),
        IrExprKind::Fail { value, body, .. } => {
            optimize_expr(value, stats);
            optimize_block(body, stats);
        }
        IrExprKind::PipelineTemp { value, stages } => {
            optimize_expr(value, stats);
            for stage in stages {
                if let IrPipelineStage::LoopEach { body, .. } = stage {
                    optimize_block(body, stats);
                }
            }
        }
    }
}

fn fold_unary(op: UnaryOperator, operand: &IrExprKind) -> Option<IrExprKind> {
    match (op, operand) {
        (UnaryOperator::Negate, IrExprKind::Int(v)) => v.checked_neg().map(IrExprKind::Int),
        (UnaryOperator::Negate, IrExprKind::Float(v)) if v.is_finite() => {
            Some(IrExprKind::Float(-v))
        }
        (UnaryOperator::Not, IrExprKind::Bool(v)) => Some(IrExprKind::Bool(!v)),
        _ => None,
    }
}

fn fold_binary(op: BinaryOperator, left: &IrExprKind, right: &IrExprKind) -> Option<IrExprKind> {
    match (left, op, right) {
        (IrExprKind::Int(a), BinaryOperator::Add, IrExprKind::Int(b)) => {
            a.checked_add(*b).map(IrExprKind::Int)
        }
        (IrExprKind::Int(a), BinaryOperator::Subtract, IrExprKind::Int(b)) => {
            a.checked_sub(*b).map(IrExprKind::Int)
        }
        (IrExprKind::Int(a), BinaryOperator::Multiply, IrExprKind::Int(b)) => {
            a.checked_mul(*b).map(IrExprKind::Int)
        }
        (IrExprKind::Int(a), BinaryOperator::Divide, IrExprKind::Int(b)) if *b != 0 => {
            a.checked_div(*b).map(IrExprKind::Int)
        }
        (IrExprKind::Int(a), BinaryOperator::Remainder, IrExprKind::Int(b)) if *b != 0 => {
            a.checked_rem(*b).map(IrExprKind::Int)
        }
        (IrExprKind::Int(a), BinaryOperator::Equal, IrExprKind::Int(b)) => {
            Some(IrExprKind::Bool(a == b))
        }
        (IrExprKind::Int(a), BinaryOperator::NotEqual, IrExprKind::Int(b)) => {
            Some(IrExprKind::Bool(a != b))
        }
        (IrExprKind::Int(a), BinaryOperator::Less, IrExprKind::Int(b)) => {
            Some(IrExprKind::Bool(a < b))
        }
        (IrExprKind::Int(a), BinaryOperator::LessEqual, IrExprKind::Int(b)) => {
            Some(IrExprKind::Bool(a <= b))
        }
        (IrExprKind::Int(a), BinaryOperator::Greater, IrExprKind::Int(b)) => {
            Some(IrExprKind::Bool(a > b))
        }
        (IrExprKind::Int(a), BinaryOperator::GreaterEqual, IrExprKind::Int(b)) => {
            Some(IrExprKind::Bool(a >= b))
        }
        (IrExprKind::Float(a), BinaryOperator::Add, IrExprKind::Float(b))
            if a.is_finite() && b.is_finite() && (a + b).is_finite() =>
        {
            Some(IrExprKind::Float(a + b))
        }
        (IrExprKind::Float(a), BinaryOperator::Subtract, IrExprKind::Float(b))
            if a.is_finite() && b.is_finite() && (a - b).is_finite() =>
        {
            Some(IrExprKind::Float(a - b))
        }
        (IrExprKind::Float(a), BinaryOperator::Multiply, IrExprKind::Float(b))
            if a.is_finite() && b.is_finite() && (a * b).is_finite() =>
        {
            Some(IrExprKind::Float(a * b))
        }
        (IrExprKind::Float(a), BinaryOperator::Divide, IrExprKind::Float(b))
            if a.is_finite() && b.is_finite() && *b != 0.0 && (a / b).is_finite() =>
        {
            Some(IrExprKind::Float(a / b))
        }
        (IrExprKind::String(a), BinaryOperator::Equal, IrExprKind::String(b)) => {
            Some(IrExprKind::Bool(a == b))
        }
        (IrExprKind::String(a), BinaryOperator::NotEqual, IrExprKind::String(b)) => {
            Some(IrExprKind::Bool(a != b))
        }
        (IrExprKind::String(a), BinaryOperator::Less, IrExprKind::String(b)) => {
            Some(IrExprKind::Bool(a < b))
        }
        (IrExprKind::String(a), BinaryOperator::LessEqual, IrExprKind::String(b)) => {
            Some(IrExprKind::Bool(a <= b))
        }
        (IrExprKind::String(a), BinaryOperator::Greater, IrExprKind::String(b)) => {
            Some(IrExprKind::Bool(a > b))
        }
        (IrExprKind::String(a), BinaryOperator::GreaterEqual, IrExprKind::String(b)) => {
            Some(IrExprKind::Bool(a >= b))
        }
        (IrExprKind::Bool(a), BinaryOperator::And, IrExprKind::Bool(b)) => {
            Some(IrExprKind::Bool(*a && *b))
        }
        (IrExprKind::Bool(a), BinaryOperator::Or, IrExprKind::Bool(b)) => {
            Some(IrExprKind::Bool(*a || *b))
        }
        (IrExprKind::Bool(a), BinaryOperator::Equal, IrExprKind::Bool(b)) => {
            Some(IrExprKind::Bool(a == b))
        }
        (IrExprKind::Bool(a), BinaryOperator::NotEqual, IrExprKind::Bool(b)) => {
            Some(IrExprKind::Bool(a != b))
        }
        _ => None,
    }
}

fn simplify_identity(
    op: BinaryOperator,
    left: &IrExprKind,
    right: &IrExprKind,
    ty: &IrType,
) -> Option<IrExprKind> {
    match (ty, op, left, right) {
        (IrType::Int, BinaryOperator::Add, lhs, IrExprKind::Int(0)) => Some(lhs.clone()),
        (IrType::Int, BinaryOperator::Add, IrExprKind::Int(0), rhs) => Some(rhs.clone()),
        (IrType::Int, BinaryOperator::Subtract, lhs, IrExprKind::Int(0)) => Some(lhs.clone()),
        (IrType::Int, BinaryOperator::Multiply, lhs, IrExprKind::Int(1)) => Some(lhs.clone()),
        (IrType::Int, BinaryOperator::Multiply, IrExprKind::Int(1), rhs) => Some(rhs.clone()),
        (IrType::Int, BinaryOperator::Divide, lhs, IrExprKind::Int(1)) => Some(lhs.clone()),
        (IrType::Bool, BinaryOperator::And, lhs, IrExprKind::Bool(true)) => Some(lhs.clone()),
        (IrType::Bool, BinaryOperator::And, IrExprKind::Bool(true), rhs) => Some(rhs.clone()),
        (IrType::Bool, BinaryOperator::Or, lhs, IrExprKind::Bool(false)) => Some(lhs.clone()),
        (IrType::Bool, BinaryOperator::Or, IrExprKind::Bool(false), rhs) => Some(rhs.clone()),
        _ => None,
    }
}
