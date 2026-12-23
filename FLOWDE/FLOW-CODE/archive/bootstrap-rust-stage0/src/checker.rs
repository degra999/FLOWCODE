use std::collections::{HashMap, HashSet};
use std::error::Error;
use std::fmt;

use crate::lexer::{Position, StringPart};
use crate::parser::{
    BinaryOperator, Expression, FunctionDecl, LoopKind, Module, OptionResultOperation,
    PipelineStage, Statement, TypeRef, UnaryOperator,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeError {
    pub message: String,
    pub position: Position,
}

impl fmt::Display for TypeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} at {}:{}",
            self.message, self.position.line, self.position.column
        )
    }
}

impl Error for TypeError {}

fn constant_integer(expression: &Expression) -> Result<Option<i64>, &'static str> {
    match expression {
        Expression::Integer(value) => Ok(Some(*value)),
        Expression::Unary {
            operator: UnaryOperator::Negate,
            operand,
        } => match constant_integer(operand)? {
            Some(value) => value
                .checked_neg()
                .map(Some)
                .ok_or("integer overflow in constant expression"),
            None => Ok(None),
        },
        Expression::Binary {
            left,
            operator,
            right,
        } => {
            let Some(left) = constant_integer(left)? else {
                return Ok(None);
            };
            let Some(right) = constant_integer(right)? else {
                return Ok(None);
            };
            let value = match operator {
                BinaryOperator::Add => left.checked_add(right),
                BinaryOperator::Subtract => left.checked_sub(right),
                BinaryOperator::Multiply => left.checked_mul(right),
                BinaryOperator::Divide | BinaryOperator::Remainder if right == 0 => {
                    return Err("integer division by zero in constant expression");
                }
                BinaryOperator::Divide => left.checked_div(right),
                BinaryOperator::Remainder => left.checked_rem(right),
                _ => return Ok(None),
            };
            value
                .map(Some)
                .ok_or("integer overflow in constant expression")
        }
        _ => Ok(None),
    }
}

fn constant_boolean(expression: &Expression) -> Option<bool> {
    match expression {
        Expression::Boolean(value) => Some(*value),
        Expression::Unary {
            operator: UnaryOperator::Not,
            operand,
        } => constant_boolean(operand).map(|value| !value),
        Expression::Binary {
            left,
            operator,
            right,
        } => match operator {
            BinaryOperator::Equal | BinaryOperator::NotEqual => {
                let equal = match (constant_integer(left).ok()?, constant_integer(right).ok()?) {
                    (Some(left), Some(right)) => left == right,
                    _ => {
                        let (Expression::String(left), Expression::String(right)) =
                            (left.as_ref(), right.as_ref())
                        else {
                            return None;
                        };
                        left.static_value()? == right.static_value()?
                    }
                };
                Some(if *operator == BinaryOperator::Equal {
                    equal
                } else {
                    !equal
                })
            }
            BinaryOperator::Less
            | BinaryOperator::LessEqual
            | BinaryOperator::Greater
            | BinaryOperator::GreaterEqual => {
                let (Some(left), Some(right)) =
                    (constant_integer(left).ok()?, constant_integer(right).ok()?)
                else {
                    return None;
                };
                Some(match operator {
                    BinaryOperator::Less => left < right,
                    BinaryOperator::LessEqual => left <= right,
                    BinaryOperator::Greater => left > right,
                    BinaryOperator::GreaterEqual => left >= right,
                    _ => unreachable!(),
                })
            }
            _ => None,
        },
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeWarning {
    pub message: String,
    pub position: Position,
}

impl fmt::Display for TypeWarning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} at {}:{}",
            self.message, self.position.line, self.position.column
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Type {
    Unknown,
    Int,
    Float,
    Bool,
    String,
    Unit,
    List(Box<Type>),
    Set(Box<Type>),
    PriorityQueue(Box<Type>),
    Map(Box<Type>),
    Option(Box<Type>),
    Result(Box<Type>, Box<Type>),
    Struct(String),
}

impl Type {
    pub(crate) fn from_ref(reference: &TypeRef) -> Result<Self, String> {
        let arity = reference.arguments.len();
        match reference.name.as_str() {
            "int" if arity == 0 => Ok(Self::Int),
            "float" if arity == 0 => Ok(Self::Float),
            "bool" if arity == 0 => Ok(Self::Bool),
            "string" if arity == 0 => Ok(Self::String),
            "unit" if arity == 0 => Ok(Self::Unit),
            "list" if arity == 1 => Ok(Self::List(Box::new(Self::from_ref(
                &reference.arguments[0],
            )?))),
            "Set" if arity == 1 => {
                let element = Self::from_ref(&reference.arguments[0])?;
                Ok(Self::Set(Box::new(element)))
            }
            "PriorityQueue" if arity == 1 => {
                let element = Self::from_ref(&reference.arguments[0])?;
                if !matches!(&element, Self::Int | Self::String) {
                    return Err("PriorityQueue element type must be int or string".to_owned());
                }
                Ok(Self::PriorityQueue(Box::new(element)))
            }
            "map"
                if arity == 2
                    && reference.arguments[0].name == "string"
                    && reference.arguments[0].arguments.is_empty() =>
            {
                Ok(Self::Map(Box::new(Self::from_ref(
                    &reference.arguments[1],
                )?)))
            }
            "Option" if arity == 1 => Ok(Self::Option(Box::new(Self::from_ref(
                &reference.arguments[0],
            )?))),
            "Result" if arity == 2 => Ok(Self::Result(
                Box::new(Self::from_ref(&reference.arguments[0])?),
                Box::new(Self::from_ref(&reference.arguments[1])?),
            )),
            name if arity == 0 && name.starts_with('#') => Ok(Self::Struct(name[1..].to_owned())),
            name if arity == 0 && Self::is_builtin_nominal(name) => {
                Ok(Self::Struct(name.to_owned()))
            }
            _ => Err(format!("invalid type `{}`", reference.name)),
        }
    }

    fn is_builtin_nominal(name: &str) -> bool {
        matches!(
            name,
            "IoError"
                | "BoundsError"
                | "ParseError"
                | "OverflowError"
                | "MathError"
                | "RangeError"
                | "CapacityError"
                | "ProcessError"
                | "CapabilityDenied"
                | "ProcessOutput"
                | "FileMetadata"
        )
    }

    fn display_name(&self) -> String {
        match self {
            Self::Unknown => "an inferred type".to_owned(),
            Self::Int => "int".to_owned(),
            Self::Float => "float".to_owned(),
            Self::Bool => "bool".to_owned(),
            Self::String => "string".to_owned(),
            Self::Unit => "unit".to_owned(),
            Self::List(element) => format!("list<{}>", element.display_name()),
            Self::Set(element) => format!("Set<{}>", element.display_name()),
            Self::PriorityQueue(element) => {
                format!("PriorityQueue<{}>", element.display_name())
            }
            Self::Map(value) => format!("map<string, {}>", value.display_name()),
            Self::Option(value) => format!("Option<{}>", value.display_name()),
            Self::Result(value, error) => {
                format!("Result<{}, {}>", value.display_name(), error.display_name())
            }
            Self::Struct(name) => format!("#{name}"),
        }
    }

    fn is_numeric(&self) -> bool {
        matches!(self, Self::Int | Self::Float)
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Binding {
    pub(crate) ty: Type,
    pub(crate) mutable: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct FunctionSignature {
    pub(crate) parameters: Vec<Type>,
    pub(crate) return_type: Type,
}

pub fn check(module: &Module) -> Result<(), TypeError> {
    check_with_warnings(module).map(|_| ())
}

pub fn check_with_warnings(module: &Module) -> Result<Vec<TypeWarning>, TypeError> {
    Checker::new(module)?.check_module()
}

pub(crate) fn resolve_module_types(module: &Module) -> Result<Checker<'_>, TypeError> {
    let mut checker = Checker::new(module)?;
    checker.validate_and_unify()?;
    Ok(checker)
}

pub(crate) struct Checker<'a> {
    module: &'a Module,
    imports: HashSet<&'a str>,
    pub(crate) structs: HashMap<&'a str, &'a crate::parser::StructDecl>,
    pub(crate) enums: HashMap<&'a str, &'a crate::parser::EnumDecl>,
    pub(crate) functions: HashMap<&'a str, FunctionSignature>,
}

impl<'a> Checker<'a> {
    fn new(module: &'a Module) -> Result<Self, TypeError> {
        let imports = module
            .imports
            .iter()
            .map(|import| import.module.as_str())
            .collect();
        let structs: HashMap<_, _> = module
            .structs
            .iter()
            .map(|declaration| (declaration.name.as_str(), declaration))
            .collect();
        let enums: HashMap<_, _> = module
            .enums
            .iter()
            .map(|declaration| (declaration.name.as_str(), declaration))
            .collect();
        let mut functions = HashMap::new();
        for function in &module.functions {
            let parameters = function
                .parameters
                .iter()
                .map(|parameter| {
                    Type::from_ref(&parameter.ty).map_err(|message| TypeError {
                        message,
                        position: parameter.ty.position,
                    })
                })
                .collect::<Result<Vec<_>, _>>()?;
            functions.insert(
                function.name.as_str(),
                FunctionSignature {
                    parameters,
                    return_type: Type::Unknown,
                },
            );
        }
        Ok(Self {
            module,
            imports,
            structs,
            enums,
            functions,
        })
    }

    fn check_module(mut self) -> Result<Vec<TypeWarning>, TypeError> {
        self.validate_and_unify()?;
        Ok(self.collect_warnings())
    }

    fn validate_and_unify(&mut self) -> Result<(), TypeError> {
        self.validate_declared_types()?;
        for _ in 0..=self.module.functions.len() {
            let mut changed = false;
            for function in &self.module.functions {
                let returns = self.check_function_body(function, true)?;
                let inferred = Self::unify_returns(&returns, function)?;
                let signature = self
                    .functions
                    .get_mut(function.name.as_str())
                    .expect("all function signatures were registered");
                if signature.return_type == Type::Unknown && inferred != Type::Unknown {
                    signature.return_type = inferred;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }

        let main_functions: Vec<_> = self
            .module
            .functions
            .iter()
            .filter(|function| function.name == "main")
            .collect();
        if main_functions.len() != 1 {
            return Err(self.module_error("module must declare exactly one `@main` function"));
        }

        for function in &self.module.functions {
            let signature = self
                .functions
                .get(function.name.as_str())
                .expect("all function signatures were registered");
            if signature.return_type == Type::Unknown {
                return Err(self.function_error(
                    function,
                    format!(
                        "cannot infer the return type of function `{}`",
                        function.name
                    ),
                ));
            }
            let returns = self.check_function_body(function, false)?;
            self.validate_constant_hazards(function)?;
            let inferred = Self::unify_returns(&returns, function)?;
            if inferred != Type::Unknown && inferred != signature.return_type {
                return Err(self.function_error(
                    function,
                    format!(
                        "function `{}` returns {}, but its inferred return type is {}",
                        function.name,
                        inferred.display_name(),
                        signature.return_type.display_name()
                    ),
                ));
            }
        }

        let main = main_functions[0];
        let signature = self.functions.get("main").expect("main signature exists");
        if !signature.parameters.is_empty() {
            return Err(self.function_error(main, "`@main` must not have parameters"));
        }
        if signature.return_type != Type::Unit {
            return Err(self.function_error(main, "`@main` must have return type `unit`"));
        }
        Ok(())
    }

    fn collect_warnings(&self) -> Vec<TypeWarning> {
        let mut warnings = Vec::new();
        let function_return_values: HashMap<_, _> = self
            .functions
            .iter()
            .map(|(name, signature)| ((*name).to_owned(), signature.return_type != Type::Unit))
            .collect();
        for function in &self.module.functions {
            let mut analyzer = WarningAnalyzer::new(function_return_values.clone());
            let mut visible = HashSet::new();
            for parameter in &function.parameters {
                analyzer.declare(&parameter.name, parameter.ty.position);
                visible.insert(parameter.name.clone());
            }
            analyzer.statements(&function.body, &mut visible);
            warnings.extend(analyzer.finish());
        }
        warnings
    }

    fn validate_declared_types(&self) -> Result<(), TypeError> {
        for declaration in &self.module.structs {
            for field in &declaration.fields {
                self.validate_type_ref(&field.ty)?;
            }
        }
        for declaration in &self.module.enums {
            for variant in &declaration.variants {
                for field in &variant.fields {
                    self.validate_type_ref(&field.ty)?;
                }
            }
        }
        for function in &self.module.functions {
            for parameter in &function.parameters {
                self.validate_type_ref(&parameter.ty)?;
            }
        }
        Ok(())
    }

    fn validate_constant_hazards(&self, function: &FunctionDecl) -> Result<(), TypeError> {
        self.validate_constant_statements(&function.body)
    }

    fn validate_constant_statements(&self, statements: &[Statement]) -> Result<(), TypeError> {
        for statement in statements {
            match statement {
                Statement::Expression {
                    expression,
                    position,
                } => self.validate_constant_expression(expression, *position)?,
                Statement::If {
                    condition,
                    yes,
                    no,
                    position,
                } => {
                    self.validate_constant_expression(condition, *position)?;
                    self.validate_constant_statements(yes)?;
                    self.validate_constant_statements(no)?;
                }
                Statement::Loop {
                    kind,
                    body,
                    position,
                } => {
                    match kind {
                        LoopKind::Expression(expression) => {
                            self.validate_constant_expression(expression, *position)?;
                        }
                        LoopKind::Each { collection, .. } => {
                            self.validate_constant_expression(collection, *position)?;
                        }
                    }
                    self.validate_constant_statements(body)?;
                }
                Statement::Match {
                    target,
                    arms,
                    position,
                } => {
                    self.validate_constant_expression(target, *position)?;
                    for arm in arms {
                        self.validate_constant_statements(&arm.body)?;
                    }
                }
                Statement::Stop { .. } | Statement::Next { .. } => {}
            }
        }
        Ok(())
    }

    fn validate_constant_expression(
        &self,
        expression: &Expression,
        position: Position,
    ) -> Result<(), TypeError> {
        match expression {
            Expression::Unary { operand, .. } => {
                self.validate_constant_expression(operand, position)?;
            }
            Expression::Field { target, .. } => {
                self.validate_constant_expression(target, position)?;
            }
            Expression::List(items) => {
                for item in items {
                    self.validate_constant_expression(item, position)?;
                }
            }
            Expression::Map(entries) => {
                for (_, value) in entries {
                    self.validate_constant_expression(value, position)?;
                }
            }
            Expression::Call { callee, arguments } => {
                self.validate_constant_expression(callee, position)?;
                for argument in arguments {
                    self.validate_constant_expression(argument, position)?;
                }
            }
            Expression::Binary {
                left,
                operator,
                right,
            } => {
                self.validate_constant_expression(left, position)?;
                let short_circuited = match operator {
                    BinaryOperator::And => constant_boolean(left) == Some(false),
                    BinaryOperator::Or => constant_boolean(left) == Some(true),
                    _ => false,
                };
                if !short_circuited {
                    self.validate_constant_expression(right, position)?;
                }
            }
            Expression::Pipeline { input, stages } => {
                self.validate_constant_expression(input, position)?;
                for stage in stages {
                    match stage {
                        PipelineStage::Call { callee, arguments } => {
                            self.validate_constant_expression(callee, position)?;
                            for argument in arguments {
                                self.validate_constant_expression(argument, position)?;
                            }
                        }
                        PipelineStage::Fallback(fallback) => {
                            self.validate_constant_expression(fallback, position)?;
                        }
                        PipelineStage::FallbackCall { callee, arguments } => {
                            self.validate_constant_expression(callee, position)?;
                            for argument in arguments {
                                self.validate_constant_expression(argument, position)?;
                            }
                        }
                        PipelineStage::OptionResultCall {
                            callee, arguments, ..
                        } => {
                            self.validate_constant_expression(callee, position)?;
                            for argument in arguments {
                                self.validate_constant_expression(argument, position)?;
                            }
                        }
                        PipelineStage::FilterCall { callee, arguments } => {
                            self.validate_constant_expression(callee, position)?;
                            for argument in arguments {
                                self.validate_constant_expression(argument, position)?;
                            }
                        }
                        PipelineStage::FilterMapCall { callee, arguments } => {
                            self.validate_constant_expression(callee, position)?;
                            for argument in arguments {
                                self.validate_constant_expression(argument, position)?;
                            }
                        }
                        PipelineStage::ForEachCall { callee, arguments } => {
                            self.validate_constant_expression(callee, position)?;
                            for argument in arguments {
                                self.validate_constant_expression(argument, position)?;
                            }
                        }
                        PipelineStage::FoldCall {
                            callee,
                            initial,
                            arguments,
                        } => {
                            self.validate_constant_expression(callee, position)?;
                            self.validate_constant_expression(initial, position)?;
                            for argument in arguments {
                                self.validate_constant_expression(argument, position)?;
                            }
                        }
                        PipelineStage::Propagate => {}
                        PipelineStage::Fail { body, .. } => {
                            self.validate_constant_statements(body)?;
                        }
                        PipelineStage::Bind { .. }
                        | PipelineStage::Return
                        | PipelineStage::LoopEach(_) => {}
                    }
                }
            }
            Expression::Integer(_)
            | Expression::Float(_)
            | Expression::String(_)
            | Expression::Boolean(_)
            | Expression::Name(_) => {}
        }

        if let Err(message) = constant_integer(expression) {
            return Err(self.error(position, message));
        }
        Ok(())
    }

    fn validate_type_ref(&self, reference: &TypeRef) -> Result<(), TypeError> {
        let ty =
            Type::from_ref(reference).map_err(|message| self.error(reference.position, message))?;
        for argument in &reference.arguments {
            self.validate_type_ref(argument)?;
        }
        match ty {
            Type::Struct(name)
                if !self.structs.contains_key(name.as_str())
                    && !self.enums.contains_key(name.as_str())
                    && !Type::is_builtin_nominal(name.as_str()) =>
            {
                return Err(self.error(
                    reference.position,
                    format!("unknown structure type `#{name}`"),
                ));
            }
            Type::Set(element) if !self.has_structural_ordering(&element) => {
                return Err(self.error(
                    reference.position,
                    "Set element type must be int, string, or an orderable user struct",
                ));
            }
            _ => {}
        }
        Ok(())
    }

    fn check_function_body(
        &self,
        function: &FunctionDecl,
        allow_unknown: bool,
    ) -> Result<Vec<Type>, TypeError> {
        let mut environment = HashMap::new();
        for parameter in &function.parameters {
            let ty = Type::from_ref(&parameter.ty)
                .map_err(|message| self.error(parameter.ty.position, message))?;
            environment.insert(parameter.name.clone(), Binding { ty, mutable: false });
        }
        let mut returns = Vec::new();
        self.check_statements(
            &function.body,
            &mut environment,
            0,
            None,
            &mut returns,
            function,
            allow_unknown,
        )?;
        self.ensure_resolved_environment(
            &environment,
            Self::first_position(function),
            allow_unknown,
        )?;
        Ok(returns)
    }

    #[allow(clippy::too_many_arguments)]
    fn check_statements(
        &self,
        statements: &[Statement],
        environment: &mut HashMap<String, Binding>,
        loop_depth: usize,
        back_target: Option<&Type>,
        returns: &mut Vec<Type>,
        function: &FunctionDecl,
        allow_unknown: bool,
    ) -> Result<(), TypeError> {
        for statement in statements {
            match statement {
                Statement::Expression {
                    expression,
                    position,
                } => {
                    self.check_expression(
                        expression,
                        environment,
                        *position,
                        back_target,
                        returns,
                        function,
                        allow_unknown,
                    )?;
                }
                Statement::If {
                    condition,
                    yes,
                    no,
                    position,
                } => {
                    let condition_type = self.check_expression(
                        condition,
                        environment,
                        *position,
                        back_target,
                        returns,
                        function,
                        allow_unknown,
                    )?;
                    self.expect_type(&Type::Bool, &condition_type, *position, allow_unknown)?;
                    let mut yes_environment = environment.clone();
                    self.check_statements(
                        yes,
                        &mut yes_environment,
                        loop_depth,
                        back_target,
                        returns,
                        function,
                        allow_unknown,
                    )?;
                    self.ensure_resolved_environment(&yes_environment, *position, allow_unknown)?;
                    let mut no_environment = environment.clone();
                    self.check_statements(
                        no,
                        &mut no_environment,
                        loop_depth,
                        back_target,
                        returns,
                        function,
                        allow_unknown,
                    )?;
                    self.ensure_resolved_environment(&no_environment, *position, allow_unknown)?;
                }
                Statement::Loop {
                    kind,
                    body,
                    position,
                } => {
                    let mut loop_environment = environment.clone();
                    match kind {
                        LoopKind::Expression(expression) => {
                            let loop_type = self.check_expression(
                                expression,
                                environment,
                                *position,
                                back_target,
                                returns,
                                function,
                                allow_unknown,
                            )?;
                            if loop_type != Type::Unknown
                                && loop_type != Type::Bool
                                && loop_type != Type::Int
                            {
                                return Err(self.error(
                                    *position,
                                    format!(
                                        "loop condition must be bool or int, found {}",
                                        loop_type.display_name()
                                    ),
                                ));
                            }
                            if matches!(expression, Expression::Integer(value) if *value < 0) {
                                return Err(self.error(*position, "loop count cannot be negative"));
                            }
                        }
                        LoopKind::Each { collection, item } => {
                            let collection_type = self.check_expression(
                                collection,
                                environment,
                                *position,
                                back_target,
                                returns,
                                function,
                                allow_unknown,
                            )?;
                            let item_type = match collection_type {
                                Type::List(item_type)
                                | Type::Set(item_type)
                                | Type::PriorityQueue(item_type) => *item_type,
                                Type::Unknown => Type::Unknown,
                                found => {
                                    return Err(self.error(
                                        *position,
                                        format!(
                                            "collection loop requires a list or set, found {}",
                                            found.display_name()
                                        ),
                                    ));
                                }
                            };
                            loop_environment.insert(
                                item.clone(),
                                Binding {
                                    ty: item_type,
                                    mutable: false,
                                },
                            );
                        }
                    }
                    self.check_statements(
                        body,
                        &mut loop_environment,
                        loop_depth + 1,
                        back_target,
                        returns,
                        function,
                        allow_unknown,
                    )?;
                    self.ensure_resolved_environment(&loop_environment, *position, allow_unknown)?;
                }
                Statement::Match {
                    target,
                    arms,
                    position,
                } => {
                    let target_type = self.check_expression(
                        target,
                        environment,
                        *position,
                        None,
                        returns,
                        function,
                        allow_unknown,
                    )?;
                    let Type::Struct(enum_name) = target_type else {
                        return Err(self.error(
                            *position,
                            format!(
                                "match target must be an enum type, found {}",
                                target_type.display_name()
                            ),
                        ));
                    };
                    let Some(enum_decl) = self.enums.get(enum_name.as_str()) else {
                        return Err(self.error(
                            *position,
                            format!("match target `#{enum_name}` is not an enum"),
                        ));
                    };
                    let mut covered = HashSet::new();
                    let mut saw_wildcard = false;
                    for arm in arms {
                        if saw_wildcard {
                            return Err(self.error(
                                arm.position,
                                "wildcard match arm `_` must be the last arm",
                            ));
                        }
                        let mut arm_env = environment.clone();
                        match &arm.variant {
                            None => {
                                saw_wildcard = true;
                            }
                            Some(variant_name) => {
                                let Some(variant) =
                                    enum_decl.variants.iter().find(|v| v.name == *variant_name)
                                else {
                                    return Err(self.error(
                                        arm.position,
                                        format!(
                                            "enum `#{enum_name}` has no variant `{variant_name}`"
                                        ),
                                    ));
                                };
                                if !covered.insert(variant_name.as_str()) {
                                    return Err(self.error(
                                        arm.position,
                                        format!(
                                            "duplicate match arm for variant `{enum_name}.{variant_name}`"
                                        ),
                                    ));
                                }
                                if arm.bindings.len() != variant.fields.len() {
                                    return Err(self.error(
                                        arm.position,
                                        format!(
                                            "variant `{enum_name}.{variant_name}` expects {} payload binding(s), found {}",
                                            variant.fields.len(),
                                            arm.bindings.len()
                                        ),
                                    ));
                                }
                                for (binding_name, field) in
                                    arm.bindings.iter().zip(&variant.fields)
                                {
                                    let field_ty = Type::from_ref(&field.ty)
                                        .map_err(|msg| self.error(arm.position, msg))?;
                                    arm_env.insert(
                                        binding_name.clone(),
                                        Binding {
                                            ty: field_ty,
                                            mutable: false,
                                        },
                                    );
                                }
                            }
                        }
                        self.check_statements(
                            &arm.body,
                            &mut arm_env,
                            loop_depth,
                            back_target,
                            returns,
                            function,
                            allow_unknown,
                        )?;
                        self.ensure_resolved_environment(&arm_env, arm.position, allow_unknown)?;
                    }
                    if !saw_wildcard {
                        let missing: Vec<&str> = enum_decl
                            .variants
                            .iter()
                            .filter(|v| !covered.contains(v.name.as_str()))
                            .map(|v| v.name.as_str())
                            .collect();
                        if !missing.is_empty() {
                            return Err(self.error(
                                *position,
                                format!(
                                    "non-exhaustive match on `#{enum_name}`: missing variant(s) {}",
                                    missing.join(", ")
                                ),
                            ));
                        }
                    }
                }
                Statement::Stop { position } | Statement::Next { position } => {
                    if loop_depth == 0 {
                        return Err(self.error(*position, "`stop` and `next` require a loop"));
                    }
                }
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn check_expression(
        &self,
        expression: &Expression,
        environment: &mut HashMap<String, Binding>,
        position: Position,
        back_target: Option<&Type>,
        returns: &mut Vec<Type>,
        function: &FunctionDecl,
        allow_unknown: bool,
    ) -> Result<Type, TypeError> {
        match expression {
            Expression::Integer(_) => Ok(Type::Int),
            Expression::Float(_) => Ok(Type::Float),
            Expression::String(literal) => {
                for part in &literal.parts {
                    if let StringPart::Interpolation(name) = part {
                        let binding = environment.get(name).ok_or_else(|| {
                            self.error(
                                position,
                                format!("unknown variable `{name}` in string interpolation"),
                            )
                        })?;
                        self.require_display(&binding.ty, position, allow_unknown)?;
                    }
                }
                Ok(Type::String)
            }
            Expression::Boolean(_) => Ok(Type::Bool),
            Expression::Name(name) => environment
                .get(name)
                .map(|binding| binding.ty.clone())
                .ok_or_else(|| self.error(position, format!("unknown variable `{name}`"))),
            Expression::Field { target, name } => {
                if let Expression::Name(enum_name) = target.as_ref()
                    && let Some(enum_decl) = self.enums.get(enum_name.as_str())
                {
                    let Some(variant) = enum_decl.variants.iter().find(|v| v.name == *name) else {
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
                    return Ok(Type::Struct((*enum_name).clone()));
                }
                let target_type = self.check_expression(
                    target,
                    environment,
                    position,
                    back_target,
                    returns,
                    function,
                    allow_unknown,
                )?;
                self.field_type(&target_type, name, position)
            }
            Expression::List(items) => {
                let mut element_type = Type::Unknown;
                for item in items {
                    let item_type = self.check_expression(
                        item,
                        environment,
                        position,
                        back_target,
                        returns,
                        function,
                        allow_unknown,
                    )?;
                    if element_type == Type::Unknown {
                        element_type = item_type;
                    } else {
                        element_type =
                            self.merge_types(&element_type, &item_type, position, allow_unknown)?;
                    }
                }
                Ok(Type::List(Box::new(element_type)))
            }
            Expression::Map(entries) => {
                let mut value_type = Type::Unknown;
                for (_, value) in entries {
                    let current_type = self.check_expression(
                        value,
                        environment,
                        position,
                        back_target,
                        returns,
                        function,
                        allow_unknown,
                    )?;
                    if value_type == Type::Unknown {
                        value_type = current_type;
                    } else {
                        value_type =
                            self.merge_types(&value_type, &current_type, position, allow_unknown)?;
                    }
                }
                Ok(Type::Map(Box::new(value_type)))
            }
            Expression::Call { callee, arguments } => {
                if let Expression::Field {
                    target,
                    name: variant_name,
                } = callee.as_ref()
                    && let Expression::Name(enum_name) = target.as_ref()
                    && let Some(enum_decl) = self.enums.get(enum_name.as_str())
                {
                    let Some(variant) = enum_decl.variants.iter().find(|v| v.name == *variant_name)
                    else {
                        return Err(self.error(
                            position,
                            format!("enum `#{enum_name}` has no variant `{variant_name}`"),
                        ));
                    };
                    if arguments.len() != variant.fields.len() {
                        return Err(self.error(
                            position,
                            format!(
                                "enum variant `{enum_name}.{variant_name}` expects {} argument(s), found {}",
                                variant.fields.len(),
                                arguments.len()
                            ),
                        ));
                    }
                    for (argument, field) in arguments.iter().zip(&variant.fields) {
                        let expected =
                            Type::from_ref(&field.ty).map_err(|msg| self.error(position, msg))?;
                        let found = self.check_expression(
                            argument,
                            environment,
                            position,
                            back_target,
                            returns,
                            function,
                            allow_unknown,
                        )?;
                        self.expect_type(&expected, &found, position, allow_unknown)?;
                    }
                    return Ok(Type::Struct((*enum_name).clone()));
                }
                if let Expression::Name(name) = callee.as_ref()
                    && self.structs.contains_key(name.as_str())
                {
                    return self.check_struct_constructor(
                        name,
                        arguments,
                        environment,
                        position,
                        function,
                        allow_unknown,
                    );
                }
                if matches!(callee.as_ref(), Expression::Name(name) if name == "ProcessOutput") {
                    let arguments = arguments
                        .iter()
                        .map(|argument| {
                            self.check_expression(
                                argument,
                                environment,
                                position,
                                back_target,
                                returns,
                                function,
                                allow_unknown,
                            )
                        })
                        .collect::<Result<Vec<_>, _>>()?;
                    self.check_arguments(
                        &[Type::Int, Type::String, Type::String],
                        &arguments,
                        position,
                        allow_unknown,
                    )?;
                    return Ok(Type::Struct("ProcessOutput".to_owned()));
                }
                let argument_types = arguments
                    .iter()
                    .map(|argument| {
                        self.check_expression(
                            argument,
                            environment,
                            position,
                            back_target,
                            returns,
                            function,
                            allow_unknown,
                        )
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                self.check_call(callee, &argument_types, position, allow_unknown)
            }
            Expression::Unary { operator, operand } => {
                let operand_type = self.check_expression(
                    operand,
                    environment,
                    position,
                    back_target,
                    returns,
                    function,
                    allow_unknown,
                )?;
                match operator {
                    UnaryOperator::Negate
                        if operand_type.is_numeric() || operand_type == Type::Unknown =>
                    {
                        Ok(operand_type)
                    }
                    UnaryOperator::Not
                        if operand_type == Type::Bool || operand_type == Type::Unknown =>
                    {
                        Ok(Type::Bool)
                    }
                    UnaryOperator::Negate => Err(self.error(
                        position,
                        format!(
                            "unary `-` requires a number, found {}",
                            operand_type.display_name()
                        ),
                    )),
                    UnaryOperator::Not => Err(self.error(
                        position,
                        format!("`not` requires bool, found {}", operand_type.display_name()),
                    )),
                }
            }
            Expression::Binary {
                left,
                operator,
                right,
            } => {
                let left_type = self.check_expression(
                    left,
                    environment,
                    position,
                    back_target,
                    returns,
                    function,
                    allow_unknown,
                )?;
                let right_type = self.check_expression(
                    right,
                    environment,
                    position,
                    back_target,
                    returns,
                    function,
                    allow_unknown,
                )?;
                let result_type =
                    self.check_binary(*operator, &left_type, &right_type, position, allow_unknown)?;
                Ok(result_type)
            }
            Expression::Pipeline { input, stages } => {
                let mut value_type = self.check_expression(
                    input,
                    environment,
                    position,
                    back_target,
                    returns,
                    function,
                    allow_unknown,
                )?;
                for (index, stage) in stages.iter().enumerate() {
                    value_type = match stage {
                        PipelineStage::Call { callee, arguments } => {
                            let mut argument_types = vec![value_type];
                            for argument in arguments {
                                argument_types.push(self.check_expression(
                                    argument,
                                    environment,
                                    position,
                                    back_target,
                                    returns,
                                    function,
                                    allow_unknown,
                                )?);
                            }
                            self.check_call(callee, &argument_types, position, allow_unknown)?
                        }
                        PipelineStage::Bind { name, mutable } => {
                            if let Some(binding) = environment.get_mut(name) {
                                if *mutable {
                                    return Err(self.error(
                                        position,
                                        "`set` can only be used when declaring a mutable variable",
                                    ));
                                }
                                if !binding.mutable {
                                    return Err(self.error(
                                        position,
                                        format!("cannot reassign immutable variable `{name}`"),
                                    ));
                                }
                                binding.ty = self.merge_types(
                                    &binding.ty,
                                    &value_type,
                                    position,
                                    allow_unknown,
                                )?;
                            } else {
                                environment.insert(
                                    name.clone(),
                                    Binding {
                                        ty: value_type.clone(),
                                        mutable: *mutable,
                                    },
                                );
                            }
                            Type::Unit
                        }
                        PipelineStage::Return => {
                            if index + 1 != stages.len() {
                                return Err(
                                    self.error(position, "`back` must be the final pipeline stage")
                                );
                            }
                            if let Some(target) = back_target {
                                self.expect_type(target, &value_type, position, allow_unknown)?;
                            }
                            returns.push(value_type.clone());
                            Type::Unit
                        }
                        PipelineStage::Fallback(fallback) => {
                            let fallback_type = self.check_expression(
                                fallback,
                                environment,
                                position,
                                back_target,
                                returns,
                                function,
                                allow_unknown,
                            )?;
                            match &value_type {
                                Type::Option(success) => self.merge_types(
                                    success,
                                    &fallback_type,
                                    position,
                                    allow_unknown,
                                )?,
                                Type::Result(success, _) => self.merge_types(
                                    success,
                                    &fallback_type,
                                    position,
                                    allow_unknown,
                                )?,
                                Type::Unknown => Type::Unknown,
                                found => {
                                    return Err(self.error(
                                        position,
                                        format!(
                                            "fallback requires Option or Result, found {}",
                                            found.display_name()
                                        ),
                                    ));
                                }
                            }
                        }
                        PipelineStage::FallbackCall { callee, arguments } => {
                            let mut argument_types = Vec::with_capacity(arguments.len());
                            for argument in arguments {
                                argument_types.push(self.check_expression(
                                    argument,
                                    environment,
                                    position,
                                    back_target,
                                    returns,
                                    function,
                                    allow_unknown,
                                )?);
                            }
                            let fallback_type =
                                self.check_call(callee, &argument_types, position, allow_unknown)?;
                            match &value_type {
                                Type::Option(success) | Type::Result(success, _) => self
                                    .merge_types(
                                        success,
                                        &fallback_type,
                                        position,
                                        allow_unknown,
                                    )?,
                                Type::Unknown => Type::Unknown,
                                found => {
                                    return Err(self.error(
                                        position,
                                        format!(
                                            "fallback requires Option or Result, found {}",
                                            found.display_name()
                                        ),
                                    ));
                                }
                            }
                        }
                        PipelineStage::OptionResultCall {
                            operation,
                            callee,
                            arguments,
                        } => {
                            let (callback_input, callback_type) = match (operation, &value_type) {
                                (
                                    OptionResultOperation::Map,
                                    Type::Option(success) | Type::Result(success, _),
                                ) => (success.as_ref().clone(), None),
                                (OptionResultOperation::Map, Type::List(element)) => {
                                    (element.as_ref().clone(), None)
                                }
                                (OptionResultOperation::MapError, Type::Result(success, error)) => {
                                    (error.as_ref().clone(), Some(success.as_ref().clone()))
                                }
                                (
                                    OptionResultOperation::AndThen,
                                    Type::Option(success) | Type::Result(success, _),
                                ) => (success.as_ref().clone(), None),
                                (OptionResultOperation::MapError, Type::Unknown)
                                | (OptionResultOperation::Map, Type::Unknown)
                                | (OptionResultOperation::AndThen, Type::Unknown)
                                    if allow_unknown =>
                                {
                                    (Type::Unknown, None)
                                }
                                (_, found) => {
                                    let requirement = if *operation == OptionResultOperation::Map {
                                        "map callback requires list, Option, or Result"
                                    } else {
                                        "Option/Result callback requires a matching wrapper"
                                    };
                                    return Err(self.error(
                                        position,
                                        format!("{requirement}, found {}", found.display_name()),
                                    ));
                                }
                            };
                            let mut callback_arguments = vec![callback_input];
                            for argument in arguments {
                                callback_arguments.push(self.check_expression(
                                    argument,
                                    environment,
                                    position,
                                    back_target,
                                    returns,
                                    function,
                                    allow_unknown,
                                )?);
                            }
                            let mapped_type = self.check_call(
                                callee,
                                &callback_arguments,
                                position,
                                allow_unknown,
                            )?;
                            value_type = match (operation, value_type, callback_type) {
                                (OptionResultOperation::Map, Type::Option(_), _) => {
                                    Type::Option(Box::new(mapped_type))
                                }
                                (OptionResultOperation::Map, Type::Result(_, error), _) => {
                                    Type::Result(Box::new(mapped_type), error)
                                }
                                (OptionResultOperation::Map, Type::List(_), _) => {
                                    Type::List(Box::new(mapped_type))
                                }
                                (
                                    OptionResultOperation::MapError,
                                    Type::Result(_, _),
                                    Some(success),
                                ) => Type::Result(Box::new(success), Box::new(mapped_type)),
                                (OptionResultOperation::AndThen, Type::Option(_), _) => {
                                    let Type::Option(_) = mapped_type else {
                                        return Err(self.error(
                                            position,
                                            "option.and_then callback must return Option<T>",
                                        ));
                                    };
                                    mapped_type
                                }
                                (OptionResultOperation::AndThen, Type::Result(_, error), _) => {
                                    let Type::Result(_, callback_error) = &mapped_type else {
                                        return Err(self.error(
                                            position,
                                            "result.and_then callback must return Result<T, E>",
                                        ));
                                    };
                                    self.expect_type(
                                        &error,
                                        callback_error,
                                        position,
                                        allow_unknown,
                                    )?;
                                    mapped_type
                                }
                                (_, Type::Unknown, _) => Type::Unknown,
                                _ => unreachable!("callback wrapper validated above"),
                            };
                            value_type
                        }
                        PipelineStage::FilterCall { callee, arguments } => {
                            let Type::List(element) = &value_type else {
                                return Err(self.error(
                                    position,
                                    format!(
                                        "filter callback requires list<T>, found {}",
                                        value_type.display_name()
                                    ),
                                ));
                            };
                            let mut callback_arguments = vec![(**element).clone()];
                            for argument in arguments {
                                callback_arguments.push(self.check_expression(
                                    argument,
                                    environment,
                                    position,
                                    back_target,
                                    returns,
                                    function,
                                    allow_unknown,
                                )?);
                            }
                            let predicate_type = self.check_call(
                                callee,
                                &callback_arguments,
                                position,
                                allow_unknown,
                            )?;
                            self.expect_type(
                                &Type::Bool,
                                &predicate_type,
                                position,
                                allow_unknown,
                            )?;
                            value_type
                        }
                        PipelineStage::FilterMapCall { callee, arguments } => {
                            let Type::List(element) = &value_type else {
                                return Err(self.error(
                                    position,
                                    format!(
                                        "filter_map callback requires list<T>, found {}",
                                        value_type.display_name()
                                    ),
                                ));
                            };
                            let mut callback_arguments = vec![(**element).clone()];
                            for argument in arguments {
                                callback_arguments.push(self.check_expression(
                                    argument,
                                    environment,
                                    position,
                                    back_target,
                                    returns,
                                    function,
                                    allow_unknown,
                                )?);
                            }
                            let mapped_type = self.check_call(
                                callee,
                                &callback_arguments,
                                position,
                                allow_unknown,
                            )?;
                            match mapped_type {
                                Type::Option(mapped) => Type::List(mapped),
                                Type::Unknown if allow_unknown => {
                                    Type::List(Box::new(Type::Unknown))
                                }
                                found => {
                                    return Err(self.error(
                                        position,
                                        format!(
                                            "filter_map callback must return Option<T>, found {}",
                                            found.display_name()
                                        ),
                                    ));
                                }
                            }
                        }
                        PipelineStage::ForEachCall { callee, arguments } => {
                            let Type::List(element) = &value_type else {
                                return Err(self.error(
                                    position,
                                    format!(
                                        "for_each callback requires list<T>, found {}",
                                        value_type.display_name()
                                    ),
                                ));
                            };
                            let mut callback_arguments = vec![(**element).clone()];
                            for argument in arguments {
                                callback_arguments.push(self.check_expression(
                                    argument,
                                    environment,
                                    position,
                                    back_target,
                                    returns,
                                    function,
                                    allow_unknown,
                                )?);
                            }
                            let callback_result = self.check_call(
                                callee,
                                &callback_arguments,
                                position,
                                allow_unknown,
                            )?;
                            self.expect_type(
                                &Type::Unit,
                                &callback_result,
                                position,
                                allow_unknown,
                            )?;
                            Type::Unit
                        }
                        PipelineStage::FoldCall {
                            callee,
                            initial,
                            arguments,
                        } => {
                            let Type::List(element) = &value_type else {
                                return Err(self.error(
                                    position,
                                    format!(
                                        "fold callback requires list<T>, found {}",
                                        value_type.display_name()
                                    ),
                                ));
                            };
                            let accumulator = self.check_expression(
                                initial,
                                environment,
                                position,
                                back_target,
                                returns,
                                function,
                                allow_unknown,
                            )?;
                            let mut callback_arguments =
                                vec![accumulator.clone(), (**element).clone()];
                            for argument in arguments {
                                callback_arguments.push(self.check_expression(
                                    argument,
                                    environment,
                                    position,
                                    back_target,
                                    returns,
                                    function,
                                    allow_unknown,
                                )?);
                            }
                            let callback_result = self.check_call(
                                callee,
                                &callback_arguments,
                                position,
                                allow_unknown,
                            )?;
                            self.expect_type(
                                &accumulator,
                                &callback_result,
                                position,
                                allow_unknown,
                            )?;
                            accumulator
                        }
                        PipelineStage::Propagate => {
                            if function.name == "main" {
                                return Err(
                                    self.error(position, "`propagate` cannot be used in `main`")
                                );
                            }
                            value_type = match value_type {
                                Type::Option(success) => {
                                    returns.push(Type::Option(success.clone()));
                                    *success
                                }
                                Type::Result(success, error) => {
                                    returns.push(Type::Result(success.clone(), error));
                                    *success
                                }
                                Type::Unknown if allow_unknown => Type::Unknown,
                                found => {
                                    return Err(self.error(
                                        position,
                                        format!(
                                            "`propagate` requires Option or Result, found {}",
                                            found.display_name()
                                        ),
                                    ));
                                }
                            };
                            value_type
                        }
                        PipelineStage::Fail { error_name, body } => {
                            let Type::Result(success, error_type) = &value_type else {
                                if value_type == Type::Unknown {
                                    continue;
                                }
                                return Err(self.error(
                                    position,
                                    format!(
                                        "`fail` requires Result, found {}",
                                        value_type.display_name()
                                    ),
                                ));
                            };
                            let mut handler_environment = environment.clone();
                            handler_environment.insert(
                                error_name.clone(),
                                Binding {
                                    ty: *error_type.clone(),
                                    mutable: false,
                                },
                            );
                            let mut handler_returns = Vec::new();
                            self.check_statements(
                                body,
                                &mut handler_environment,
                                0,
                                Some(success),
                                &mut handler_returns,
                                function,
                                allow_unknown,
                            )?;
                            self.ensure_resolved_environment(
                                &handler_environment,
                                position,
                                allow_unknown,
                            )?;
                            if handler_returns.is_empty() && !allow_unknown {
                                return Err(self.error(
                                    position,
                                    "a `fail` handler must produce a value with `-> back`",
                                ));
                            }
                            *success.clone()
                        }
                        PipelineStage::LoopEach(_) => {
                            return Err(self.error(
                                position,
                                "collection loops must be used as statement blocks",
                            ));
                        }
                    };
                }
                Ok(value_type)
            }
        }
    }

    fn check_call(
        &self,
        callee: &Expression,
        arguments: &[Type],
        position: Position,
        allow_unknown: bool,
    ) -> Result<Type, TypeError> {
        match callee {
            Expression::Name(name) => {
                let Some(signature) = self.functions.get(name.as_str()) else {
                    return Err(self.error(position, format!("unknown function `{name}`")));
                };
                self.check_arguments(&signature.parameters, arguments, position, allow_unknown)?;
                Ok(signature.return_type.clone())
            }
            Expression::Field { target, name } => {
                let Expression::Name(module_name) = target.as_ref() else {
                    return Err(self.error(position, "function qualifier must be a module name"));
                };
                if !self.imports.contains(module_name.as_str()) {
                    return Err(self.error(
                        position,
                        format!("module `{module_name}` must be imported with `use {module_name}`"),
                    ));
                }
                self.standard_call(module_name, name, arguments, position, allow_unknown)
            }
            _ => Err(self.error(position, "invalid function call target")),
        }
    }

    pub(crate) fn standard_call(
        &self,
        module: &str,
        name: &str,
        arguments: &[Type],
        position: Position,
        allow_unknown: bool,
    ) -> Result<Type, TypeError> {
        let string = Type::String;
        let int = Type::Int;
        let float = Type::Float;
        let bool_type = Type::Bool;
        let signature = match (module, name) {
            ("io", "show") => {
                if arguments.len() != 1 {
                    return Err(self.error(
                        position,
                        format!("expected 1 argument, found {}", arguments.len()),
                    ));
                }
                self.require_display(&arguments[0], position, allow_unknown)?;
                return Ok(Type::Unit);
            }
            ("io", "write") => {
                if arguments.len() != 1 {
                    return Err(self.error(
                        position,
                        format!("expected 1 argument, found {}", arguments.len()),
                    ));
                }
                self.expect_type(&string, &arguments[0], position, allow_unknown)?;
                return Ok(Type::Unit);
            }
            ("io", "show_error") => {
                if arguments.len() != 1 {
                    return Err(self.error(
                        position,
                        format!("expected 1 argument, found {}", arguments.len()),
                    ));
                }
                self.expect_type(&string, &arguments[0], position, allow_unknown)?;
                return Ok(Type::Unit);
            }
            ("debug", "format") if arguments.len() == 1 => return Ok(Type::String),
            ("debug", "print") if arguments.len() == 1 => return Ok(Type::Unit),
            ("debug", "assert") if arguments.len() == 1 => {
                self.expect_type(&bool_type, &arguments[0], position, allow_unknown)?;
                return Ok(Type::Unit);
            }
            ("debug", "fail") => {
                if arguments.len() != 1 {
                    return Err(self.error(
                        position,
                        format!("expected 1 argument, found {}", arguments.len()),
                    ));
                }
                self.expect_type(&string, &arguments[0], position, allow_unknown)?;
                return Ok(Type::Unit);
            }
            ("debug", "todo" | "unimplemented" | "unreachable") if arguments.is_empty() => {
                return Ok(Type::Unit);
            }
            ("io", "flush") if arguments.is_empty() => return Ok(Type::Unit),
            ("io", "ask") => (
                vec![],
                Type::Result(Box::new(string), Box::new(Type::Struct("IoError".into()))),
            ),
            ("fs", "read") => (
                vec![string],
                Type::Result(
                    Box::new(Type::String),
                    Box::new(Type::Struct("IoError".into())),
                ),
            ),
            ("fs", "read_bytes") => (
                vec![Type::String],
                Type::Result(
                    Box::new(Type::List(Box::new(Type::Int))),
                    Box::new(Type::Struct("IoError".into())),
                ),
            ),
            ("fs", "write") => (
                vec![string.clone(), string.clone()],
                Type::Result(
                    Box::new(Type::Unit),
                    Box::new(Type::Struct("IoError".into())),
                ),
            ),
            ("fs", "write_bytes") => (
                vec![Type::List(Box::new(Type::Int)), string.clone()],
                Type::Result(
                    Box::new(Type::Unit),
                    Box::new(Type::Struct("IoError".into())),
                ),
            ),
            ("fs", "exists") => (
                vec![string],
                Type::Result(
                    Box::new(bool_type),
                    Box::new(Type::Struct("IoError".into())),
                ),
            ),
            ("fs", "is_file" | "is_dir") => (
                vec![string.clone()],
                Type::Result(
                    Box::new(bool_type),
                    Box::new(Type::Struct("IoError".into())),
                ),
            ),
            ("fs", "remove") => (
                vec![string],
                Type::Result(
                    Box::new(Type::Unit),
                    Box::new(Type::Struct("IoError".into())),
                ),
            ),
            ("fs", "copy" | "rename") => (
                vec![string.clone(), string],
                Type::Result(
                    Box::new(Type::Unit),
                    Box::new(Type::Struct("IoError".into())),
                ),
            ),
            ("fs", "remove_dir_all" | "create_dir_all") => (
                vec![string],
                Type::Result(
                    Box::new(Type::Unit),
                    Box::new(Type::Struct("IoError".into())),
                ),
            ),
            ("fs", "read_dir") => (
                vec![string],
                Type::Result(
                    Box::new(Type::List(Box::new(Type::String))),
                    Box::new(Type::Struct("IoError".into())),
                ),
            ),
            ("fs", "metadata") => (
                vec![string],
                Type::Result(
                    Box::new(Type::Struct("FileMetadata".into())),
                    Box::new(Type::Struct("IoError".into())),
                ),
            ),
            ("fs", "join") => (vec![string.clone(), string], Type::String),
            ("fs", "parent" | "file_name" | "extension") => {
                (vec![string], Type::Option(Box::new(Type::String)))
            }
            ("text", "trim" | "upper" | "lower") => (vec![string.clone()], Type::String),
            ("text", "append" | "remove_last" | "clear") => (
                if name == "append" {
                    vec![string.clone(), string.clone()]
                } else {
                    vec![string.clone()]
                },
                Type::String,
            ),
            ("text", "byte_length") => (vec![string.clone()], Type::Int),
            ("text", "bytes") => (vec![string.clone()], Type::List(Box::new(Type::Int))),
            ("text", "is_empty" | "contains" | "starts_with" | "ends_with") => (
                if name == "is_empty" {
                    vec![string.clone()]
                } else {
                    vec![string.clone(), string.clone()]
                },
                Type::Bool,
            ),
            ("text", "last") => (vec![string.clone()], Type::Option(Box::new(string.clone()))),
            ("text", "insert") => (
                vec![string.clone(), int.clone(), string.clone()],
                Type::Result(
                    Box::new(string.clone()),
                    Box::new(Type::Struct("BoundsError".into())),
                ),
            ),
            ("text", "remove") => (
                vec![string.clone(), int.clone()],
                Type::Result(
                    Box::new(string.clone()),
                    Box::new(Type::Struct("BoundsError".into())),
                ),
            ),
            ("text", "find") => (
                vec![string.clone(), string.clone()],
                Type::Option(Box::new(Type::Int)),
            ),
            ("text", "split") => (
                vec![string.clone(), string.clone()],
                Type::List(Box::new(Type::String)),
            ),
            ("text", "join") => (
                vec![Type::List(Box::new(Type::String)), string.clone()],
                Type::String,
            ),
            ("text", "replace") => (
                vec![string.clone(), string.clone(), string.clone()],
                Type::String,
            ),
            ("collections", "last") if arguments.len() == 1 => {
                let Type::List(element) = &arguments[0] else {
                    return Err(self.error(position, "collections.last expects list<T>"));
                };
                return Ok(Type::Option(element.clone()));
            }
            ("collections", "list_new") if arguments.is_empty() => {
                return Ok(Type::List(Box::new(Type::Unknown)));
            }
            ("collections", "list_with_capacity") if arguments.len() == 1 => {
                self.expect_type(&Type::Int, &arguments[0], position, allow_unknown)?;
                return Ok(Type::Result(
                    Box::new(Type::List(Box::new(Type::Unknown))),
                    Box::new(Type::Struct("CapacityError".into())),
                ));
            }
            ("collections", "remove_first" | "remove_last" | "reverse" | "dedup")
                if arguments.len() == 1 =>
            {
                let Type::List(element) = &arguments[0] else {
                    return Err(self.error(position, format!("collections.{name} expects list<T>")));
                };
                return Ok(Type::List(element.clone()));
            }
            ("collections", "clear") if arguments.len() == 1 => match &arguments[0] {
                Type::List(element) => return Ok(Type::List(element.clone())),
                Type::Set(element) => return Ok(Type::Set(element.clone())),
                Type::PriorityQueue(element) => {
                    return Ok(Type::PriorityQueue(element.clone()));
                }
                Type::Map(value) => return Ok(Type::Map(value.clone())),
                _ => {
                    return Err(self.error(
                        position,
                        "collections.clear expects list, set, priority queue, or map",
                    ));
                }
            },
            ("collections", "contains") if arguments.len() == 2 => {
                let Type::List(element) = &arguments[0] else {
                    return Err(self.error(position, "collections.contains expects list<T> and T"));
                };
                self.merge_types(element, &arguments[1], position, allow_unknown)?;
                return Ok(Type::Bool);
            }
            ("collections", "find" | "index_of") if arguments.len() == 2 => {
                let Type::List(element) = &arguments[0] else {
                    return Err(self.error(
                        position,
                        format!("collections.{name} expects list<T> and T"),
                    ));
                };
                let element = self.merge_types(element, &arguments[1], position, allow_unknown)?;
                return Ok(if name == "find" {
                    Type::Option(Box::new(element))
                } else {
                    Type::Option(Box::new(Type::Int))
                });
            }
            ("collections", "insert") if arguments.len() == 3 => {
                let Type::List(element) = &arguments[0] else {
                    return Err(
                        self.error(position, "collections.insert expects list<T>, int, and T")
                    );
                };
                self.expect_type(&Type::Int, &arguments[1], position, allow_unknown)?;
                let element = self.merge_types(element, &arguments[2], position, allow_unknown)?;
                return Ok(Type::Result(
                    Box::new(Type::List(Box::new(element))),
                    Box::new(Type::Struct("BoundsError".into())),
                ));
            }
            ("collections", "prepend") if arguments.len() == 2 => {
                let Type::List(element) = &arguments[0] else {
                    return Err(self.error(position, "collections.prepend expects list<T> and T"));
                };
                let element = self.merge_types(element, &arguments[1], position, allow_unknown)?;
                return Ok(Type::List(Box::new(element)));
            }
            ("collections", "extend") if arguments.len() == 2 => {
                let (Type::List(left), Type::List(right)) = (&arguments[0], &arguments[1]) else {
                    return Err(self.error(
                        position,
                        "collections.extend expects two lists with matching element types",
                    ));
                };
                let element = self.merge_types(left, right, position, allow_unknown)?;
                return Ok(Type::List(Box::new(element)));
            }
            ("collections", "flatten") if arguments.len() == 1 => {
                let Type::List(inner) = &arguments[0] else {
                    return Err(self.error(position, "collections.flatten expects list<list<T>>"));
                };
                let Type::List(element) = inner.as_ref() else {
                    return Err(self.error(position, "collections.flatten expects list<list<T>>"));
                };
                return Ok(Type::List(element.clone()));
            }
            ("collections", "swap_remove") if arguments.len() == 2 => {
                let Type::List(element) = &arguments[0] else {
                    return Err(
                        self.error(position, "collections.swap_remove expects list<T> and int")
                    );
                };
                self.expect_type(&Type::Int, &arguments[1], position, allow_unknown)?;
                return Ok(Type::Result(
                    Box::new(Type::List(element.clone())),
                    Box::new(Type::Struct("BoundsError".into())),
                ));
            }
            ("collections", "take" | "skip") if arguments.len() == 2 => {
                let Type::List(element) = &arguments[0] else {
                    return Err(self.error(
                        position,
                        format!("collections.{name} expects list<T> and int"),
                    ));
                };
                self.expect_type(&Type::Int, &arguments[1], position, allow_unknown)?;
                return Ok(Type::Result(
                    Box::new(Type::List(element.clone())),
                    Box::new(Type::Struct("BoundsError".into())),
                ));
            }
            ("collections", "chunks" | "windows") if arguments.len() == 2 => {
                let Type::List(element) = &arguments[0] else {
                    return Err(self.error(
                        position,
                        format!("collections.{name} expects list<T> and int"),
                    ));
                };
                self.expect_type(&Type::Int, &arguments[1], position, allow_unknown)?;
                return Ok(Type::Result(
                    Box::new(Type::List(Box::new(Type::List(element.clone())))),
                    Box::new(Type::Struct("BoundsError".into())),
                ));
            }
            ("collections", "split_at") if arguments.len() == 2 => {
                let Type::List(element) = &arguments[0] else {
                    return Err(
                        self.error(position, "collections.split_at expects list<T> and int")
                    );
                };
                self.expect_type(&Type::Int, &arguments[1], position, allow_unknown)?;
                return Ok(Type::Result(
                    Box::new(Type::List(Box::new(Type::List(element.clone())))),
                    Box::new(Type::Struct("BoundsError".into())),
                ));
            }
            ("collections", "binary_search") if arguments.len() == 2 => {
                let Type::List(element) = &arguments[0] else {
                    return Err(self.error(
                        position,
                        "collections.binary_search expects list<int|string> and an element",
                    ));
                };
                let element = self.merge_types(element, &arguments[1], position, allow_unknown)?;
                if element != Type::Unknown && !matches!(&element, Type::Int | Type::String) {
                    return Err(self.error(
                        position,
                        "collections.binary_search supports int or string elements",
                    ));
                }
                return Ok(Type::Option(Box::new(Type::Int)));
            }
            ("collections", "fill") if arguments.len() == 2 => {
                let Type::List(element) = &arguments[0] else {
                    return Err(self.error(position, "collections.fill expects list<T> and T"));
                };
                let element = self.merge_types(element, &arguments[1], position, allow_unknown)?;
                return Ok(Type::List(Box::new(element)));
            }
            ("collections", "copy") if arguments.len() == 1 => {
                let Type::List(element) = &arguments[0] else {
                    return Err(self.error(position, "collections.copy expects list<T>"));
                };
                return Ok(Type::List(element.clone()));
            }
            ("collections", "at") if arguments.len() == 2 => {
                let Type::List(element) = &arguments[0] else {
                    return Err(self.error(position, "collections.at expects list<T> and int"));
                };
                self.expect_type(&Type::Int, &arguments[1], position, allow_unknown)?;
                return Ok(Type::Option(element.clone()));
            }
            ("collections", "get") if arguments.len() == 2 => {
                let Type::Map(value) = &arguments[0] else {
                    return Err(self.error(
                        position,
                        "collections.get expects map<string, T> and string",
                    ));
                };
                self.expect_type(&Type::String, &arguments[1], position, allow_unknown)?;
                return Ok(Type::Option(value.clone()));
            }
            ("collections", "contains_key") if arguments.len() == 2 => {
                let Type::Map(_) = &arguments[0] else {
                    return Err(self.error(
                        position,
                        "collections.contains_key expects map<string, T> and string",
                    ));
                };
                self.expect_type(&Type::String, &arguments[1], position, allow_unknown)?;
                return Ok(Type::Bool);
            }
            ("collections", "get_or") if arguments.len() == 3 => {
                let Type::Map(value) = &arguments[0] else {
                    return Err(self.error(
                        position,
                        "collections.get_or expects map<string, T>, string, and T",
                    ));
                };
                self.expect_type(&Type::String, &arguments[1], position, allow_unknown)?;
                return self.merge_types(value, &arguments[2], position, allow_unknown);
            }
            ("collections", "keys") if arguments.len() == 1 => {
                match &arguments[0] {
                    Type::Map(_) => {}
                    Type::Unknown if allow_unknown => {}
                    _ => {
                        return Err(self.error(position, "collections.keys expects map<string, T>"));
                    }
                }
                return Ok(Type::List(Box::new(Type::String)));
            }
            ("collections", "values") if arguments.len() == 1 => {
                let value = match &arguments[0] {
                    Type::Map(value) => value.clone(),
                    Type::Unknown if allow_unknown => Box::new(Type::Unknown),
                    _ => {
                        return Err(
                            self.error(position, "collections.values expects map<string, T>")
                        );
                    }
                };
                return Ok(Type::List(value));
            }
            ("collections", "add") if arguments.len() == 2 => {
                let Type::List(element) = &arguments[0] else {
                    return Err(self.error(position, "collections.add expects list<T> and T"));
                };
                let element = self.merge_types(element, &arguments[1], position, allow_unknown)?;
                return Ok(Type::List(Box::new(element)));
            }
            ("collections", "put") if arguments.len() == 3 => {
                let Type::Map(value) = &arguments[0] else {
                    return Err(self.error(
                        position,
                        "collections.put expects map<string, T>, string, and T",
                    ));
                };
                self.expect_type(&Type::String, &arguments[1], position, allow_unknown)?;
                let value = self.merge_types(value, &arguments[2], position, allow_unknown)?;
                return Ok(Type::Map(Box::new(value)));
            }
            ("collections", "drop") if arguments.len() == 2 => match &arguments[0] {
                Type::List(element) => {
                    self.expect_type(&Type::Int, &arguments[1], position, allow_unknown)?;
                    (
                        arguments.to_vec(),
                        Type::Result(
                            Box::new(Type::List(element.clone())),
                            Box::new(Type::Struct("BoundsError".into())),
                        ),
                    )
                }
                Type::Map(value) => {
                    self.expect_type(&Type::String, &arguments[1], position, allow_unknown)?;
                    (arguments.to_vec(), Type::Map(value.clone()))
                }
                _ => return Err(self.error(position, "collections.drop expects a list or map")),
            },
            ("collections", "count") if arguments.len() == 1 => {
                if !matches!(
                    arguments[0],
                    Type::List(_)
                        | Type::Set(_)
                        | Type::PriorityQueue(_)
                        | Type::Map(_)
                        | Type::String
                        | Type::Unknown
                ) {
                    return Err(self.error(
                        position,
                        "collections.count expects list, set, map, or string",
                    ));
                }
                return Ok(Type::Int);
            }
            ("collections", "any" | "all") if arguments.len() == 1 => match &arguments[0] {
                Type::List(element) if **element == Type::Bool => return Ok(Type::Bool),
                Type::List(element) if **element == Type::Unknown && allow_unknown => {
                    return Ok(Type::Bool);
                }
                _ => {
                    return Err(
                        self.error(position, format!("collections.{name} expects list<bool>"))
                    );
                }
            },
            ("collections", "sum" | "product") if arguments.len() == 1 => match &arguments[0] {
                Type::List(element) if **element == Type::Int => {
                    return Ok(Type::Result(
                        Box::new(Type::Int),
                        Box::new(Type::Struct("OverflowError".into())),
                    ));
                }
                Type::List(element) if **element == Type::Unknown && allow_unknown => {
                    return Ok(Type::Unknown);
                }
                Type::List(_) => {
                    return Err(
                        self.error(position, format!("collections.{name} expects list<int>"))
                    );
                }
                _ => {
                    return Err(
                        self.error(position, format!("collections.{name} expects list<int>"))
                    );
                }
            },
            ("collections", "min" | "max") if arguments.len() == 1 => match &arguments[0] {
                Type::List(element) if **element == Type::Int || **element == Type::String => {
                    return Ok(Type::Option(element.clone()));
                }
                Type::List(element) if **element == Type::Unknown && allow_unknown => {
                    return Ok(Type::Option(element.clone()));
                }
                _ => {
                    return Err(self.error(
                        position,
                        format!("collections.{name} expects list<int> or list<string>"),
                    ));
                }
            },
            ("option", "unwrap") if arguments.len() == 1 => {
                let Type::Option(value) = &arguments[0] else {
                    return Err(self.error(position, "option.unwrap expects Option<T>"));
                };
                return Ok((**value).clone());
            }
            ("result", "unwrap") if arguments.len() == 1 => {
                let Type::Result(value, _) = &arguments[0] else {
                    return Err(self.error(position, "result.unwrap expects Result<T, E>"));
                };
                return Ok((**value).clone());
            }
            (
                "option" | "result",
                "unwrap_or_default_int"
                | "unwrap_or_default_float"
                | "unwrap_or_default_bool"
                | "unwrap_or_default_string",
            ) if arguments.len() == 1 => {
                let expected = match name {
                    "unwrap_or_default_int" => Type::Int,
                    "unwrap_or_default_float" => Type::Float,
                    "unwrap_or_default_bool" => Type::Bool,
                    "unwrap_or_default_string" => Type::String,
                    _ => unreachable!("matched default unwrap"),
                };
                let matches_wrapper = match (&arguments[0], module) {
                    (Type::Option(value), "option") => **value == expected,
                    (Type::Result(value, _), "result") => **value == expected,
                    (Type::Unknown, _) if allow_unknown => return Ok(expected),
                    _ => false,
                };
                if !matches_wrapper {
                    return Err(self.error(
                        position,
                        format!("{module}.{name} expects the matching typed wrapper"),
                    ));
                }
                return Ok(expected);
            }
            ("option" | "result", "is_some" | "is_none" | "is_ok" | "is_err")
                if arguments.len() == 1 =>
            {
                let valid = match (module, name, &arguments[0]) {
                    ("option", "is_some" | "is_none", Type::Option(_)) => true,
                    ("result", "is_ok" | "is_err", Type::Result(_, _)) => true,
                    (_, _, Type::Unknown) if allow_unknown => return Ok(Type::Bool),
                    _ => false,
                };
                if !valid {
                    return Err(self.error(
                        position,
                        format!("{module}.{name} expects the matching Option or Result value"),
                    ));
                }
                return Ok(Type::Bool);
            }
            ("result", "to_option") if arguments.len() == 1 => {
                let Type::Result(success, _) = &arguments[0] else {
                    return Err(self.error(position, "result.to_option expects Result<T, E>"));
                };
                return Ok(Type::Option(success.clone()));
            }
            ("option", "ok_or") if arguments.len() == 2 => {
                let Type::Option(success) = &arguments[0] else {
                    return Err(self.error(position, "option.ok_or expects Option<T> and an error"));
                };
                return Ok(Type::Result(
                    success.clone(),
                    Box::new(arguments[1].clone()),
                ));
            }
            ("option", "expect") if arguments.len() == 2 => {
                let Type::Option(value) = &arguments[0] else {
                    return Err(self.error(position, "option.expect expects Option<T> and string"));
                };
                self.expect_type(&Type::String, &arguments[1], position, allow_unknown)?;
                return Ok((**value).clone());
            }
            ("result", "expect") if arguments.len() == 2 => {
                let Type::Result(value, _) = &arguments[0] else {
                    return Err(
                        self.error(position, "result.expect expects Result<T, E> and string")
                    );
                };
                self.expect_type(&Type::String, &arguments[1], position, allow_unknown)?;
                return Ok((**value).clone());
            }
            ("collections", "sort") if arguments.len() == 1 => match &arguments[0] {
                Type::List(element)
                    if **element == Type::Int
                        || **element == Type::String
                        || self.has_structural_ordering(element) =>
                {
                    return Ok(arguments[0].clone());
                }
                Type::Unknown if allow_unknown => return Ok(Type::List(Box::new(Type::Unknown))),
                Type::List(_) => {
                    return Err(self.error(
                        position,
                        "collections.sort expects list<int>, list<string>, or orderable structs",
                    ));
                }
                _ => {
                    return Err(self.error(
                        position,
                        "collections.sort expects list<int>, list<string>, or orderable structs",
                    ));
                }
            },
            ("collections", "map_new") if arguments.is_empty() => {
                return Ok(Type::Map(Box::new(Type::Unknown)));
            }
            ("collections", "set_new") if arguments.is_empty() => {
                return Ok(Type::Set(Box::new(Type::Unknown)));
            }
            ("collections", "priority_queue_new") if arguments.is_empty() => {
                return Ok(Type::PriorityQueue(Box::new(Type::Unknown)));
            }
            ("collections", "priority_queue_push") if arguments.len() == 2 => {
                let Type::PriorityQueue(element) = &arguments[0] else {
                    return Err(self.error(
                        position,
                        "collections.priority_queue_push expects PriorityQueue<T> and T",
                    ));
                };
                let element = self.merge_types(element, &arguments[1], position, allow_unknown)?;
                if element != Type::Unknown && !matches!(&element, Type::Int | Type::String) {
                    return Err(
                        self.error(position, "PriorityQueue elements must be int or string")
                    );
                }
                return Ok(Type::PriorityQueue(Box::new(element)));
            }
            ("collections", "priority_queue_peek") if arguments.len() == 1 => {
                let Type::PriorityQueue(element) = &arguments[0] else {
                    return Err(self.error(
                        position,
                        "collections.priority_queue_peek expects PriorityQueue<T>",
                    ));
                };
                return Ok(Type::Option(element.clone()));
            }
            ("collections", "priority_queue_remove_max") if arguments.len() == 1 => {
                let Type::PriorityQueue(element) = &arguments[0] else {
                    return Err(self.error(
                        position,
                        "collections.priority_queue_remove_max expects PriorityQueue<T>",
                    ));
                };
                return Ok(Type::PriorityQueue(element.clone()));
            }
            ("collections", "priority_queue_values") if arguments.len() == 1 => {
                let Type::PriorityQueue(element) = &arguments[0] else {
                    return Err(self.error(
                        position,
                        "collections.priority_queue_values expects PriorityQueue<T>",
                    ));
                };
                return Ok(Type::List(element.clone()));
            }
            ("collections", "set_add") if arguments.len() == 2 => {
                let Type::Set(element) = &arguments[0] else {
                    return Err(self.error(position, "collections.set_add expects Set<T> and T"));
                };
                let element = self.merge_types(element, &arguments[1], position, allow_unknown)?;
                if element != Type::Unknown && !self.has_structural_ordering(&element) {
                    return Err(self.error(
                        position,
                        "Set elements must be int, string, or orderable user structs",
                    ));
                }
                return Ok(Type::Set(Box::new(element)));
            }
            ("collections", "set_remove" | "set_contains") if arguments.len() == 2 => {
                let Type::Set(element) = &arguments[0] else {
                    return Err(
                        self.error(position, format!("collections.{name} expects Set<T> and T"))
                    );
                };
                let element = self.merge_types(element, &arguments[1], position, allow_unknown)?;
                if element != Type::Unknown && !self.has_structural_ordering(&element) {
                    return Err(self.error(
                        position,
                        "Set elements must be int, string, or orderable user structs",
                    ));
                }
                if name == "set_contains" {
                    return Ok(Type::Bool);
                }
                return Ok(Type::Set(Box::new(element)));
            }
            ("collections", "set_union" | "set_intersection" | "set_difference")
                if arguments.len() == 2 =>
            {
                let (Type::Set(left), Type::Set(right)) = (&arguments[0], &arguments[1]) else {
                    return Err(
                        self.error(position, format!("collections.{name} expects two Sets"))
                    );
                };
                let element = self.merge_types(left, right, position, allow_unknown)?;
                if element != Type::Unknown && !self.has_structural_ordering(&element) {
                    return Err(self.error(
                        position,
                        "Set elements must be int, string, or orderable user structs",
                    ));
                }
                return Ok(Type::Set(Box::new(element)));
            }
            ("collections", "set_values") if arguments.len() == 1 => {
                let Type::Set(element) = &arguments[0] else {
                    return Err(self.error(position, "collections.set_values expects Set<T>"));
                };
                return Ok(Type::List(element.clone()));
            }
            (
                "char",
                "is_alphabetic" | "is_numeric" | "is_alphanumeric" | "is_whitespace"
                | "is_uppercase" | "is_lowercase",
            ) => (vec![string], Type::Bool),
            ("char", "digit_value") => (vec![string], Type::Option(Box::new(int))),
            ("convert", "int_to_float") => (vec![int], float),
            ("convert", "float_to_int") => (
                vec![float],
                Type::Result(Box::new(int), Box::new(Type::Struct("RangeError".into()))),
            ),
            ("convert", "to_int") => (
                vec![string],
                Type::Result(Box::new(int), Box::new(Type::Struct("ParseError".into()))),
            ),
            ("convert", "to_float") => (
                vec![string],
                Type::Result(Box::new(float), Box::new(Type::Struct("ParseError".into()))),
            ),
            ("convert", "to_str") if arguments.len() == 1 => {
                if !matches!(
                    arguments[0],
                    Type::Int | Type::Float | Type::Bool | Type::String | Type::Unknown
                ) {
                    return Err(self.error(
                        position,
                        "convert.to_str expects int, float, bool, or string",
                    ));
                }
                return Ok(Type::String);
            }
            ("math", "abs") => (
                vec![int],
                Type::Result(
                    Box::new(Type::Int),
                    Box::new(Type::Struct("OverflowError".into())),
                ),
            ),
            ("math", "checked_neg") => (vec![int.clone()], Type::Option(Box::new(Type::Int))),
            (
                "math",
                "checked_add" | "checked_sub" | "checked_mul" | "checked_div" | "checked_rem",
            ) => (
                vec![int.clone(), int.clone()],
                Type::Option(Box::new(Type::Int)),
            ),
            ("math", "saturating_neg" | "wrapping_neg") => (vec![int.clone()], Type::Int),
            (
                "math",
                "saturating_add" | "saturating_sub" | "saturating_mul" | "wrapping_add"
                | "wrapping_sub" | "wrapping_mul" | "bit_xor" | "bit_and" | "shr_u",
            ) => (vec![int.clone(), int.clone()], Type::Int),
            ("math", "saturating_div" | "saturating_rem" | "wrapping_div" | "wrapping_rem") => (
                vec![int.clone(), int.clone()],
                Type::Result(
                    Box::new(Type::Int),
                    Box::new(Type::Struct("MathError".into())),
                ),
            ),
            ("math", "round") => (
                vec![float],
                Type::Result(
                    Box::new(Type::Int),
                    Box::new(Type::Struct("RangeError".into())),
                ),
            ),
            ("math", "floor" | "ceil" | "trunc") => (
                vec![float],
                Type::Result(
                    Box::new(Type::Int),
                    Box::new(Type::Struct("RangeError".into())),
                ),
            ),
            ("math", "sqrt" | "cbrt" | "sin" | "cos" | "tan") => (vec![float.clone()], float),
            ("math", "is_nan" | "is_infinite" | "is_finite") => (vec![float], Type::Bool),
            ("math", "pow") if arguments.len() == 2 => {
                if arguments[0] == Type::Unknown {
                    return Ok(Type::Unknown);
                }
                if !arguments[0].is_numeric() {
                    return Err(self.error(position, "math.pow expects matching numeric values"));
                }
                self.expect_type(&arguments[0], &arguments[1], position, allow_unknown)?;
                return match arguments[0] {
                    Type::Int => Ok(Type::Result(
                        Box::new(Type::Int),
                        Box::new(Type::Struct("MathError".into())),
                    )),
                    Type::Float => Ok(Type::Float),
                    _ => unreachable!("math.pow numeric type was checked"),
                };
            }
            ("math", "clamp") if arguments.len() == 3 => {
                if !arguments[0].is_numeric() && arguments[0] != Type::Unknown {
                    return Err(self.error(position, "math.clamp expects numeric values"));
                }
                self.expect_type(&arguments[0], &arguments[1], position, allow_unknown)?;
                self.expect_type(&arguments[0], &arguments[2], position, allow_unknown)?;
                return Ok(Type::Result(
                    Box::new(arguments[0].clone()),
                    Box::new(Type::Struct("RangeError".into())),
                ));
            }
            ("math", "min" | "max") if arguments.len() == 2 => {
                if !arguments[0].is_numeric() && arguments[0] != Type::Unknown {
                    return Err(self.error(position, format!("math.{name} expects numeric values")));
                }
                self.expect_type(&arguments[0], &arguments[1], position, allow_unknown)?;
                return Ok(arguments[0].clone());
            }
            ("sys", "run") => (
                vec![Type::List(Box::new(Type::String))],
                Type::Result(
                    Box::new(Type::Struct("ProcessOutput".into())),
                    Box::new(Type::Struct("ProcessError".into())),
                ),
            ),
            ("sys", "args") => (vec![], Type::List(Box::new(Type::String))),
            ("sys", "wait") => (vec![int], Type::Unit),
            ("sys", "now") => (vec![], Type::Int),
            ("sys", "target_os") => (vec![], Type::String),
            _ if Self::standard_arity(module, name).is_some() => {
                let expected = Self::standard_arity(module, name).expect("known function arity");
                return Err(self.error(
                    position,
                    format!("expected {expected} argument(s), found {}", arguments.len()),
                ));
            }
            _ => {
                return Err(self.error(
                    position,
                    format!("unknown standard function `{module}.{name}`"),
                ));
            }
        };
        self.check_arguments(&signature.0, arguments, position, allow_unknown)?;
        Ok(signature.1)
    }

    fn check_arguments(
        &self,
        expected: &[Type],
        found: &[Type],
        position: Position,
        allow_unknown: bool,
    ) -> Result<(), TypeError> {
        if expected.len() != found.len() {
            return Err(self.error(
                position,
                format!(
                    "expected {} argument(s), found {}",
                    expected.len(),
                    found.len()
                ),
            ));
        }
        for (expected, found) in expected.iter().zip(found) {
            self.expect_type(expected, found, position, allow_unknown)?;
        }
        Ok(())
    }

    fn check_struct_constructor(
        &self,
        name: &str,
        arguments: &[Expression],
        environment: &mut HashMap<String, Binding>,
        position: Position,
        function: &FunctionDecl,
        allow_unknown: bool,
    ) -> Result<Type, TypeError> {
        let declaration = self.structs.get(name).expect("struct exists");
        if declaration.fields.len() != arguments.len() {
            return Err(self.error(
                position,
                format!(
                    "constructor `{name}` expects {} field value(s), found {}",
                    declaration.fields.len(),
                    arguments.len()
                ),
            ));
        }
        for (field, argument) in declaration.fields.iter().zip(arguments) {
            let expected = Type::from_ref(&field.ty)
                .map_err(|message| self.function_error(function, message))?;
            let found = self.check_expression(
                argument,
                environment,
                position,
                None,
                &mut Vec::new(),
                function,
                allow_unknown,
            )?;
            self.expect_type(&expected, &found, position, allow_unknown)?;
        }
        Ok(Type::Struct(name.to_owned()))
    }

    pub(crate) fn field_type(
        &self,
        target: &Type,
        name: &str,
        position: Position,
    ) -> Result<Type, TypeError> {
        let Type::Struct(struct_name) = target else {
            return Err(self.error(
                position,
                format!("cannot access field `{name}` on {}", target.display_name()),
            ));
        };
        if struct_name == "ProcessOutput" {
            return match name {
                "status" => Ok(Type::Int),
                "stdout" | "stderr" => Ok(Type::String),
                _ => Err(self.error(position, format!("ProcessOutput has no field `{name}`"))),
            };
        }
        if struct_name == "FileMetadata" {
            return match name {
                "is_file" | "is_dir" | "is_readonly" => Ok(Type::Bool),
                "size_bytes" | "modified_ms" => Ok(Type::Int),
                _ => Err(self.error(position, format!("FileMetadata has no field `{name}`"))),
            };
        }
        if matches!(
            struct_name.as_str(),
            "IoError"
                | "BoundsError"
                | "ParseError"
                | "OverflowError"
                | "MathError"
                | "RangeError"
                | "CapacityError"
                | "ProcessError"
                | "CapabilityDenied"
        ) && name == "message"
        {
            return Ok(Type::String);
        }
        let Some(declaration) = self.structs.get(struct_name.as_str()) else {
            return Err(self.error(position, format!("unknown structure `#{struct_name}`")));
        };
        let Some(field) = declaration.fields.iter().find(|field| field.name == name) else {
            return Err(self.error(
                position,
                format!("structure `#{struct_name}` has no field `{name}`"),
            ));
        };
        Type::from_ref(&field.ty).map_err(|message| self.error(position, message))
    }

    pub(crate) fn check_binary(
        &self,
        operator: BinaryOperator,
        left: &Type,
        right: &Type,
        position: Position,
        allow_unknown: bool,
    ) -> Result<Type, TypeError> {
        match operator {
            BinaryOperator::Add
            | BinaryOperator::Subtract
            | BinaryOperator::Multiply
            | BinaryOperator::Divide => {
                if left.is_numeric() || *left == Type::Unknown {
                    self.expect_type(left, right, position, allow_unknown)?;
                    Ok(left.clone())
                } else {
                    Err(self.error(
                        position,
                        format!(
                            "arithmetic requires numeric operands, found {}",
                            left.display_name()
                        ),
                    ))
                }
            }
            BinaryOperator::Remainder => {
                self.expect_type(&Type::Int, left, position, allow_unknown)?;
                self.expect_type(&Type::Int, right, position, allow_unknown)?;
                Ok(Type::Int)
            }
            BinaryOperator::Equal | BinaryOperator::NotEqual => {
                self.expect_type(left, right, position, allow_unknown)?;
                Ok(Type::Bool)
            }
            BinaryOperator::Less
            | BinaryOperator::LessEqual
            | BinaryOperator::Greater
            | BinaryOperator::GreaterEqual => {
                self.expect_type(left, right, position, allow_unknown)?;
                if left.is_numeric()
                    || *left == Type::String
                    || *left == Type::Unknown
                    || self.has_structural_ordering(left)
                {
                    Ok(Type::Bool)
                } else {
                    Err(self.error(
                        position,
                        format!(
                            "ordering comparison does not support {}",
                            left.display_name()
                        ),
                    ))
                }
            }

            BinaryOperator::And | BinaryOperator::Or => {
                self.expect_type(&Type::Bool, left, position, allow_unknown)?;
                self.expect_type(&Type::Bool, right, position, allow_unknown)?;
                Ok(Type::Bool)
            }
        }
    }

    fn has_structural_ordering(&self, ty: &Type) -> bool {
        fn orderable(checker: &Checker<'_>, ty: &Type, active: &mut HashSet<String>) -> bool {
            match ty {
                Type::Int | Type::String => true,
                Type::Struct(name) => {
                    if !active.insert(name.clone()) {
                        return false;
                    }
                    let result = checker
                        .structs
                        .get(name.as_str())
                        .is_some_and(|declaration| {
                            declaration.fields.iter().all(|field| {
                                Type::from_ref(&field.ty)
                                    .is_ok_and(|field_type| orderable(checker, &field_type, active))
                            })
                        });
                    active.remove(name);
                    result
                }
                _ => false,
            }
        }

        orderable(self, ty, &mut HashSet::new())
    }

    pub(crate) fn expect_type(
        &self,
        expected: &Type,
        found: &Type,
        position: Position,
        allow_unknown: bool,
    ) -> Result<(), TypeError> {
        if self.types_compatible(expected, found, allow_unknown) {
            Ok(())
        } else {
            Err(self.error(
                position,
                format!(
                    "type mismatch: expected {}, found {}",
                    expected.display_name(),
                    found.display_name()
                ),
            ))
        }
    }

    fn merge_types(
        &self,
        expected: &Type,
        found: &Type,
        position: Position,
        allow_unknown: bool,
    ) -> Result<Type, TypeError> {
        if expected == &Type::Unknown {
            return Ok(found.clone());
        }
        if found == &Type::Unknown {
            if allow_unknown {
                return Ok(expected.clone());
            }
            return Err(self.error(
                position,
                format!(
                    "cannot infer a type compatible with {}",
                    expected.display_name()
                ),
            ));
        }
        match (expected, found) {
            (Type::List(left), Type::List(right)) => Ok(Type::List(Box::new(self.merge_types(
                left,
                right,
                position,
                allow_unknown,
            )?))),
            (Type::Map(left), Type::Map(right)) => Ok(Type::Map(Box::new(self.merge_types(
                left,
                right,
                position,
                allow_unknown,
            )?))),
            (Type::Set(left), Type::Set(right)) => Ok(Type::Set(Box::new(self.merge_types(
                left,
                right,
                position,
                allow_unknown,
            )?))),
            (Type::PriorityQueue(left), Type::PriorityQueue(right)) => Ok(Type::PriorityQueue(
                Box::new(self.merge_types(left, right, position, allow_unknown)?),
            )),
            (Type::Option(left), Type::Option(right)) => Ok(Type::Option(Box::new(
                self.merge_types(left, right, position, allow_unknown)?,
            ))),
            (Type::Result(left_success, left_error), Type::Result(right_success, right_error)) => {
                Ok(Type::Result(
                    Box::new(self.merge_types(
                        left_success,
                        right_success,
                        position,
                        allow_unknown,
                    )?),
                    Box::new(self.merge_types(left_error, right_error, position, allow_unknown)?),
                ))
            }
            _ if expected == found => Ok(expected.clone()),
            _ => {
                self.expect_type(expected, found, position, allow_unknown)?;
                Ok(found.clone())
            }
        }
    }

    pub(crate) fn types_compatible(
        &self,
        expected: &Type,
        found: &Type,
        allow_unknown: bool,
    ) -> bool {
        match (expected, found) {
            (Type::Unknown, _) => allow_unknown || !Self::contains_unknown(found),
            (_, Type::Unknown) => allow_unknown || !Self::contains_unknown(expected),
            (Type::List(left), Type::List(right))
            | (Type::Map(left), Type::Map(right))
            | (Type::Set(left), Type::Set(right))
            | (Type::PriorityQueue(left), Type::PriorityQueue(right))
            | (Type::Option(left), Type::Option(right)) => {
                self.types_compatible(left, right, allow_unknown)
            }
            (Type::Result(left_success, left_error), Type::Result(right_success, right_error)) => {
                self.types_compatible(left_success, right_success, allow_unknown)
                    && self.types_compatible(left_error, right_error, allow_unknown)
            }
            _ => expected == found,
        }
    }

    fn standard_arity(module: &str, name: &str) -> Option<usize> {
        match (module, name) {
            ("io", "show" | "write" | "show_error") => Some(1),
            ("debug", "format" | "print" | "assert" | "fail") => Some(1),
            ("debug", "todo" | "unimplemented" | "unreachable") => Some(0),
            ("io", "ask" | "flush") => Some(0),
            (
                "fs",
                "read" | "read_bytes" | "exists" | "is_file" | "is_dir" | "remove"
                | "remove_dir_all" | "create_dir_all" | "read_dir" | "metadata" | "parent"
                | "file_name" | "extension",
            ) => Some(1),
            ("fs", "write" | "write_bytes" | "copy" | "rename" | "join") => Some(2),
            (
                "text",
                "trim" | "upper" | "lower" | "remove_last" | "clear" | "byte_length" | "is_empty"
                | "last" | "bytes",
            ) => Some(1),
            ("text", "append" | "contains" | "starts_with" | "ends_with" | "find") => Some(2),
            ("text", "remove") => Some(2),
            ("text", "insert") => Some(3),
            ("text", "split" | "join") => Some(2),
            ("text", "replace") => Some(3),
            (
                "collections",
                "at" | "get" | "add" | "prepend" | "drop" | "contains" | "swap_remove"
                | "contains_key" | "take" | "skip" | "find" | "index_of",
            ) => Some(2),
            ("collections", "chunks" | "windows" | "split_at" | "binary_search" | "fill") => {
                Some(2)
            }
            ("collections", "copy") => Some(1),
            (
                "collections",
                "set_add" | "set_remove" | "set_contains" | "set_union" | "set_intersection"
                | "set_difference",
            ) => Some(2),
            ("collections", "get_or") => Some(3),
            ("collections", "put" | "list_with_capacity") => {
                Some(if name == "put" { 3 } else { 1 })
            }
            ("collections", "insert") => Some(3),
            ("collections", "extend") => Some(2),
            ("collections", "map_new" | "list_new" | "set_new") => Some(0),
            (
                "collections",
                "count"
                | "sort"
                | "sum"
                | "product"
                | "any"
                | "all"
                | "min"
                | "max"
                | "keys"
                | "values"
                | "priority_queue_peek"
                | "priority_queue_remove_max"
                | "priority_queue_values",
            ) => Some(1),
            ("collections", "set_values") => Some(1),
            ("collections", "priority_queue_new") => Some(0),
            ("collections", "priority_queue_push") => Some(2),
            (
                "collections",
                "last" | "remove_first" | "remove_last" | "reverse" | "dedup" | "clear",
            ) => Some(1),
            ("convert", "int_to_float" | "float_to_int" | "to_int" | "to_float" | "to_str") => {
                Some(1)
            }
            (
                "math",
                "abs" | "round" | "floor" | "ceil" | "trunc" | "sqrt" | "cbrt" | "sin" | "cos"
                | "tan" | "is_nan" | "is_infinite" | "is_finite",
            ) => Some(1),
            ("math", "checked_neg" | "saturating_neg" | "wrapping_neg") => Some(1),
            ("math", "pow" | "min" | "max") => Some(2),
            (
                "math",
                "checked_add" | "checked_sub" | "checked_mul" | "checked_div" | "checked_rem"
                | "saturating_add" | "saturating_sub" | "saturating_mul" | "saturating_div"
                | "saturating_rem" | "wrapping_add" | "wrapping_sub" | "wrapping_mul"
                | "wrapping_div" | "wrapping_rem" | "bit_xor" | "bit_and" | "shr_u",
            ) => Some(2),
            ("math", "clamp") => Some(3),
            (
                "char",
                "is_alphabetic" | "is_numeric" | "is_alphanumeric" | "is_whitespace"
                | "is_uppercase" | "is_lowercase" | "digit_value",
            ) => Some(1),
            ("sys", "run" | "wait") => Some(1),
            ("sys", "args" | "now" | "target_os") => Some(0),
            ("option" | "result", "unwrap") => Some(1),
            ("option" | "result", "expect") => Some(2),
            (
                "option",
                "is_some"
                | "is_none"
                | "unwrap_or_default_int"
                | "unwrap_or_default_float"
                | "unwrap_or_default_bool"
                | "unwrap_or_default_string",
            ) => Some(1),
            (
                "result",
                "is_ok"
                | "is_err"
                | "to_option"
                | "unwrap_or_default_int"
                | "unwrap_or_default_float"
                | "unwrap_or_default_bool"
                | "unwrap_or_default_string",
            ) => Some(1),
            ("option", "ok_or") => Some(2),
            _ => None,
        }
    }

    pub(crate) fn require_display(
        &self,
        ty: &Type,
        position: Position,
        allow_unknown: bool,
    ) -> Result<(), TypeError> {
        match ty {
            Type::Int | Type::Float | Type::Bool | Type::String => Ok(()),
            Type::Unknown if allow_unknown => Ok(()),
            Type::Unknown => Err(self.error(position, "cannot infer a type implementing Display")),
            Type::List(element) | Type::Set(element) | Type::PriorityQueue(element) => {
                self.require_display(element, position, allow_unknown)
            }
            Type::Map(value) => self.require_display(value, position, allow_unknown),
            Type::Struct(name) => {
                if Type::is_builtin_nominal(name) {
                    return Ok(());
                }
                let mut active = HashSet::new();
                self.require_display_nominal(name, position, allow_unknown, &mut active)
            }
            _ => Err(self.error(
                position,
                format!("{} does not implement Display", ty.display_name()),
            )),
        }
    }

    fn require_display_nominal(
        &self,
        name: &str,
        position: Position,
        allow_unknown: bool,
        active: &mut HashSet<String>,
    ) -> Result<(), TypeError> {
        if !active.insert(name.to_owned()) {
            return Ok(());
        }
        let result = if let Some(declaration) = self.structs.get(name) {
            for field in &declaration.fields {
                let field_type =
                    Type::from_ref(&field.ty).map_err(|message| self.error(position, message))?;
                if let Type::Struct(inner) = &field_type {
                    if !Type::is_builtin_nominal(inner) {
                        self.require_display_nominal(inner, position, allow_unknown, active)?;
                    }
                } else {
                    self.require_display(&field_type, position, allow_unknown)?;
                }
            }
            Ok(())
        } else if let Some(declaration) = self.enums.get(name) {
            for variant in &declaration.variants {
                for field in &variant.fields {
                    let field_type = Type::from_ref(&field.ty)
                        .map_err(|message| self.error(position, message))?;
                    if let Type::Struct(inner) = &field_type {
                        if !Type::is_builtin_nominal(inner) {
                            self.require_display_nominal(inner, position, allow_unknown, active)?;
                        }
                    } else {
                        self.require_display(&field_type, position, allow_unknown)?;
                    }
                }
            }
            Ok(())
        } else {
            Err(self.error(position, format!("unknown type `#{name}`")))
        };
        active.remove(name);
        result
    }

    fn unify_returns(returns: &[Type], function: &FunctionDecl) -> Result<Type, TypeError> {
        let mut result = Type::Unit;
        for ty in returns {
            if *ty == Type::Unknown {
                if result == Type::Unit {
                    result = Type::Unknown;
                }
            } else if result == Type::Unit || result == Type::Unknown {
                result = ty.clone();
            } else if result != *ty {
                return Err(TypeError {
                    message: format!(
                        "function `{}` has inconsistent return types {} and {}",
                        function.name,
                        result.display_name(),
                        ty.display_name()
                    ),
                    position: Self::first_position(function),
                });
            }
        }
        Ok(result)
    }

    fn ensure_resolved_environment(
        &self,
        environment: &HashMap<String, Binding>,
        position: Position,
        allow_unknown: bool,
    ) -> Result<(), TypeError> {
        if allow_unknown {
            return Ok(());
        }
        if let Some((name, _)) = environment
            .iter()
            .find(|(_, binding)| Self::contains_unknown(&binding.ty))
        {
            return Err(self.error(
                position,
                format!("cannot infer the type of variable `{name}`"),
            ));
        }
        Ok(())
    }

    fn contains_unknown(ty: &Type) -> bool {
        match ty {
            Type::Unknown => true,
            Type::List(inner)
            | Type::Set(inner)
            | Type::PriorityQueue(inner)
            | Type::Map(inner)
            | Type::Option(inner) => Self::contains_unknown(inner),
            Type::Result(success, error) => {
                Self::contains_unknown(success) || Self::contains_unknown(error)
            }
            _ => false,
        }
    }

    fn first_position(function: &FunctionDecl) -> Position {
        function
            .body
            .first()
            .map(|statement| match statement {
                Statement::Expression { position, .. }
                | Statement::If { position, .. }
                | Statement::Loop { position, .. }
                | Statement::Stop { position }
                | Statement::Match { position, .. }
                | Statement::Next { position } => *position,
            })
            .unwrap_or(Position {
                source_id: 0,
                line: 1,
                column: 1,
            })
    }

    fn function_error(&self, function: &FunctionDecl, message: impl Into<String>) -> TypeError {
        TypeError {
            message: message.into(),
            position: Self::first_position(function),
        }
    }

    fn module_error(&self, message: impl Into<String>) -> TypeError {
        TypeError {
            message: message.into(),
            position: Position {
                source_id: 0,
                line: 1,
                column: 1,
            },
        }
    }

    fn error(&self, position: Position, message: impl Into<String>) -> TypeError {
        TypeError {
            message: message.into(),
            position,
        }
    }
}

struct WarningAnalyzer {
    declarations: Vec<(String, Position)>,
    referenced: HashSet<String>,
    warnings: Vec<TypeWarning>,
    function_return_values: HashMap<String, bool>,
}

impl WarningAnalyzer {
    fn new(function_return_values: HashMap<String, bool>) -> Self {
        Self {
            declarations: Vec::new(),
            referenced: HashSet::new(),
            warnings: Vec::new(),
            function_return_values,
        }
    }

    fn declare(&mut self, name: &str, position: Position) {
        self.declarations.push((name.to_owned(), position));
    }

    fn statements(&mut self, statements: &[Statement], visible: &mut HashSet<String>) {
        for statement in statements {
            match statement {
                Statement::Expression {
                    expression,
                    position,
                } => {
                    if let Some(callee) = Self::discarded_call(expression)
                        && let Some(name) = Self::call_name(callee)
                    {
                        let returns_value =
                            self.function_return_values.get(&name).copied().unwrap_or(
                                matches!(callee, Expression::Field { .. })
                                    && !matches!(
                                        name.as_str(),
                                        "debug.assert"
                                            | "debug.print"
                                            | "debug.fail"
                                            | "debug.todo"
                                            | "debug.unimplemented"
                                            | "debug.unreachable"
                                            | "io.show"
                                            | "io.write"
                                            | "io.show_error"
                                            | "io.flush"
                                            | "sys.wait"
                                    ),
                            );
                        if returns_value {
                            self.warnings.push(TypeWarning {
                                message: format!("return value of function `{name}` is ignored"),
                                position: *position,
                            });
                        }
                    }
                    self.expression(expression, *position, visible);
                }
                Statement::If {
                    condition,
                    yes,
                    no,
                    position,
                } => {
                    self.expression(condition, *position, visible);
                    let mut yes_visible = visible.clone();
                    self.statements(yes, &mut yes_visible);
                    let mut no_visible = visible.clone();
                    self.statements(no, &mut no_visible);
                }
                Statement::Loop {
                    kind,
                    body,
                    position,
                } => {
                    let mut loop_visible = visible.clone();
                    if let LoopKind::Each { collection, item } = kind {
                        self.expression(collection, *position, visible);
                        self.declare(item, *position);
                        loop_visible.insert(item.clone());
                    } else if let LoopKind::Expression(expression) = kind {
                        self.expression(expression, *position, visible);
                    }
                    self.statements(body, &mut loop_visible);
                }
                Statement::Match {
                    target,
                    arms,
                    position,
                } => {
                    self.expression(target, *position, visible);
                    for arm in arms {
                        let mut arm_visible = visible.clone();
                        for binding in &arm.bindings {
                            self.declare(binding, arm.position);
                            arm_visible.insert(binding.clone());
                        }
                        self.statements(&arm.body, &mut arm_visible);
                    }
                }
                Statement::Stop { .. } | Statement::Next { .. } => {}
            }
        }
    }

    fn discarded_call(expression: &Expression) -> Option<&Expression> {
        match expression {
            Expression::Call { callee, .. } => Some(callee),
            Expression::Pipeline { stages, .. } => match stages.last()? {
                PipelineStage::Call { callee, .. } => Some(callee),
                _ => None,
            },
            _ => None,
        }
    }

    fn call_name(callee: &Expression) -> Option<String> {
        match callee {
            Expression::Name(name) => Some(name.clone()),
            Expression::Field { target, name } => {
                let Expression::Name(module) = target.as_ref() else {
                    return None;
                };
                Some(format!("{module}.{name}"))
            }
            _ => None,
        }
    }

    fn expression(
        &mut self,
        expression: &Expression,
        position: Position,
        visible: &mut HashSet<String>,
    ) {
        match expression {
            Expression::Name(name) => {
                self.referenced.insert(name.clone());
            }
            Expression::String(literal) => {
                for part in &literal.parts {
                    if let StringPart::Interpolation(name) = part {
                        self.referenced.insert(name.clone());
                    }
                }
            }
            Expression::Field { target, .. }
            | Expression::Unary {
                operand: target, ..
            } => {
                self.expression(target, position, visible);
            }
            Expression::List(items) => {
                for item in items {
                    self.expression(item, position, visible);
                }
            }
            Expression::Map(entries) => {
                for (_, value) in entries {
                    self.expression(value, position, visible);
                }
            }
            Expression::Call { arguments, .. } => {
                for argument in arguments {
                    self.expression(argument, position, visible);
                }
            }
            Expression::Binary { left, right, .. } => {
                self.expression(left, position, visible);
                self.expression(right, position, visible);
            }
            Expression::Pipeline { input, stages } => {
                self.expression(input, position, visible);
                for stage in stages {
                    match stage {
                        PipelineStage::Call { arguments, .. } => {
                            for argument in arguments {
                                self.expression(argument, position, visible);
                            }
                        }
                        PipelineStage::Bind { name, .. } => {
                            if !visible.contains(name) {
                                if let Some(suggestion) = Self::closest_name(name, visible) {
                                    self.warnings.push(TypeWarning {
                                        message: format!(
                                            "new variable `{name}` is similar to `{suggestion}`"
                                        ),
                                        position,
                                    });
                                }
                                self.declare(name, position);
                                visible.insert(name.clone());
                            }
                        }
                        PipelineStage::Fallback(fallback) => {
                            self.expression(fallback, position, visible);
                        }
                        PipelineStage::FallbackCall { callee, arguments } => {
                            self.expression(callee, position, visible);
                            for argument in arguments {
                                self.expression(argument, position, visible);
                            }
                        }
                        PipelineStage::OptionResultCall {
                            callee, arguments, ..
                        } => {
                            self.expression(callee, position, visible);
                            for argument in arguments {
                                self.expression(argument, position, visible);
                            }
                        }
                        PipelineStage::FilterCall { callee, arguments } => {
                            self.expression(callee, position, visible);
                            for argument in arguments {
                                self.expression(argument, position, visible);
                            }
                        }
                        PipelineStage::FilterMapCall { callee, arguments } => {
                            self.expression(callee, position, visible);
                            for argument in arguments {
                                self.expression(argument, position, visible);
                            }
                        }
                        PipelineStage::ForEachCall { callee, arguments } => {
                            self.expression(callee, position, visible);
                            for argument in arguments {
                                self.expression(argument, position, visible);
                            }
                        }
                        PipelineStage::FoldCall {
                            callee,
                            initial,
                            arguments,
                        } => {
                            self.expression(callee, position, visible);
                            self.expression(initial, position, visible);
                            for argument in arguments {
                                self.expression(argument, position, visible);
                            }
                        }
                        PipelineStage::Fail { error_name, body } => {
                            let mut handler_visible = visible.clone();
                            handler_visible.insert(error_name.clone());
                            self.declare(error_name, position);
                            self.statements(body, &mut handler_visible);
                        }
                        PipelineStage::Propagate
                        | PipelineStage::Return
                        | PipelineStage::LoopEach(_) => {}
                    }
                }
            }
            Expression::Integer(_) | Expression::Float(_) | Expression::Boolean(_) => {}
        }
    }

    fn finish(mut self) -> Vec<TypeWarning> {
        self.warnings.extend(
            self.declarations
                .into_iter()
                .filter(|(name, _)| !self.referenced.contains(name))
                .map(|(name, position)| TypeWarning {
                    message: format!("variable `{name}` is never read"),
                    position,
                }),
        );
        self.warnings
    }

    fn closest_name(name: &str, candidates: &HashSet<String>) -> Option<String> {
        candidates
            .iter()
            .map(|candidate| (Self::edit_distance(name, candidate), candidate))
            .filter(|(distance, _)| *distance > 0 && *distance <= 2)
            .min_by(|(left_distance, left_name), (right_distance, right_name)| {
                left_distance
                    .cmp(right_distance)
                    .then_with(|| left_name.cmp(right_name))
            })
            .map(|(_, candidate)| candidate.clone())
    }

    fn edit_distance(left: &str, right: &str) -> usize {
        let right: Vec<_> = right.chars().collect();
        let mut previous: Vec<_> = (0..=right.len()).collect();
        for (row, left_char) in left.chars().enumerate() {
            let mut current = Vec::with_capacity(right.len() + 1);
            current.push(row + 1);
            for (column, right_char) in right.iter().enumerate() {
                current.push(
                    (previous[column + 1] + 1)
                        .min(current[column] + 1)
                        .min(previous[column] + usize::from(left_char != *right_char)),
                );
            }
            previous = current;
        }
        previous[right.len()]
    }
}
