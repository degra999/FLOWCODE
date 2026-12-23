use std::collections::HashSet;
use std::error::Error;
use std::fmt;

use crate::lexer::{Position, StringLiteral, Token, TokenKind, lex};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub message: String,
    pub position: Position,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} at {}:{}",
            self.message, self.position.line, self.position.column
        )
    }
}

impl Error for ParseError {}

enum TypeDecl {
    Struct(StructDecl),
    Enum(EnumDecl),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Module {
    pub imports: Vec<ImportDecl>,
    pub structs: Vec<StructDecl>,
    pub enums: Vec<EnumDecl>,
    pub functions: Vec<FunctionDecl>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EnumDecl {
    pub name: String,
    pub variants: Vec<EnumVariantDecl>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EnumVariantDecl {
    pub name: String,
    pub fields: Vec<FieldDecl>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MatchArm {
    /// `None` represents the wildcard arm `_`.
    pub variant: Option<String>,
    pub bindings: Vec<String>,
    pub body: Vec<Statement>,
    pub position: Position,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportDecl {
    pub module: String,
    pub alias: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StructDecl {
    pub name: String,
    pub fields: Vec<FieldDecl>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FieldDecl {
    pub name: String,
    pub ty: TypeRef,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TypeRef {
    pub name: String,
    pub arguments: Vec<TypeRef>,
    pub position: Position,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FunctionDecl {
    pub name: String,
    pub parameters: Vec<Parameter>,
    pub body: Vec<Statement>,
    pub is_test: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Parameter {
    pub name: String,
    pub ty: TypeRef,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Statement {
    Expression {
        expression: Expression,
        position: Position,
    },
    If {
        condition: Expression,
        yes: Vec<Statement>,
        no: Vec<Statement>,
        position: Position,
    },
    Loop {
        kind: LoopKind,
        body: Vec<Statement>,
        position: Position,
    },
    Stop {
        position: Position,
    },
    Next {
        position: Position,
    },
    Match {
        target: Expression,
        arms: Vec<MatchArm>,
        position: Position,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum LoopKind {
    Expression(Expression),
    Each {
        collection: Box<Expression>,
        item: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expression {
    Integer(i64),
    Float(f64),
    String(StringLiteral),
    Boolean(bool),
    Name(String),
    Field {
        target: Box<Expression>,
        name: String,
    },
    List(Vec<Expression>),
    Map(Vec<(String, Expression)>),
    Call {
        callee: Box<Expression>,
        arguments: Vec<Expression>,
    },
    Unary {
        operator: UnaryOperator,
        operand: Box<Expression>,
    },
    Binary {
        left: Box<Expression>,
        operator: BinaryOperator,
        right: Box<Expression>,
    },
    Pipeline {
        input: Box<Expression>,
        stages: Vec<PipelineStage>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum PipelineStage {
    Call {
        callee: Expression,
        arguments: Vec<Expression>,
    },
    Bind {
        name: String,
        mutable: bool,
    },
    Return,
    Fallback(Expression),
    FallbackCall {
        callee: Expression,
        arguments: Vec<Expression>,
    },
    OptionResultCall {
        operation: OptionResultOperation,
        callee: Expression,
        arguments: Vec<Expression>,
    },
    FilterCall {
        callee: Expression,
        arguments: Vec<Expression>,
    },
    FilterMapCall {
        callee: Expression,
        arguments: Vec<Expression>,
    },
    ForEachCall {
        callee: Expression,
        arguments: Vec<Expression>,
    },
    FoldCall {
        callee: Expression,
        initial: Expression,
        arguments: Vec<Expression>,
    },
    Propagate,
    Fail {
        error_name: String,
        body: Vec<Statement>,
    },
    LoopEach(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptionResultOperation {
    Map,
    MapError,
    AndThen,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOperator {
    Negate,
    Not,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOperator {
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    And,
    Or,
}

pub const MAX_SOURCE_BYTES: usize = 1_048_576;
pub const MAX_PARSE_DEPTH: usize = 128;

pub fn parse(source: &str) -> Result<Module, ParseError> {
    parse_with_source_id(source, 0)
}

pub fn parse_with_source_id(source: &str, source_id: usize) -> Result<Module, ParseError> {
    if source.len() > MAX_SOURCE_BYTES {
        return Err(ParseError {
            message: format!(
                "source file exceeds maximum size limit ({} > {} bytes)",
                source.len(),
                MAX_SOURCE_BYTES
            ),
            position: crate::lexer::Position {
                source_id,
                line: 1,
                column: 1,
            },
        });
    }
    let mut tokens = lex(source).map_err(|error| ParseError {
        message: error.kind.to_string(),
        position: crate::lexer::Position {
            source_id,
            ..error.position
        },
    })?;
    for token in &mut tokens {
        token.position.source_id = source_id;
    }
    Parser::new(tokens).parse_module()
}

struct Parser {
    tokens: Vec<Token>,
    current: usize,
    saw_declaration: bool,
    depth: usize,
    function_names: HashSet<String>,
    module_names: HashSet<String>,
}

impl Parser {
    fn new(tokens: Vec<Token>) -> Self {
        let function_names = tokens
            .windows(2)
            .filter_map(|pair| {
                if pair[0].kind == TokenKind::At
                    && pair[0].position.column == 1
                    && let TokenKind::Identifier(name) = &pair[1].kind
                {
                    return Some(name.clone());
                }
                None
            })
            .collect();
        let module_names = tokens
            .windows(2)
            .filter_map(|pair| {
                if pair[0].kind == TokenKind::Use
                    && pair[0].position.column == 1
                    && let TokenKind::Identifier(name) = &pair[1].kind
                {
                    return Some(name.clone());
                }
                None
            })
            .chain(tokens.windows(4).filter_map(|group| {
                if group[0].kind == TokenKind::Use
                    && group[0].position.column == 1
                    && matches!(&group[1].kind, TokenKind::Identifier(_))
                    && matches!(&group[2].kind, TokenKind::Identifier(name) if name == "as")
                    && let TokenKind::Identifier(alias) = &group[3].kind
                {
                    return Some(alias.clone());
                }
                None
            }))
            .collect();
        Self {
            tokens,
            current: 0,
            saw_declaration: false,
            depth: 0,
            function_names,
            module_names,
        }
    }

    fn enter_depth(&mut self, position: crate::lexer::Position) -> Result<(), ParseError> {
        if self.depth >= MAX_PARSE_DEPTH {
            return Err(ParseError {
                message: format!("maximum parser nesting depth exceeded ({MAX_PARSE_DEPTH})"),
                position,
            });
        }
        self.depth += 1;
        Ok(())
    }

    fn parse_module(mut self) -> Result<Module, ParseError> {
        let mut imports = Vec::new();
        let mut structs = Vec::new();
        let mut enums = Vec::new();
        let mut functions = Vec::new();
        let mut imported_modules = HashSet::new();
        let mut imported_names = HashSet::new();
        let mut declared_names = HashSet::new();

        let mut pending_test_attr = false;
        while !self.is_at_end() {
            if self.matches(&TokenKind::Newline) {
                continue;
            }
            if self.matches(&TokenKind::Use) {
                if pending_test_attr {
                    return self.error_here("`#[test]` must immediately precede a `@function`");
                }
                if self.saw_declaration {
                    return self.error_previous("imports must appear before declarations");
                }
                let module = self.consume_identifier("expected a module name after `use`")?;
                let alias = if matches!(&self.peek().kind, TokenKind::Identifier(name) if name == "as")
                {
                    self.advance();
                    Some(self.consume_identifier("expected an import alias after `as`")?)
                } else {
                    None
                };
                let local_name = alias.as_deref().unwrap_or(&module);
                if !imported_modules.insert(module.clone()) {
                    return self.error_previous("duplicate module import");
                }
                if !imported_names.insert(local_name.to_owned()) {
                    return self.error_previous("duplicate module import alias");
                }
                imports.push(ImportDecl { module, alias });
                self.consume_line_end()?;
            } else if self.matches(&TokenKind::Hash) {
                if self.matches(&TokenKind::LeftBracket) {
                    if pending_test_attr {
                        return self.error_previous("duplicate `#[test]` attribute");
                    }
                    let attr =
                        self.consume_identifier("expected an attribute name inside `#[...]`")?;
                    if attr != "test" {
                        return self
                            .error_previous("unknown attribute; supported attribute is `#[test]`");
                    }
                    self.consume(
                        &TokenKind::RightBracket,
                        "expected `]` after attribute name",
                    )?;
                    self.consume_line_end()?;
                    pending_test_attr = true;
                    continue;
                }
                if pending_test_attr {
                    return self.error_previous("`#[test]` must immediately precede a `@function`");
                }
                self.saw_declaration = true;
                match self.parse_type_decl()? {
                    TypeDecl::Struct(structure) => {
                        if !declared_names.insert(structure.name.clone()) {
                            return self.error_previous("duplicate top-level declaration");
                        }
                        structs.push(structure);
                    }
                    TypeDecl::Enum(enum_decl) => {
                        if !declared_names.insert(enum_decl.name.clone()) {
                            return self.error_previous("duplicate top-level declaration");
                        }
                        enums.push(enum_decl);
                    }
                }
            } else if self.matches(&TokenKind::At) {
                self.saw_declaration = true;
                let mut function = self.parse_function()?;
                if pending_test_attr {
                    function.is_test = true;
                    pending_test_attr = false;
                }
                if !declared_names.insert(function.name.clone()) {
                    return self.error_previous("duplicate top-level declaration");
                }
                functions.push(function);
            } else {
                return self.error_here("expected `use`, a structure declaration, or a function");
            }
        }
        if pending_test_attr {
            return self.error_here("`#[test]` must immediately precede a `@function`");
        }

        Ok(Module {
            imports,
            structs,
            enums,
            functions,
        })
    }

    fn parse_type_decl(&mut self) -> Result<TypeDecl, ParseError> {
        let name = self.consume_identifier("expected a type name after `#`")?;
        self.consume(&TokenKind::Newline, "expected a newline after type name")?;
        self.consume(
            &TokenKind::Indent,
            "expected indented structure fields or enum variants",
        )?;
        while self.matches(&TokenKind::Newline) {}
        if self.check(&TokenKind::Dedent) || self.is_at_end() {
            return self
                .error_here("a type declaration must contain at least one field or variant");
        }
        let is_struct = matches!(
            (
                self.tokens.get(self.current),
                self.tokens.get(self.current + 1)
            ),
            (
                Some(Token {
                    kind: TokenKind::Identifier(_),
                    ..
                }),
                Some(Token {
                    kind: TokenKind::Colon,
                    ..
                })
            )
        );
        if is_struct {
            let mut fields = Vec::new();
            let mut field_names = HashSet::new();
            while !self.check(&TokenKind::Dedent) && !self.is_at_end() {
                if self.matches(&TokenKind::Newline) {
                    continue;
                }
                let field_name = self.consume_identifier("expected a structure field name")?;
                if !field_names.insert(field_name.clone()) {
                    return self.error_previous("duplicate structure field");
                }
                self.consume(&TokenKind::Colon, "expected `:` after field name")?;
                let ty = self.parse_type()?;
                self.consume_line_end()?;
                fields.push(FieldDecl {
                    name: field_name,
                    ty,
                });
            }
            self.consume(&TokenKind::Dedent, "expected the end of structure fields")?;
            if fields.is_empty() {
                return self.error_previous("a structure must declare at least one field");
            }
            Ok(TypeDecl::Struct(StructDecl { name, fields }))
        } else {
            let mut variants = Vec::new();
            let mut variant_names = HashSet::new();
            while !self.check(&TokenKind::Dedent) && !self.is_at_end() {
                if self.matches(&TokenKind::Newline) {
                    continue;
                }
                let variant_name = self.consume_identifier("expected an enum variant name")?;
                if !variant_names.insert(variant_name.clone()) {
                    return self.error_previous("duplicate enum variant");
                }
                let mut fields = Vec::new();
                let mut field_names = HashSet::new();
                while self.check_identifier() {
                    let field_name =
                        self.consume_identifier("expected a variant payload field name")?;
                    if !field_names.insert(field_name.clone()) {
                        return self.error_previous("duplicate enum variant field");
                    }
                    self.consume(&TokenKind::Colon, "expected `:` after field name")?;
                    let ty = self.parse_type()?;
                    fields.push(FieldDecl {
                        name: field_name,
                        ty,
                    });
                }
                self.consume_line_end()?;
                variants.push(EnumVariantDecl {
                    name: variant_name,
                    fields,
                });
            }
            self.consume(&TokenKind::Dedent, "expected the end of enum variants")?;
            if variants.is_empty() {
                return self.error_previous("an enum must declare at least one variant");
            }
            Ok(TypeDecl::Enum(EnumDecl { name, variants }))
        }
    }

    fn parse_function(&mut self) -> Result<FunctionDecl, ParseError> {
        let name = self.consume_identifier("expected a function name after `@`")?;
        let mut parameters = Vec::new();
        let mut parameter_names = HashSet::new();
        while self.check_identifier() {
            let parameter_name = self.consume_identifier("expected a parameter name")?;
            if !parameter_names.insert(parameter_name.clone()) {
                return self.error_previous("duplicate function parameter");
            }
            self.consume(&TokenKind::Colon, "expected `:` after parameter name")?;
            parameters.push(Parameter {
                name: parameter_name,
                ty: self.parse_type()?,
            });
        }
        self.consume(
            &TokenKind::Newline,
            "expected a newline after function signature",
        )?;
        let body = self.parse_indented_block("expected an indented function body")?;
        if body.is_empty() {
            return self.error_previous("a function body cannot be empty");
        }
        Ok(FunctionDecl {
            name,
            parameters,
            body,
            is_test: false,
        })
    }

    fn parse_type(&mut self) -> Result<TypeRef, ParseError> {
        let position = self.peek().position;
        self.enter_depth(position)?;
        let result = (|| {
            let name = if self.matches(&TokenKind::Hash) {
                let first = self.consume_identifier("expected a type name after `#`")?;
                if self.matches(&TokenKind::Dot) {
                    let second = self.consume_identifier("expected a type name after `.`")?;
                    format!("#{first}.{second}")
                } else {
                    format!("#{first}")
                }
            } else {
                self.consume_identifier("expected a type name")?
            };
            let mut arguments = Vec::new();
            if self.matches(&TokenKind::Less) {
                loop {
                    arguments.push(self.parse_type()?);
                    if !self.matches(&TokenKind::Comma) {
                        break;
                    }
                }
                self.consume(&TokenKind::Greater, "expected `>` after type arguments")?;
            }
            Ok(TypeRef {
                name,
                arguments,
                position,
            })
        })();
        self.depth -= 1;
        result
    }

    fn parse_indented_block(&mut self, message: &str) -> Result<Vec<Statement>, ParseError> {
        let position = self.peek().position;
        self.enter_depth(position)?;
        let result = (|| {
            self.consume(&TokenKind::Indent, message)?;
            let mut statements = Vec::new();
            while !self.check(&TokenKind::Dedent) && !self.is_at_end() {
                if self.matches(&TokenKind::Newline) {
                    continue;
                }
                statements.push(self.parse_statement()?);
            }
            self.consume(&TokenKind::Dedent, "expected the end of the indented block")?;
            Ok(statements)
        })();
        self.depth -= 1;
        result
    }

    fn parse_statement(&mut self) -> Result<Statement, ParseError> {
        let statement_position = self.peek().position;
        if self.matches(&TokenKind::Stop) {
            self.consume_line_end()?;
            return Ok(Statement::Stop {
                position: statement_position,
            });
        }
        if self.matches(&TokenKind::Next) {
            self.consume_line_end()?;
            return Ok(Statement::Next {
                position: statement_position,
            });
        }
        if self.matches(&TokenKind::Loop) {
            let condition = self.parse_expression()?;
            let kind = LoopKind::Expression(condition);
            self.consume(
                &TokenKind::Newline,
                "expected a newline after loop condition",
            )?;
            let body = self.parse_indented_block("expected an indented loop body")?;
            return Ok(Statement::Loop {
                kind,
                body,
                position: statement_position,
            });
        }

        let condition = self.parse_expression()?;
        if self.matches(&TokenKind::Newline) {
            if self.expression_has_collection_loop(&condition) {
                let Expression::Pipeline { input, mut stages } = condition else {
                    unreachable!("collection loop was matched as a pipeline")
                };
                let Some(PipelineStage::LoopEach(item)) = stages.pop() else {
                    unreachable!("collection loop stage was matched above")
                };
                let collection = if stages.is_empty() {
                    *input
                } else {
                    Expression::Pipeline { input, stages }
                };
                let body =
                    self.parse_indented_block("expected an indented collection-loop body")?;
                return Ok(Statement::Loop {
                    kind: LoopKind::each(collection, item),
                    body,
                    position: statement_position,
                });
            }
            if self.expression_has_match(&condition) {
                let Expression::Pipeline { input, mut stages } = condition else {
                    unreachable!("match was matched as a pipeline")
                };
                stages.pop();
                let target = if stages.is_empty() {
                    *input
                } else {
                    Expression::Pipeline { input, stages }
                };
                let arms = self.parse_match_arms()?;
                return Ok(Statement::Match {
                    target,
                    arms,
                    position: statement_position,
                });
            }
            if self.matches(&TokenKind::Indent) {
                return self.parse_if_body(condition, statement_position);
            }
            return Ok(Statement::Expression {
                expression: condition,
                position: statement_position,
            });
        }

        if self.expression_has_fail_handler(&condition) {
            return Ok(Statement::Expression {
                expression: condition,
                position: statement_position,
            });
        }
        self.error_here("expected the end of the statement")
    }

    fn expression_has_match(&self, expression: &Expression) -> bool {
        matches!(
            expression,
            Expression::Pipeline { stages, .. }
                if matches!(
                    stages.last(),
                    Some(PipelineStage::Bind { name, mutable: false }) if name == "match"
                )
        )
    }

    fn parse_match_arms(&mut self) -> Result<Vec<MatchArm>, ParseError> {
        self.consume(&TokenKind::Indent, "expected indented match arms")?;
        let mut arms = Vec::new();
        while !self.check(&TokenKind::Dedent) && !self.is_at_end() {
            if self.matches(&TokenKind::Newline) {
                continue;
            }
            let arm_position = self.peek().position;
            let first = self.consume_identifier("expected a variant name or `_` in match arm")?;
            let (variant, mut bindings) = if first == "_" {
                (None, Vec::new())
            } else {
                (Some(first), Vec::new())
            };
            while self.check_identifier() {
                if variant.is_none() {
                    return self.error_here("wildcard match arm `_` cannot bind payload fields");
                }
                bindings.push(self.consume_identifier("expected a payload binding name")?);
            }
            self.consume(&TokenKind::Arrow, "expected `->` after match arm pattern")?;
            self.consume(
                &TokenKind::Newline,
                "expected a newline after `->` in match arm",
            )?;
            let body = self.parse_indented_block("expected an indented match arm body")?;
            arms.push(MatchArm {
                variant,
                bindings,
                body,
                position: arm_position,
            });
        }
        self.consume(&TokenKind::Dedent, "expected the end of match arms")?;
        if arms.is_empty() {
            return self.error_previous("a match statement must contain at least one arm");
        }
        Ok(arms)
    }

    fn expression_has_collection_loop(&self, expression: &Expression) -> bool {
        matches!(
            expression,
            Expression::Pipeline { stages, .. }
                if matches!(stages.last(), Some(PipelineStage::LoopEach(_)))
        )
    }

    fn expression_has_fail_handler(&self, expression: &Expression) -> bool {
        matches!(
            expression,
            Expression::Pipeline { stages, .. }
                if stages.iter().any(|stage| matches!(stage, PipelineStage::Fail { .. }))
        )
    }

    fn parse_if_body(
        &mut self,
        condition: Expression,
        position: Position,
    ) -> Result<Statement, ParseError> {
        let mut yes = None;
        let mut no = Vec::new();
        let mut saw_no = false;
        while !self.check(&TokenKind::Dedent) && !self.is_at_end() {
            if self.matches(&TokenKind::Newline) {
                continue;
            }
            if self.matches(&TokenKind::Yes) {
                if yes.is_some() {
                    return self.error_previous("an `if` block can only have one `yes` branch");
                }
                self.consume(&TokenKind::Arrow, "expected `->` after `yes`")?;
                self.consume(&TokenKind::Newline, "expected a newline after `yes ->`")?;
                yes = Some(self.parse_indented_block("expected an indented `yes` body")?);
            } else if self.matches(&TokenKind::No) {
                if yes.is_none() {
                    return self.error_previous("a `yes ->` branch must come before `no ->`");
                }
                if saw_no {
                    return self.error_previous("an `if` block can only have one `no` branch");
                }
                saw_no = true;
                self.consume(&TokenKind::Arrow, "expected `->` after `no`")?;
                self.consume(&TokenKind::Newline, "expected a newline after `no ->`")?;
                no = self.parse_indented_block("expected an indented `no` body")?;
            } else {
                return self.error_here("expected `yes ->` or `no ->` in a conditional block");
            }
        }
        self.consume(
            &TokenKind::Dedent,
            "expected the end of the conditional block",
        )?;
        let Some(yes) = yes else {
            return self.error_previous("a conditional block must contain `yes ->`");
        };
        Ok(Statement::If {
            condition,
            yes,
            no,
            position,
        })
    }

    fn parse_expression(&mut self) -> Result<Expression, ParseError> {
        let position = self.peek().position;
        self.enter_depth(position)?;
        let result = self.parse_expression_inner();
        self.depth -= 1;
        result
    }

    fn parse_expression_inner(&mut self) -> Result<Expression, ParseError> {
        let input = self.parse_binary(0)?;
        let mut stages = Vec::new();
        loop {
            if self.matches(&TokenKind::Arrow) {
                stages.push(self.parse_pipeline_stage()?);
            } else if self.matches(&TokenKind::Pipe) {
                if self.matches(&TokenKind::Fail) {
                    let error_name =
                        self.consume_identifier("expected an error binding after `fail`")?;
                    self.consume(&TokenKind::Newline, "expected a newline after `| fail`")?;
                    let body = self.parse_indented_block("expected an indented error handler")?;
                    stages.push(PipelineStage::Fail { error_name, body });
                } else if matches!(
                    &self.peek().kind,
                    TokenKind::Identifier(name) if name == "call"
                ) {
                    self.advance();
                    let PipelineStage::Call { callee, arguments } = self.parse_pipeline_stage()?
                    else {
                        return self.error_previous("expected a function call after `| call`");
                    };
                    stages.push(PipelineStage::FallbackCall { callee, arguments });
                } else if let TokenKind::Identifier(name) = &self.peek().kind
                    && name == "propagate"
                {
                    self.advance();
                    stages.push(PipelineStage::Propagate);
                } else if matches!(
                    &self.peek().kind,
                    TokenKind::Identifier(name) if name == "filter"
                ) {
                    self.advance();
                    if self.consume_identifier("expected `call` after `filter`")? != "call" {
                        return self.error_previous("expected `call` after `filter`");
                    }
                    let PipelineStage::Call { callee, arguments } = self.parse_pipeline_stage()?
                    else {
                        return self.error_previous("expected a predicate call after `filter`");
                    };
                    stages.push(PipelineStage::FilterCall { callee, arguments });
                } else if matches!(
                    &self.peek().kind,
                    TokenKind::Identifier(name) if name == "filter_map"
                ) {
                    self.advance();
                    if self.consume_identifier("expected `call` after `filter_map`")? != "call" {
                        return self.error_previous("expected `call` after `filter_map`");
                    }
                    let PipelineStage::Call { callee, arguments } = self.parse_pipeline_stage()?
                    else {
                        return self.error_previous("expected a function call after `filter_map`");
                    };
                    stages.push(PipelineStage::FilterMapCall { callee, arguments });
                } else if matches!(
                    &self.peek().kind,
                    TokenKind::Identifier(name) if name == "for_each"
                ) {
                    self.advance();
                    if self.consume_identifier("expected `call` after `for_each`")? != "call" {
                        return self.error_previous("expected `call` after `for_each`");
                    }
                    let PipelineStage::Call { callee, arguments } = self.parse_pipeline_stage()?
                    else {
                        return self.error_previous("expected an action call after `for_each`");
                    };
                    stages.push(PipelineStage::ForEachCall { callee, arguments });
                } else if matches!(
                    &self.peek().kind,
                    TokenKind::Identifier(name) if name == "fold"
                ) {
                    self.advance();
                    if self.consume_identifier("expected `call` after `fold`")? != "call" {
                        return self.error_previous("expected `call` after `fold`");
                    }
                    let PipelineStage::Call {
                        callee,
                        mut arguments,
                    } = self.parse_pipeline_stage()?
                    else {
                        return self.error_previous("expected a reducer call after `fold`");
                    };
                    if arguments.is_empty() {
                        return self
                            .error_previous("expected an initial accumulator after the reducer");
                    }
                    let initial = arguments.remove(0);
                    stages.push(PipelineStage::FoldCall {
                        callee,
                        initial,
                        arguments,
                    });
                } else if let TokenKind::Identifier(name) = &self.peek().kind
                    && let Some(operation) = match name.as_str() {
                        "map" => Some(OptionResultOperation::Map),
                        "map_err" => Some(OptionResultOperation::MapError),
                        "and_then" => Some(OptionResultOperation::AndThen),
                        _ => None,
                    }
                {
                    self.advance();
                    if self.consume_identifier("expected `call` after Option/Result operation")?
                        != "call"
                    {
                        return self
                            .error_previous("expected `call` after Option/Result operation");
                    }
                    let PipelineStage::Call { callee, arguments } = self.parse_pipeline_stage()?
                    else {
                        return self.error_previous(
                            "expected a function call after Option/Result operation",
                        );
                    };
                    stages.push(PipelineStage::OptionResultCall {
                        operation,
                        callee,
                        arguments,
                    });
                } else {
                    stages.push(PipelineStage::Fallback(self.parse_expression_atom()?));
                }
            } else {
                break;
            }
        }
        if stages.is_empty() {
            Ok(input)
        } else {
            Ok(Expression::Pipeline {
                input: Box::new(input),
                stages,
            })
        }
    }

    fn parse_pipeline_stage(&mut self) -> Result<PipelineStage, ParseError> {
        if self.matches(&TokenKind::Set) {
            return Ok(PipelineStage::Bind {
                name: self.consume_identifier("expected a variable name after `set`")?,
                mutable: true,
            });
        }
        if self.matches(&TokenKind::Back) {
            return Ok(PipelineStage::Return);
        }
        if self.matches(&TokenKind::Loop) {
            return Ok(PipelineStage::LoopEach(
                self.consume_identifier("expected an item name after `loop`")?,
            ));
        }

        if self.check_identifier() {
            let name = self.consume_identifier("expected a pipeline target")?;
            let mut callee = Expression::Name(name.clone());
            while self.matches(&TokenKind::Dot) {
                let field = self.consume_member_name("expected a field name after `.`")?;
                callee = Expression::Field {
                    target: Box::new(callee),
                    name: field,
                };
            }
            if matches!(callee, Expression::Name(_))
                && (self.check(&TokenKind::Arrow)
                    || self.check(&TokenKind::Pipe)
                    || self.check(&TokenKind::Newline)
                    || self.check(&TokenKind::Dedent)
                    || self.check(&TokenKind::Eof))
            {
                if self.function_names.contains(&name) {
                    return Ok(PipelineStage::Call {
                        callee,
                        arguments: Vec::new(),
                    });
                }
                return Ok(PipelineStage::Bind {
                    name,
                    mutable: false,
                });
            }
            let arguments = self.parse_call_arguments()?;
            return Ok(PipelineStage::Call { callee, arguments });
        }

        let callee = self.parse_expression_atom()?;
        let mut arguments = Vec::new();
        while self.can_start_atom() {
            arguments.push(self.parse_call_argument_atom()?);
        }
        Ok(PipelineStage::Call { callee, arguments })
    }

    fn parse_call_arguments(&mut self) -> Result<Vec<Expression>, ParseError> {
        let mut arguments = Vec::new();
        while !self.check(&TokenKind::Arrow)
            && !self.check(&TokenKind::Pipe)
            && !self.check(&TokenKind::Newline)
            && !self.check(&TokenKind::Dedent)
            && !self.check(&TokenKind::Eof)
            && self.can_start_atom()
        {
            arguments.push(self.parse_call_argument_atom()?);
        }
        Ok(arguments)
    }

    fn parse_call_argument_atom(&mut self) -> Result<Expression, ParseError> {
        if let TokenKind::Identifier(name) = self.peek().kind.clone() {
            self.advance();
            let mut expression = Expression::Name(name);
            while self.matches(&TokenKind::Dot) {
                let name = self.consume_member_name("expected a field name after `.`")?;
                expression = Expression::Field {
                    target: Box::new(expression),
                    name,
                };
            }
            return Ok(expression);
        }
        self.parse_expression_atom()
    }

    fn parse_expression_atom(&mut self) -> Result<Expression, ParseError> {
        let mut expression = self.parse_primary()?;
        while self.matches(&TokenKind::Dot) {
            let name = self.consume_member_name("expected a field name after `.`")?;
            expression = Expression::Field {
                target: Box::new(expression),
                name,
            };
        }
        Ok(expression)
    }

    fn parse_binary(&mut self, minimum_precedence: u8) -> Result<Expression, ParseError> {
        let mut left = self.parse_unary()?;
        while let Some((operator, precedence)) = self.current_binary_operator() {
            if precedence < minimum_precedence {
                break;
            }
            self.advance();
            let right = self.parse_binary(precedence + 1)?;
            left = Expression::Binary {
                left: Box::new(left),
                operator,
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_unary(&mut self) -> Result<Expression, ParseError> {
        let operator = if self.matches(&TokenKind::Minus) {
            Some(UnaryOperator::Negate)
        } else if self.matches(&TokenKind::Not) {
            Some(UnaryOperator::Not)
        } else {
            None
        };
        if let Some(operator) = operator {
            let operand = self.parse_unary()?;
            Ok(Expression::Unary {
                operator,
                operand: Box::new(operand),
            })
        } else {
            self.parse_primary()
        }
    }

    fn parse_primary(&mut self) -> Result<Expression, ParseError> {
        let token = self.advance().clone();
        match token.kind {
            TokenKind::Integer(value) => Ok(Expression::Integer(value)),
            TokenKind::Float(value) => Ok(Expression::Float(value)),
            TokenKind::String(value) => Ok(Expression::String(value)),
            TokenKind::True => Ok(Expression::Boolean(true)),
            TokenKind::False => Ok(Expression::Boolean(false)),
            TokenKind::Identifier(name) => {
                let mut callee = Expression::Name(name);
                while self.matches(&TokenKind::Dot) {
                    let field = self.consume_member_name("expected a field name after `.`")?;
                    callee = Expression::Field {
                        target: Box::new(callee),
                        name: field,
                    };
                }
                let arguments = self.parse_call_arguments()?;
                if arguments.is_empty() {
                    if self.is_known_zero_argument_function(&callee) {
                        Ok(Expression::Call {
                            callee: Box::new(callee),
                            arguments,
                        })
                    } else {
                        Ok(callee)
                    }
                } else {
                    Ok(Expression::Call {
                        callee: Box::new(callee),
                        arguments,
                    })
                }
            }
            TokenKind::LeftBracket => self.parse_collection(),
            _ => Err(ParseError {
                message: format!("expected an expression, found {:?}", token.kind),
                position: token.position,
            }),
        }
    }

    fn is_known_zero_argument_function(&self, expression: &Expression) -> bool {
        match expression {
            Expression::Name(name) => self.function_names.contains(name),
            Expression::Field { target, .. } => match target.as_ref() {
                Expression::Name(module) => {
                    self.module_names.contains(module)
                        || matches!(
                            module.as_str(),
                            "io" | "fs" | "text" | "collections" | "convert" | "math" | "sys"
                        )
                }
                _ => false,
            },
            _ => false,
        }
    }

    fn parse_collection(&mut self) -> Result<Expression, ParseError> {
        if self.matches(&TokenKind::RightBracket) {
            return Ok(Expression::List(Vec::new()));
        }

        if matches!(self.peek().kind, TokenKind::String(_)) && self.peek_next_is(&TokenKind::Colon)
        {
            let key = self.consume_string("map keys must be string literals")?;
            self.advance();
            let mut keys = HashSet::from([key.clone()]);
            let mut entries = vec![(key, self.parse_collection_value()?)];
            while self.matches(&TokenKind::Comma) {
                if self.check(&TokenKind::RightBracket) {
                    break;
                }
                let key = self.consume_string("map keys must be string literals")?;
                if !keys.insert(key.clone()) {
                    return self.error_previous("duplicate map key");
                }
                self.consume(&TokenKind::Colon, "expected `:` after map key")?;
                entries.push((key, self.parse_collection_value()?));
            }
            self.consume(&TokenKind::RightBracket, "expected `]` after map literal")?;
            return Ok(Expression::Map(entries));
        }

        let mut items = vec![self.parse_collection_value()?];
        while self.matches(&TokenKind::Comma) {
            if self.check(&TokenKind::RightBracket) {
                break;
            }
            items.push(self.parse_collection_value()?);
        }
        self.consume(&TokenKind::RightBracket, "expected `]` after list literal")?;
        Ok(Expression::List(items))
    }

    fn parse_collection_value(&mut self) -> Result<Expression, ParseError> {
        let value = self.parse_binary(0)?;
        if self.check(&TokenKind::Arrow) || self.check(&TokenKind::Pipe) {
            return self.error_here("collection literal values cannot contain pipelines");
        }
        Ok(value)
    }

    fn current_binary_operator(&self) -> Option<(BinaryOperator, u8)> {
        match self.peek().kind {
            TokenKind::Or => Some((BinaryOperator::Or, 1)),
            TokenKind::And => Some((BinaryOperator::And, 2)),
            TokenKind::EqualEqual => Some((BinaryOperator::Equal, 3)),
            TokenKind::BangEqual => Some((BinaryOperator::NotEqual, 3)),
            TokenKind::Less => Some((BinaryOperator::Less, 3)),
            TokenKind::LessEqual => Some((BinaryOperator::LessEqual, 3)),
            TokenKind::Greater => Some((BinaryOperator::Greater, 3)),
            TokenKind::GreaterEqual => Some((BinaryOperator::GreaterEqual, 3)),
            TokenKind::Plus => Some((BinaryOperator::Add, 4)),
            TokenKind::Minus => Some((BinaryOperator::Subtract, 4)),
            TokenKind::Star => Some((BinaryOperator::Multiply, 5)),
            TokenKind::Slash => Some((BinaryOperator::Divide, 5)),
            TokenKind::Percent => Some((BinaryOperator::Remainder, 5)),
            _ => None,
        }
    }

    fn can_start_atom(&self) -> bool {
        matches!(
            self.peek().kind,
            TokenKind::Identifier(_)
                | TokenKind::Integer(_)
                | TokenKind::Float(_)
                | TokenKind::String(_)
                | TokenKind::True
                | TokenKind::False
                | TokenKind::LeftBracket
        )
    }

    fn consume_line_end(&mut self) -> Result<(), ParseError> {
        self.consume(&TokenKind::Newline, "expected the end of the line")?;
        Ok(())
    }

    fn consume_identifier(&mut self, message: &str) -> Result<String, ParseError> {
        match self.advance().clone() {
            Token {
                kind: TokenKind::Identifier(name),
                ..
            } => Ok(name),
            token => Err(ParseError {
                message: message.to_owned(),
                position: token.position,
            }),
        }
    }

    fn consume_member_name(&mut self, message: &str) -> Result<String, ParseError> {
        match self.advance().clone() {
            Token {
                kind: TokenKind::Identifier(name),
                ..
            } => Ok(name),
            Token {
                kind: TokenKind::Fail,
                ..
            } => Ok("fail".to_owned()),
            token => Err(ParseError {
                message: message.to_owned(),
                position: token.position,
            }),
        }
    }

    fn consume_string(&mut self, message: &str) -> Result<String, ParseError> {
        match self.advance().clone() {
            Token {
                kind: TokenKind::String(value),
                ..
            } => value.static_value().ok_or_else(|| ParseError {
                message: "map keys cannot contain interpolation".to_owned(),
                position: self
                    .current
                    .checked_sub(1)
                    .and_then(|index| self.tokens.get(index))
                    .map_or(self.peek().position, |token| token.position),
            }),
            token => Err(ParseError {
                message: message.to_owned(),
                position: token.position,
            }),
        }
    }

    fn consume(&mut self, expected: &TokenKind, message: &str) -> Result<(), ParseError> {
        if self.matches(expected) {
            Ok(())
        } else {
            self.error_here(message)
        }
    }

    fn matches(&mut self, expected: &TokenKind) -> bool {
        if self.check(expected) {
            self.advance();
            true
        } else {
            false
        }
    }

    fn check(&self, expected: &TokenKind) -> bool {
        std::mem::discriminant(&self.peek().kind) == std::mem::discriminant(expected)
    }

    fn check_identifier(&self) -> bool {
        matches!(self.peek().kind, TokenKind::Identifier(_))
    }

    fn peek_next_is(&self, kind: &TokenKind) -> bool {
        self.tokens.get(self.current + 1).is_some_and(|token| {
            std::mem::discriminant(&token.kind) == std::mem::discriminant(kind)
        })
    }

    fn is_at_end(&self) -> bool {
        self.check(&TokenKind::Eof)
    }

    fn peek(&self) -> &Token {
        self.tokens
            .get(self.current)
            .or_else(|| self.tokens.last())
            .expect("lexer always emits an EOF token")
    }

    fn advance(&mut self) -> &Token {
        if !self.is_at_end() {
            self.current += 1;
            &self.tokens[self.current - 1]
        } else {
            self.peek()
        }
    }

    fn error_here<T>(&self, message: &str) -> Result<T, ParseError> {
        Err(ParseError {
            message: message.to_owned(),
            position: self.peek().position,
        })
    }

    fn error_previous<T>(&self, message: &str) -> Result<T, ParseError> {
        let position = self
            .current
            .checked_sub(1)
            .and_then(|index| self.tokens.get(index))
            .map_or(self.peek().position, |token| token.position);
        Err(ParseError {
            message: message.to_owned(),
            position,
        })
    }
}

impl LoopKind {
    fn each(collection: Expression, item: String) -> Self {
        Self::Each {
            collection: Box::new(collection),
            item,
        }
    }
}
