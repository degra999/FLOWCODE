use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::diagnostics::SourceFile;
use crate::parser::{
    Expression, ImportDecl, LoopKind, Module, PipelineStage, Statement, TypeRef,
    parse_with_source_id,
};

pub const MAX_MODULES: usize = 128;
pub const MAX_IMPORT_DEPTH: usize = 32;

const STANDARD_MODULES: &[&str] = &[
    "io",
    "fs",
    "text",
    "collections",
    "convert",
    "math",
    "char",
    "option",
    "result",
    "debug",
    "sys",
];

#[derive(Debug, Clone, PartialEq)]
pub struct LoadedProject {
    pub module: Module,
    pub sources: Vec<SourceFile>,
}

pub fn load_project(entry: impl AsRef<Path>) -> Result<LoadedProject, String> {
    let entry = entry
        .as_ref()
        .canonicalize()
        .map_err(|error| format!("cannot resolve entry file {:?}: {error}", entry.as_ref()))?;
    let root = entry
        .parent()
        .ok_or_else(|| format!("entry file has no parent directory: {entry:?}"))?
        .canonicalize()
        .map_err(|error| format!("cannot resolve project root: {error}"))?;
    let mut loader = Loader {
        root,
        active: Vec::new(),
        module: Module {
            imports: Vec::new(),
            structs: Vec::new(),
            enums: Vec::new(),
            functions: Vec::new(),
        },
        sources: Vec::new(),
    };
    loader.load_file(&entry, "")?;
    Ok(LoadedProject {
        module: loader.module,
        sources: loader.sources,
    })
}

struct Loader {
    root: PathBuf,
    active: Vec<PathBuf>,
    module: Module,
    sources: Vec<SourceFile>,
}

#[derive(Default)]
struct Exports {
    functions: HashSet<String>,
    structs: HashSet<String>,
}

impl Loader {
    fn load_file(&mut self, path: &Path, namespace: &str) -> Result<Exports, String> {
        if self.active.iter().any(|active| active == path) {
            let mut chain_paths: Vec<_> = self
                .active
                .iter()
                .map(|path| path.display().to_string())
                .collect();
            chain_paths.push(path.display().to_string());
            let chain = chain_paths.join(" -> ");
            return Err(format!("cyclic module import: {chain}"));
        }
        if self.active.len() >= MAX_IMPORT_DEPTH {
            return Err(format!(
                "maximum module import depth exceeded ({MAX_IMPORT_DEPTH})"
            ));
        }
        if self.sources.len() >= MAX_MODULES {
            return Err(format!("maximum module count exceeded ({MAX_MODULES})"));
        }
        self.active.push(path.to_path_buf());
        let result = self.load_file_inner(path, namespace);
        self.active.pop();
        result
    }

    fn load_file_inner(&mut self, path: &Path, namespace: &str) -> Result<Exports, String> {
        let source = fs::read_to_string(path)
            .map_err(|error| format!("cannot read module {:?}: {error}", path))?;
        let source_id = self.sources.len();
        self.sources.push(SourceFile {
            path: path.to_path_buf(),
            text: source.clone(),
        });
        let parsed = parse_with_source_id(&source, source_id).map_err(|error| {
            let source = [SourceFile {
                path: path.to_path_buf(),
                text: source.clone(),
            }];
            crate::diagnostics::render(
                "error",
                &error.message,
                crate::lexer::Position {
                    source_id: 0,
                    ..error.position
                },
                &source,
            )
        })?;
        let mut aliases = HashMap::new();
        let mut imported_exports = HashMap::new();

        for import in &parsed.imports {
            let local_name = import.alias.as_deref().unwrap_or(&import.module);
            if STANDARD_MODULES.contains(&import.module.as_str()) {
                if !self
                    .module
                    .imports
                    .iter()
                    .any(|existing| existing.module == import.module)
                {
                    self.module.imports.push(ImportDecl {
                        module: import.module.clone(),
                        alias: None,
                    });
                }
                aliases.insert(local_name.to_owned(), import.module.clone());
                continue;
            }
            let import_path = self.resolve_import(&import.module)?;
            let import_namespace = format!("{namespace}{}.", import.module);
            let exports = self.load_file(&import_path, &import_namespace)?;
            aliases.insert(local_name.to_owned(), import_namespace);
            imported_exports.insert(local_name.to_owned(), exports);
        }

        let import_names: Vec<_> = parsed
            .imports
            .iter()
            .map(|import| import.alias.as_deref().unwrap_or(&import.module).to_owned())
            .collect();
        let own_functions: HashSet<_> = parsed
            .functions
            .iter()
            .map(|function| function.name.clone())
            .collect();
        let mut own_structs: HashSet<_> = parsed
            .structs
            .iter()
            .map(|structure| structure.name.clone())
            .collect();
        for enum_decl in &parsed.enums {
            own_structs.insert(enum_decl.name.clone());
        }

        let mut exports = Exports::default();
        for mut structure in parsed.structs {
            let original_name = structure.name.clone();
            for field in &mut structure.fields {
                qualify_type(
                    &mut field.ty,
                    namespace,
                    &own_structs,
                    &aliases,
                    &imported_exports,
                    path,
                )?;
            }
            structure.name = format!("{namespace}{original_name}");
            if !original_name.starts_with('_') {
                exports.structs.insert(original_name);
            }
            self.module.structs.push(structure);
        }
        for mut enum_decl in parsed.enums {
            let original_name = enum_decl.name.clone();
            for variant in &mut enum_decl.variants {
                for field in &mut variant.fields {
                    qualify_type(
                        &mut field.ty,
                        namespace,
                        &own_structs,
                        &aliases,
                        &imported_exports,
                        path,
                    )?;
                }
            }
            enum_decl.name = format!("{namespace}{original_name}");
            if !original_name.starts_with('_') {
                exports.structs.insert(original_name);
            }
            self.module.enums.push(enum_decl);
        }

        for mut function in parsed.functions {
            let original_name = function.name.clone();
            for parameter in &mut function.parameters {
                qualify_type(
                    &mut parameter.ty,
                    namespace,
                    &own_structs,
                    &aliases,
                    &imported_exports,
                    path,
                )?;
            }
            rewrite_statements(
                &mut function.body,
                namespace,
                &own_functions,
                &own_structs,
                &import_names,
                &aliases,
                &imported_exports,
                path,
            )?;
            function.name = format!("{namespace}{original_name}");
            if !original_name.starts_with('_') {
                exports.functions.insert(original_name);
            }
            self.module.functions.push(function);
        }

        Ok(exports)
    }

    fn resolve_import(&self, name: &str) -> Result<PathBuf, String> {
        let candidate = self.root.join(format!("{name}.flow"));
        let resolved = candidate.canonicalize().map_err(|error| {
            format!("cannot resolve local module `{name}` at {candidate:?}: {error}")
        })?;
        if !resolved.starts_with(&self.root) {
            return Err(format!(
                "local module `{name}` resolves outside the project root"
            ));
        }
        if !resolved.is_file() {
            return Err(format!("local module `{name}` is not a file"));
        }
        Ok(resolved)
    }
}

fn qualify_type(
    reference: &mut TypeRef,
    namespace: &str,
    own_structs: &HashSet<String>,
    aliases: &HashMap<String, String>,
    imported_exports: &HashMap<String, Exports>,
    path: &Path,
) -> Result<(), String> {
    if let Some(name) = reference.name.strip_prefix('#') {
        if let Some((module_alias, type_name)) = name.split_once('.') {
            if type_name.starts_with('_') {
                return Err(format!(
                    "{}: cannot reference private type `{type_name}` in module `{module_alias}`",
                    path.display()
                ));
            }
            let Some(exports) = imported_exports.get(module_alias) else {
                return Err(format!(
                    "{}: unknown imported module `{module_alias}` in type `#{name}`",
                    path.display()
                ));
            };
            if !exports.structs.contains(type_name) {
                return Err(format!(
                    "{}: module `{module_alias}` does not export type `{type_name}`",
                    path.display()
                ));
            }
            let target_ns = aliases
                .get(module_alias)
                .map(String::as_str)
                .unwrap_or(module_alias);
            reference.name = format!("#{target_ns}{type_name}");
        } else if own_structs.contains(name) {
            reference.name = format!("#{namespace}{name}");
        }
    }
    for argument in &mut reference.arguments {
        qualify_type(
            argument,
            namespace,
            own_structs,
            aliases,
            imported_exports,
            path,
        )?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn rewrite_statements(
    statements: &mut [Statement],
    namespace: &str,
    own_functions: &HashSet<String>,
    own_structs: &HashSet<String>,
    imports: &[String],
    aliases: &HashMap<String, String>,
    imported_exports: &HashMap<String, Exports>,
    path: &Path,
) -> Result<(), String> {
    for statement in statements {
        match statement {
            Statement::Expression { expression, .. } => rewrite_expression(
                expression,
                namespace,
                own_functions,
                own_structs,
                imports,
                aliases,
                imported_exports,
                path,
            )?,
            Statement::If {
                condition, yes, no, ..
            } => {
                rewrite_expression(
                    condition,
                    namespace,
                    own_functions,
                    own_structs,
                    imports,
                    aliases,
                    imported_exports,
                    path,
                )?;
                rewrite_statements(
                    yes,
                    namespace,
                    own_functions,
                    own_structs,
                    imports,
                    aliases,
                    imported_exports,
                    path,
                )?;
                rewrite_statements(
                    no,
                    namespace,
                    own_functions,
                    own_structs,
                    imports,
                    aliases,
                    imported_exports,
                    path,
                )?;
            }
            Statement::Loop { kind, body, .. } => {
                if let LoopKind::Expression(expression) = kind {
                    rewrite_expression(
                        expression,
                        namespace,
                        own_functions,
                        own_structs,
                        imports,
                        aliases,
                        imported_exports,
                        path,
                    )?;
                }
                if let LoopKind::Each { collection, .. } = kind {
                    rewrite_expression(
                        collection,
                        namespace,
                        own_functions,
                        own_structs,
                        imports,
                        aliases,
                        imported_exports,
                        path,
                    )?;
                }
                rewrite_statements(
                    body,
                    namespace,
                    own_functions,
                    own_structs,
                    imports,
                    aliases,
                    imported_exports,
                    path,
                )?;
            }
            Statement::Stop { .. } | Statement::Next { .. } => {}
            Statement::Match { target, arms, .. } => {
                rewrite_expression(
                    target,
                    namespace,
                    own_functions,
                    own_structs,
                    imports,
                    aliases,
                    imported_exports,
                    path,
                )?;
                for arm in arms {
                    rewrite_statements(
                        &mut arm.body,
                        namespace,
                        own_functions,
                        own_structs,
                        imports,
                        aliases,
                        imported_exports,
                        path,
                    )?;
                }
            }
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn rewrite_expression(
    expression: &mut Expression,
    namespace: &str,
    own_functions: &HashSet<String>,
    own_structs: &HashSet<String>,
    imports: &[String],
    aliases: &HashMap<String, String>,
    imported_exports: &HashMap<String, Exports>,
    path: &Path,
) -> Result<(), String> {
    match expression {
        Expression::Field { target, .. } => rewrite_expression(
            target,
            namespace,
            own_functions,
            own_structs,
            imports,
            aliases,
            imported_exports,
            path,
        )?,
        Expression::List(items) => {
            for item in items {
                rewrite_expression(
                    item,
                    namespace,
                    own_functions,
                    own_structs,
                    imports,
                    aliases,
                    imported_exports,
                    path,
                )?;
            }
        }
        Expression::Map(entries) => {
            for (_, value) in entries {
                rewrite_expression(
                    value,
                    namespace,
                    own_functions,
                    own_structs,
                    imports,
                    aliases,
                    imported_exports,
                    path,
                )?;
            }
        }
        Expression::Call { callee, arguments } => {
            rewrite_callee(
                callee,
                namespace,
                own_functions,
                own_structs,
                imports,
                aliases,
                imported_exports,
                path,
            )?;
            for argument in arguments {
                rewrite_expression(
                    argument,
                    namespace,
                    own_functions,
                    own_structs,
                    imports,
                    aliases,
                    imported_exports,
                    path,
                )?;
            }
        }
        Expression::Unary { operand, .. } => rewrite_expression(
            operand,
            namespace,
            own_functions,
            own_structs,
            imports,
            aliases,
            imported_exports,
            path,
        )?,
        Expression::Binary { left, right, .. } => {
            rewrite_expression(
                left,
                namespace,
                own_functions,
                own_structs,
                imports,
                aliases,
                imported_exports,
                path,
            )?;
            rewrite_expression(
                right,
                namespace,
                own_functions,
                own_structs,
                imports,
                aliases,
                imported_exports,
                path,
            )?;
        }
        Expression::Pipeline { input, stages } => {
            rewrite_expression(
                input,
                namespace,
                own_functions,
                own_structs,
                imports,
                aliases,
                imported_exports,
                path,
            )?;
            for stage in stages {
                match stage {
                    PipelineStage::Call { callee, arguments } => {
                        rewrite_callee(
                            callee,
                            namespace,
                            own_functions,
                            own_structs,
                            imports,
                            aliases,
                            imported_exports,
                            path,
                        )?;
                        for argument in arguments {
                            rewrite_expression(
                                argument,
                                namespace,
                                own_functions,
                                own_structs,
                                imports,
                                aliases,
                                imported_exports,
                                path,
                            )?;
                        }
                    }
                    PipelineStage::Fallback(fallback) => rewrite_expression(
                        fallback,
                        namespace,
                        own_functions,
                        own_structs,
                        imports,
                        aliases,
                        imported_exports,
                        path,
                    )?,
                    PipelineStage::FallbackCall { callee, arguments } => {
                        rewrite_callee(
                            callee,
                            namespace,
                            own_functions,
                            own_structs,
                            imports,
                            aliases,
                            imported_exports,
                            path,
                        )?;
                        for argument in arguments {
                            rewrite_expression(
                                argument,
                                namespace,
                                own_functions,
                                own_structs,
                                imports,
                                aliases,
                                imported_exports,
                                path,
                            )?;
                        }
                    }
                    PipelineStage::OptionResultCall {
                        callee, arguments, ..
                    } => {
                        rewrite_callee(
                            callee,
                            namespace,
                            own_functions,
                            own_structs,
                            imports,
                            aliases,
                            imported_exports,
                            path,
                        )?;
                        for argument in arguments {
                            rewrite_expression(
                                argument,
                                namespace,
                                own_functions,
                                own_structs,
                                imports,
                                aliases,
                                imported_exports,
                                path,
                            )?;
                        }
                    }
                    PipelineStage::FilterCall { callee, arguments } => {
                        rewrite_callee(
                            callee,
                            namespace,
                            own_functions,
                            own_structs,
                            imports,
                            aliases,
                            imported_exports,
                            path,
                        )?;
                        for argument in arguments {
                            rewrite_expression(
                                argument,
                                namespace,
                                own_functions,
                                own_structs,
                                imports,
                                aliases,
                                imported_exports,
                                path,
                            )?;
                        }
                    }
                    PipelineStage::FilterMapCall { callee, arguments } => {
                        rewrite_callee(
                            callee,
                            namespace,
                            own_functions,
                            own_structs,
                            imports,
                            aliases,
                            imported_exports,
                            path,
                        )?;
                        for argument in arguments {
                            rewrite_expression(
                                argument,
                                namespace,
                                own_functions,
                                own_structs,
                                imports,
                                aliases,
                                imported_exports,
                                path,
                            )?;
                        }
                    }
                    PipelineStage::ForEachCall { callee, arguments } => {
                        rewrite_callee(
                            callee,
                            namespace,
                            own_functions,
                            own_structs,
                            imports,
                            aliases,
                            imported_exports,
                            path,
                        )?;
                        for argument in arguments {
                            rewrite_expression(
                                argument,
                                namespace,
                                own_functions,
                                own_structs,
                                imports,
                                aliases,
                                imported_exports,
                                path,
                            )?;
                        }
                    }
                    PipelineStage::FoldCall {
                        callee,
                        initial,
                        arguments,
                    } => {
                        rewrite_callee(
                            callee,
                            namespace,
                            own_functions,
                            own_structs,
                            imports,
                            aliases,
                            imported_exports,
                            path,
                        )?;
                        rewrite_expression(
                            initial,
                            namespace,
                            own_functions,
                            own_structs,
                            imports,
                            aliases,
                            imported_exports,
                            path,
                        )?;
                        for argument in arguments {
                            rewrite_expression(
                                argument,
                                namespace,
                                own_functions,
                                own_structs,
                                imports,
                                aliases,
                                imported_exports,
                                path,
                            )?;
                        }
                    }
                    PipelineStage::Fail { body, .. } => rewrite_statements(
                        body,
                        namespace,
                        own_functions,
                        own_structs,
                        imports,
                        aliases,
                        imported_exports,
                        path,
                    )?,
                    PipelineStage::Bind { .. }
                    | PipelineStage::Return
                    | PipelineStage::Propagate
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
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn rewrite_callee(
    callee: &mut Expression,
    namespace: &str,
    own_functions: &HashSet<String>,
    own_structs: &HashSet<String>,
    imports: &[String],
    aliases: &HashMap<String, String>,
    imported_exports: &HashMap<String, Exports>,
    path: &Path,
) -> Result<(), String> {
    match callee {
        Expression::Name(name) if own_functions.contains(name) || own_structs.contains(name) => {
            *name = format!("{namespace}{name}");
        }
        Expression::Field { target, name } => {
            if let Expression::Name(alias) = target.as_ref() {
                if own_structs.contains(alias) {
                    **target = Expression::Name(format!("{namespace}{alias}"));
                } else if let Some(import_namespace) = aliases.get(alias) {
                    if let Some(exports) = imported_exports.get(alias) {
                        if exports.functions.contains(name) || exports.structs.contains(name) {
                            *callee = Expression::Name(format!("{import_namespace}{name}"));
                        } else {
                            return Err(format!(
                                "{}: module `{alias}` has no public member `{name}`",
                                path.display()
                            ));
                        }
                    } else {
                        **target = Expression::Name(import_namespace.clone());
                    }
                } else if !imports.iter().any(|import| import == alias) {
                    return Err(format!(
                        "{}: module `{alias}` must be imported with `use {alias}`",
                        path.display()
                    ));
                }
            }
        }
        _ => {}
    }
    Ok(())
}
