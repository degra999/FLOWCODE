use std::env;
use std::fs;
use std::io;
use std::path::Path;
use std::process::ExitCode;

use flowcode::compiler::{FrontendError, check_project};
use flowcode::diagnostics::{SourceFile, render};
use flowcode::formatter::format_source;
use flowcode::lexer::lex;
use flowcode::modules::load_project;
use flowcode::repl;

fn main() -> ExitCode {
    let arguments = match env::args_os()
        .skip(1)
        .map(|argument| argument.into_string())
        .collect::<Result<Vec<_>, _>>()
    {
        Ok(arguments) => arguments,
        Err(_) => {
            eprintln!("flow: command-line arguments must be valid UTF-8");
            return ExitCode::from(2);
        }
    };
    let mut args = arguments.into_iter();
    let Some(command) = args.next() else {
        eprintln!(
            "usage: flow <lex|parse|check|run|build|exec|test|debug|app|fmt|repl|lsp|pkg|new> <target> [options] [-- <program-args...> (run/exec/debug/app only)]"
        );
        return ExitCode::from(2);
    };
    if !matches!(
        command.as_str(),
        "lex"
            | "parse"
            | "check"
            | "run"
            | "build"
            | "exec"
            | "test"
            | "debug"
            | "app"
            | "fmt"
            | "repl"
            | "lsp"
            | "pkg"
            | "new"
    ) {
        eprintln!(
            "unknown command {command:?}; available commands: lex, parse, check, run, build, exec, test, debug, app, fmt, repl, lsp, pkg, new"
        );
        return ExitCode::from(2);
    }
    let remaining: Vec<_> = args.collect();
    if command == "repl" {
        if !remaining.is_empty() {
            eprintln!("usage: flow repl");
            return ExitCode::from(2);
        }
        return match std::env::current_dir() {
            Ok(root) => match repl::run(
                io::stdin().lock(),
                io::stdout().lock(),
                io::stderr().lock(),
                root,
            ) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("flow: REPL I/O error: {error}");
                    ExitCode::FAILURE
                }
            },
            Err(error) => {
                eprintln!("flow: cannot determine project root: {error}");
                ExitCode::FAILURE
            }
        };
    }
    if command == "lsp" {
        if !remaining.is_empty() {
            eprintln!("usage: flow lsp");
            return ExitCode::from(2);
        }
        return match flowcode::lsp::run_stdio() {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("flow lsp: I/O error: {error}");
                ExitCode::FAILURE
            }
        };
    }
    if command == "pkg" {
        return run_pkg_command(&remaining);
    }
    if command == "new" {
        return run_new_command(&remaining);
    }
    if command == "build" {
        return run_build_command(&remaining);
    }
    if command == "exec" {
        return run_exec_command(&remaining);
    }
    if command == "test" {
        return run_test_command(&remaining);
    }
    if command == "debug" {
        return run_debug_command(&remaining);
    }
    if command == "app" {
        return run_app_command(&remaining);
    }
    let (command_arguments, program_arguments) = if command == "run" {
        match remaining.iter().position(|argument| argument == "--") {
            Some(separator) => (&remaining[..separator], remaining[separator + 1..].to_vec()),
            None => (&remaining[..], Vec::new()),
        }
    } else {
        (&remaining[..], Vec::new())
    };
    let allow_process = command_arguments
        .iter()
        .any(|argument| argument == "--allow-process");
    let check_format = command_arguments
        .iter()
        .any(|argument| argument == "--check");
    let suppress_warnings = command_arguments
        .iter()
        .any(|argument| argument == "--no-warnings");
    let paths: Vec<_> = command_arguments
        .iter()
        .filter(|argument| {
            argument.as_str() != "--allow-process"
                && argument.as_str() != "--no-warnings"
                && argument.as_str() != "--check"
        })
        .collect();
    if allow_process && command != "run"
        || check_format && command != "fmt"
        || suppress_warnings && command != "check" && command != "run"
    {
        eprintln!(
            "--allow-process is only valid with `flow run`, `flow exec`, `flow test`, `flow debug`, or `flow app run`; --no-warnings is only valid with `flow check`, `flow run`, or `flow build`; --check is only valid with `flow fmt`"
        );
        return ExitCode::from(2);
    }
    if command_arguments.iter().any(|argument| {
        argument.starts_with("--")
            && argument != "--allow-process"
            && argument != "--no-warnings"
            && argument != "--check"
    }) || paths.len() != 1
    {
        eprintln!(
            "usage: flow <lex|parse|check|run|fmt> <file.flow> [--allow-process|--no-warnings|--check] [-- <program-args...> (run only)]"
        );
        return ExitCode::from(2);
    }
    let path = paths[0];

    if command == "lex" || command == "fmt" {
        let source = match fs::read_to_string(path) {
            Ok(source) => source,
            Err(error) => {
                eprintln!("flow: cannot read {path:?}: {error}");
                return ExitCode::FAILURE;
            }
        };
        let sources = vec![SourceFile {
            path: fs::canonicalize(path).unwrap_or_else(|_| Path::new(path).to_path_buf()),
            text: source.clone(),
        }];
        if command == "fmt" {
            return match format_source(&source) {
                Ok(formatted) if check_format && formatted == source => ExitCode::SUCCESS,
                Ok(_) if check_format => {
                    eprintln!("flow: {path} is not formatted");
                    ExitCode::FAILURE
                }
                Ok(formatted) => match fs::write(path, formatted) {
                    Ok(()) => ExitCode::SUCCESS,
                    Err(error) => {
                        eprintln!("flow: cannot write {path:?}: {error}");
                        ExitCode::FAILURE
                    }
                },
                Err(error) => {
                    eprintln!(
                        "{}",
                        render("error", &error.message, error.position, &sources)
                    );
                    ExitCode::FAILURE
                }
            };
        }
        match lex(&source) {
            Ok(tokens) => {
                for token in tokens {
                    println!(
                        "{}:{}\t{:?}",
                        token.position.line, token.position.column, token.kind
                    );
                }
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!(
                    "{}",
                    render("error", &error.kind.to_string(), error.position, &sources)
                );
                ExitCode::FAILURE
            }
        }
    } else if command == "parse" {
        match load_project(path) {
            Ok(project) => {
                println!("{:#?}", project.module);
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("flow: {error}");
                ExitCode::FAILURE
            }
        }
    } else {
        match check_project(path) {
            Ok(project) => {
                if !suppress_warnings {
                    print_warnings(project.warnings(), project.sources());
                }
                if command == "check" {
                    println!("{path}: type check passed");
                    return ExitCode::SUCCESS;
                }
                let project_root = match project_root(path) {
                    Ok(root) => root,
                    Err(error) => {
                        eprintln!("flow: {path}: {error}");
                        return ExitCode::FAILURE;
                    }
                };
                let engine = match flowcode::embed::FlowEngine::from_checked_project_with_runtime_process_gate(
                    &project,
                    project_root,
                    cli_host_capabilities(allow_process),
                ) {
                    Ok(engine) => engine,
                    Err(error) => {
                        print_embed_error(&error);
                        return ExitCode::FAILURE;
                    }
                };
                match engine.run_main_with_io(
                    io::stdin().lock(),
                    io::stdout().lock(),
                    io::stderr().lock(),
                    program_arguments,
                    None,
                ) {
                    Ok(()) => ExitCode::SUCCESS,
                    Err(error) => {
                        if let (
                            flowcode::embed::EmbedError::Runtime {
                                message,
                                stack_trace,
                                ..
                            },
                            Some(position),
                        ) = (&error, engine.runtime_error_position(&error))
                        {
                            eprintln!("{}", render("error", message, position, project.sources()));
                            if stack_trace.len() > 1 {
                                eprintln!("stack trace:");
                                for frame in stack_trace.iter().rev() {
                                    eprintln!(
                                        "  at @{} ({}:{}:{})",
                                        frame.function, frame.file, frame.line, frame.column
                                    );
                                }
                            }
                        } else {
                            print_embed_error(&error);
                        }
                        ExitCode::FAILURE
                    }
                }
            }
            Err(FrontendError::Load(error)) => {
                eprintln!("flow: {error}");
                ExitCode::FAILURE
            }
            Err(FrontendError::Type { error, sources }) => {
                eprintln!(
                    "{}",
                    render("error", &error.message, error.position, &sources)
                );
                ExitCode::FAILURE
            }
        }
    }
}

fn project_root(path: &str) -> Result<std::path::PathBuf, String> {
    let entry =
        fs::canonicalize(path).map_err(|error| format!("cannot resolve entry file: {error}"))?;
    entry
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| format!("entry file has no parent directory: {entry:?}"))
}

fn print_warnings(warnings: &[flowcode::checker::TypeWarning], sources: &[SourceFile]) {
    for warning in warnings {
        eprintln!(
            "{}",
            render("warning", &warning.message, warning.position, sources)
        );
    }
}

fn run_build_command(args: &[String]) -> ExitCode {
    let mut entry: Option<&str> = None;
    let mut output_path: Option<&str> = None;
    let mut suppress_warnings = false;
    let mut strip_debug = false;
    let mut native_x64 = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--no-warnings" => suppress_warnings = true,
            "--debug" => strip_debug = false,
            "--release" | "--strip-debug" => strip_debug = true,
            "--native" => native_x64 = true,
            "-o" => {
                i += 1;
                let Some(path) = args.get(i) else {
                    eprintln!("flow build: `-o` requires an output path");
                    return ExitCode::from(2);
                };
                output_path = Some(path.as_str());
            }
            flag if flag.starts_with('-') => {
                eprintln!("flow build: unknown option {flag:?}");
                return ExitCode::from(2);
            }
            path if entry.is_none() => entry = Some(path),
            _ => {
                eprintln!(
                    "usage: flow build <file.flow> -o <out.flowc|out> [--no-warnings] [--debug|--release|--strip-debug] [--native]"
                );
                return ExitCode::from(2);
            }
        }
        i += 1;
    }
    let (Some(entry), Some(output_path)) = (entry, output_path) else {
        eprintln!(
            "usage: flow build <file.flow> -o <out.flowc|out> [--no-warnings] [--debug|--release|--strip-debug] [--native]"
        );
        return ExitCode::from(2);
    };
    let project = match check_project(entry) {
        Ok(project) => project,
        Err(FrontendError::Load(error)) => {
            eprintln!("flow: {error}");
            return ExitCode::FAILURE;
        }
        Err(FrontendError::Type { error, sources }) => {
            eprintln!(
                "{}",
                render("error", &error.message, error.position, &sources)
            );
            return ExitCode::FAILURE;
        }
    };
    if !suppress_warnings {
        print_warnings(project.warnings(), project.sources());
    }
    if native_x64 {
        let mut ir = match flowcode::ir::lower_project(&project) {
            Ok(ir) => ir,
            Err(error) => {
                eprintln!(
                    "{}",
                    render(
                        "error",
                        &error.message,
                        error.span.into(),
                        project.sources()
                    )
                );
                return ExitCode::FAILURE;
            }
        };
        if let Err(error) = flowcode::ir::verify(&ir) {
            eprintln!(
                "{}",
                render(
                    "error",
                    &error.message,
                    error.span.into(),
                    project.sources()
                )
            );
            return ExitCode::FAILURE;
        }
        if let Err(error) = flowcode::ir::optimize(&mut ir) {
            eprintln!(
                "{}",
                render(
                    "error",
                    &error.message,
                    error.span.into(),
                    project.sources()
                )
            );
            return ExitCode::FAILURE;
        }
        let elf_bytes = match flowcode::native_x64::compile_elf64(&ir) {
            Ok(bytes) => bytes,
            Err(error) => {
                eprintln!("flow build --native: {error}");
                return ExitCode::FAILURE;
            }
        };
        if let Err(error) = fs::write(output_path, &elf_bytes) {
            eprintln!("flow build: cannot write {output_path:?}: {error}");
            return ExitCode::FAILURE;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(output_path, fs::Permissions::from_mode(0o755));
        }
        println!(
            "{entry}: built native ELF64 {output_path} ({} bytes)",
            elf_bytes.len()
        );
        return ExitCode::SUCCESS;
    }
    let artifact =
        match flowcode::compiler::compile(&project, flowcode::compiler::Backend::BytecodeV1) {
            Ok(artifact) => artifact,
            Err(error) => {
                eprintln!(
                    "{}",
                    render("error", &error.message, error.position, project.sources())
                );
                return ExitCode::FAILURE;
            }
        };
    let Some(raw_bytes) = artifact.as_bytes() else {
        eprintln!("flow build: backend did not emit serializable bytecode");
        return ExitCode::FAILURE;
    };
    let output_bytes = if strip_debug {
        match flowcode::artifact::strip_debug_bytes(raw_bytes) {
            Ok(stripped) => stripped,
            Err(error) => {
                eprintln!("flow build: failed to strip debug symbols: {error}");
                return ExitCode::FAILURE;
            }
        }
    } else {
        raw_bytes.to_vec()
    };
    if let Err(error) = fs::write(output_path, &output_bytes) {
        eprintln!("flow build: cannot write {output_path:?}: {error}");
        return ExitCode::FAILURE;
    }
    let mode = if strip_debug { "release" } else { "debug" };
    println!(
        "{entry}: built {output_path} ({} bytes, {mode})",
        output_bytes.len()
    );
    ExitCode::SUCCESS
}

fn cli_host_capabilities(allow_process: bool) -> flowcode::embed::HostCapabilities {
    flowcode::embed::HostCapabilities::deny_all()
        .allow_filesystem(true)
        .allow_stdin(true)
        .allow_stdout(true)
        .allow_stderr(true)
        .allow_clock(true)
        .allow_cli_args(true)
        .allow_process(allow_process)
}

fn print_embed_error(error: &flowcode::embed::EmbedError) {
    match error {
        flowcode::embed::EmbedError::Runtime {
            message,
            line,
            column,
            stack_trace,
        } => {
            eprintln!("error: {message} at {line}:{column}");
            if !stack_trace.is_empty() {
                eprintln!("stack trace:");
                for frame in stack_trace.iter().rev() {
                    eprintln!(
                        "  at @{} ({}:{}:{})",
                        frame.function, frame.file, frame.line, frame.column
                    );
                }
            }
        }
        other => eprintln!("error: {other}"),
    }
}

fn run_exec_command(args: &[String]) -> ExitCode {
    let (command_args, program_args) = match args.iter().position(|arg| arg == "--") {
        Some(sep) => (&args[..sep], args[sep + 1..].to_vec()),
        None => (args, Vec::new()),
    };
    let mut allow_process = false;
    let mut artifact_path: Option<&str> = None;
    for arg in command_args {
        if arg == "--allow-process" {
            allow_process = true;
        } else if arg.starts_with('-') {
            eprintln!("flow exec: unknown option {arg:?}");
            return ExitCode::from(2);
        } else if artifact_path.is_none() {
            artifact_path = Some(arg.as_str());
        } else {
            eprintln!("usage: flow exec <program.flowc> [--allow-process] [-- <program-args...>]");
            return ExitCode::from(2);
        }
    }
    let Some(artifact_path) = artifact_path else {
        eprintln!("usage: flow exec <program.flowc> [--allow-process] [-- <program-args...>]");
        return ExitCode::from(2);
    };
    let bytes = match fs::read(artifact_path) {
        Ok(bytes) => bytes,
        Err(error) => {
            eprintln!("flow exec: cannot read {artifact_path:?}: {error}");
            return ExitCode::FAILURE;
        }
    };
    let root = match project_root(artifact_path) {
        Ok(root) => root,
        Err(error) => {
            eprintln!("flow exec: {error}");
            return ExitCode::FAILURE;
        }
    };
    let engine = match flowcode::embed::FlowEngine::from_artifact_bytes(
        &bytes,
        root,
        cli_host_capabilities(allow_process),
    ) {
        Ok(engine) => engine,
        Err(flowcode::embed::EmbedError::InvalidArtifact(msg)) => {
            eprintln!("flow exec: invalid artifact {artifact_path:?}: {msg}");
            return ExitCode::FAILURE;
        }
        Err(error) => {
            print_embed_error(&error);
            return ExitCode::FAILURE;
        }
    };
    match engine.run_main_with_io(
        io::stdin().lock(),
        io::stdout().lock(),
        io::stderr().lock(),
        program_args,
        None,
    ) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            print_embed_error(&error);
            ExitCode::FAILURE
        }
    }
}

fn run_test_command(args: &[String]) -> ExitCode {
    let mut target: Option<&str> = None;
    let mut filter: Option<String> = None;
    let mut backend = flowcode::test_runner::TestBackend::BytecodeV1;
    let mut json = false;
    let mut allow_process = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--filter" => {
                i += 1;
                let Some(value) = args.get(i) else {
                    eprintln!("flow test: `--filter` requires a pattern");
                    return ExitCode::from(2);
                };
                filter = Some(value.clone());
            }
            "--backend" => {
                i += 1;
                let Some(value) = args.get(i) else {
                    eprintln!("flow test: `--backend` requires `vm` or `interp`");
                    return ExitCode::from(2);
                };
                backend = match value.as_str() {
                    "vm" | "bytecode" => flowcode::test_runner::TestBackend::BytecodeV1,
                    "interp" | "interpreter" => flowcode::test_runner::TestBackend::Interpreter,
                    other => {
                        eprintln!(
                            "flow test: unknown backend {other:?} (expected `vm` or `interp`)"
                        );
                        return ExitCode::from(2);
                    }
                };
            }
            "--json" => json = true,
            "--allow-process" => allow_process = true,
            flag if flag.starts_with('-') => {
                eprintln!("flow test: unknown option {flag:?}");
                return ExitCode::from(2);
            }
            path if target.is_none() => target = Some(path),
            _ => {
                eprintln!(
                    "usage: flow test [path] [--filter <pattern>] [--backend vm|interp] [--json] [--allow-process]"
                );
                return ExitCode::from(2);
            }
        }
        i += 1;
    }
    let path = Path::new(target.unwrap_or("."));
    let options = flowcode::test_runner::TestOptions {
        filter,
        backend,
        allow_process,
        json,
    };
    match flowcode::test_runner::run_suite(path, &options) {
        Ok(report) => {
            if json {
                println!("{}", flowcode::test_runner::format_json(&report));
            } else {
                print!("{}", flowcode::test_runner::format_human(&report));
            }
            if report.is_ok() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Err(error) => {
            eprintln!("flow test: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run_debug_command(args: &[String]) -> ExitCode {
    let (command_args, program_args) = match args.iter().position(|arg| arg == "--") {
        Some(sep) => (&args[..sep], args[sep + 1..].to_vec()),
        None => (args, Vec::new()),
    };
    let mut allow_process = false;
    let mut json = false;
    let mut target: Option<&str> = None;
    for arg in command_args {
        match arg.as_str() {
            "--allow-process" => allow_process = true,
            "--json" => json = true,
            flag if flag.starts_with('-') => {
                eprintln!("flow debug: unknown option {flag:?}");
                return ExitCode::from(2);
            }
            path if target.is_none() => target = Some(path),
            _ => {
                eprintln!(
                    "usage: flow debug <file.flow|program.flowc> [--json] [--allow-process] [-- <program-args...>]"
                );
                return ExitCode::from(2);
            }
        }
    }
    let Some(target) = target else {
        eprintln!(
            "usage: flow debug <file.flow|program.flowc> [--json] [--allow-process] [-- <program-args...>]"
        );
        return ExitCode::from(2);
    };
    let engine = if target.ends_with(".flowc") {
        let bytes = match fs::read(target) {
            Ok(bytes) => bytes,
            Err(error) => {
                eprintln!("flow debug: cannot read {target:?}: {error}");
                return ExitCode::FAILURE;
            }
        };
        let root = match project_root(target) {
            Ok(root) => root,
            Err(error) => {
                eprintln!("flow debug: {error}");
                return ExitCode::FAILURE;
            }
        };
        match flowcode::embed::FlowEngine::from_artifact_bytes(
            &bytes,
            root,
            cli_host_capabilities(allow_process),
        ) {
            Ok(engine) => engine,
            Err(flowcode::embed::EmbedError::InvalidArtifact(msg)) => {
                eprintln!("flow debug: invalid artifact {target:?}: {msg}");
                return ExitCode::FAILURE;
            }
            Err(error) => {
                print_embed_error(&error);
                return ExitCode::FAILURE;
            }
        }
    } else {
        match flowcode::embed::FlowEngine::from_source_file(
            Path::new(target),
            cli_host_capabilities(allow_process),
        ) {
            Ok(engine) => engine,
            Err(error) => {
                print_embed_error(&error);
                return ExitCode::FAILURE;
            }
        }
    };
    let mut session = flowcode::debugger::DebugSession::new(
        io::stdin().lock(),
        io::stdout().lock(),
        engine.source_paths().to_vec(),
        json,
    );
    match engine.debug_main_with_io(
        &mut session,
        io::empty(),
        io::stdout().lock(),
        io::stderr().lock(),
        program_args,
    ) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            print_embed_error(&error);
            ExitCode::FAILURE
        }
    }
}

fn run_app_command(args: &[String]) -> ExitCode {
    let Some((subcmd, rest)) = args.split_first() else {
        eprintln!(
            "usage: flow app <check|run|build|test|debug> <flowapp.toml> [options] [-- <program-args...>]"
        );
        return ExitCode::from(2);
    };
    match subcmd.as_str() {
        "check" => {
            if rest.len() != 1 || rest[0].starts_with('-') {
                eprintln!("usage: flow app check <flowapp.toml>");
                return ExitCode::from(2);
            }
            let manifest_path = Path::new(&rest[0]);
            let (manifest, engine) = match flowcode::embed::FlowEngine::from_manifest(
                manifest_path,
                cli_host_capabilities(true),
            ) {
                Ok(res) => res,
                Err(error) => {
                    eprintln!("flow app check: {error}");
                    return ExitCode::FAILURE;
                }
            };
            if let Some(ui) = &manifest.ui
                && !ui.is_file()
            {
                eprintln!("flow app check: missing UI schema {}", ui.display());
                return ExitCode::FAILURE;
            }
            let caps = engine.required_capabilities();
            let exports = engine.exported_functions();
            println!(
                "app {} v{}: ok (entry={}, exports={}, capabilities=[{}])",
                manifest.name,
                manifest.version,
                manifest.entry.display(),
                exports.join(", "),
                caps.join(", ")
            );
            ExitCode::SUCCESS
        }
        "run" => {
            let (cmd_args, program_args) = match rest.iter().position(|arg| arg == "--") {
                Some(sep) => (&rest[..sep], rest[sep + 1..].to_vec()),
                None => (rest, Vec::new()),
            };
            let mut allow_process = false;
            let mut manifest_arg: Option<&str> = None;
            for arg in cmd_args {
                if arg == "--allow-process" {
                    allow_process = true;
                } else if arg.starts_with('-') {
                    eprintln!("flow app run: unknown option {arg:?}");
                    return ExitCode::from(2);
                } else if manifest_arg.is_none() {
                    manifest_arg = Some(arg.as_str());
                } else {
                    eprintln!(
                        "usage: flow app run <flowapp.toml> [--allow-process] [-- <program-args...>]"
                    );
                    return ExitCode::from(2);
                }
            }
            let Some(manifest_arg) = manifest_arg else {
                eprintln!(
                    "usage: flow app run <flowapp.toml> [--allow-process] [-- <program-args...>]"
                );
                return ExitCode::from(2);
            };
            // Manifest acts as the strict upper bound even when --allow-process is supplied.
            let (_, engine) = match flowcode::embed::FlowEngine::from_manifest(
                Path::new(manifest_arg),
                cli_host_capabilities(allow_process),
            ) {
                Ok(res) => res,
                Err(error) => {
                    print_embed_error(&error);
                    return ExitCode::FAILURE;
                }
            };
            match engine.run_main_with_io(
                io::stdin().lock(),
                io::stdout().lock(),
                io::stderr().lock(),
                program_args,
                None,
            ) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    print_embed_error(&error);
                    ExitCode::FAILURE
                }
            }
        }
        "build" => {
            let mut manifest_arg: Option<&str> = None;
            let mut output_path: Option<&str> = None;
            let mut strip_debug = false;
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--debug" => strip_debug = false,
                    "--release" | "--strip-debug" => strip_debug = true,
                    "-o" => {
                        i += 1;
                        let Some(path) = rest.get(i) else {
                            eprintln!("flow app build: `-o` requires an output path");
                            return ExitCode::from(2);
                        };
                        output_path = Some(path.as_str());
                    }
                    flag if flag.starts_with('-') => {
                        eprintln!("flow app build: unknown option {flag:?}");
                        return ExitCode::from(2);
                    }
                    path if manifest_arg.is_none() => manifest_arg = Some(path),
                    _ => {
                        eprintln!(
                            "usage: flow app build <flowapp.toml> -o <out.flowc> [--debug|--release|--strip-debug]"
                        );
                        return ExitCode::from(2);
                    }
                }
                i += 1;
            }
            let (Some(manifest_arg), Some(output_path)) = (manifest_arg, output_path) else {
                eprintln!(
                    "usage: flow app build <flowapp.toml> -o <out.flowc> [--debug|--release|--strip-debug]"
                );
                return ExitCode::from(2);
            };
            let (manifest, engine) = match flowcode::embed::FlowEngine::from_manifest(
                Path::new(manifest_arg),
                cli_host_capabilities(true),
            ) {
                Ok(res) => res,
                Err(error) => {
                    eprintln!("flow app build: {error}");
                    return ExitCode::FAILURE;
                }
            };
            let bytes = engine.artifact_bytes(strip_debug);
            if let Err(error) = fs::write(output_path, &bytes) {
                eprintln!("flow app build: cannot write {output_path:?}: {error}");
                return ExitCode::FAILURE;
            }
            let mode = if strip_debug { "release" } else { "debug" };
            println!(
                "{}: built {output_path} ({} bytes, {mode})",
                manifest.name,
                bytes.len()
            );
            ExitCode::SUCCESS
        }
        "test" => {
            let mut json = false;
            let mut manifest_arg: Option<&str> = None;
            for arg in rest {
                if arg == "--json" {
                    json = true;
                } else if arg.starts_with('-') {
                    eprintln!("flow app test: unknown option {arg:?}");
                    return ExitCode::from(2);
                } else if manifest_arg.is_none() {
                    manifest_arg = Some(arg.as_str());
                } else {
                    eprintln!("usage: flow app test <flowapp.toml> [--json]");
                    return ExitCode::from(2);
                }
            }
            let Some(manifest_arg) = manifest_arg else {
                eprintln!("usage: flow app test <flowapp.toml> [--json]");
                return ExitCode::from(2);
            };
            let manifest_path = Path::new(manifest_arg);
            let manifest = match flowcode::embed::AppManifest::load(manifest_path) {
                Ok(m) => m,
                Err(error) => {
                    eprintln!("flow app test: {error}");
                    return ExitCode::FAILURE;
                }
            };
            let app_dir = manifest_path.parent().unwrap_or_else(|| Path::new("."));
            let options = flowcode::test_runner::TestOptions {
                allow_process: manifest.capabilities.process,
                json,
                ..flowcode::test_runner::TestOptions::default()
            };
            match flowcode::test_runner::run_suite(app_dir, &options) {
                Ok(report) => {
                    if json {
                        println!("{}", flowcode::test_runner::format_json(&report));
                    } else {
                        print!("{}", flowcode::test_runner::format_human(&report));
                    }
                    if report.is_ok() {
                        ExitCode::SUCCESS
                    } else {
                        ExitCode::FAILURE
                    }
                }
                Err(error) => {
                    eprintln!("flow app test: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        "debug" => {
            let (cmd_args, program_args) = match rest.iter().position(|arg| arg == "--") {
                Some(sep) => (&rest[..sep], rest[sep + 1..].to_vec()),
                None => (rest, Vec::new()),
            };
            let mut allow_process = false;
            let mut json = false;
            let mut manifest_arg: Option<&str> = None;
            for arg in cmd_args {
                match arg.as_str() {
                    "--allow-process" => allow_process = true,
                    "--json" => json = true,
                    flag if flag.starts_with('-') => {
                        eprintln!("flow app debug: unknown option {flag:?}");
                        return ExitCode::from(2);
                    }
                    path if manifest_arg.is_none() => manifest_arg = Some(path),
                    _ => {
                        eprintln!(
                            "usage: flow app debug <flowapp.toml> [--json] [--allow-process] [-- <program-args...>]"
                        );
                        return ExitCode::from(2);
                    }
                }
            }
            let Some(manifest_arg) = manifest_arg else {
                eprintln!(
                    "usage: flow app debug <flowapp.toml> [--json] [--allow-process] [-- <program-args...>]"
                );
                return ExitCode::from(2);
            };
            let (_, engine) = match flowcode::embed::FlowEngine::from_manifest(
                Path::new(manifest_arg),
                cli_host_capabilities(allow_process),
            ) {
                Ok(res) => res,
                Err(error) => {
                    print_embed_error(&error);
                    return ExitCode::FAILURE;
                }
            };
            let mut session = flowcode::debugger::DebugSession::new(
                io::stdin().lock(),
                io::stdout().lock(),
                engine.source_paths().to_vec(),
                json,
            );
            match engine.debug_main_with_io(
                &mut session,
                io::empty(),
                io::stdout().lock(),
                io::stderr().lock(),
                program_args,
            ) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    print_embed_error(&error);
                    ExitCode::FAILURE
                }
            }
        }
        other => {
            eprintln!(
                "flow app: unknown subcommand {other:?}; available: check, run, build, test, debug"
            );
            ExitCode::from(2)
        }
    }
}

fn run_pkg_command(args: &[String]) -> ExitCode {
    let Some((subcommand, rest)) = args.split_first() else {
        eprintln!("usage: flow pkg <pack|verify|info|diff> ...");
        return ExitCode::from(2);
    };
    match subcommand.as_str() {
        "pack" => {
            let mut input: Option<&str> = None;
            let mut output: Option<&str> = None;
            let mut name_override: Option<&str> = None;
            let mut version_override: Option<&str> = None;
            let mut release = false;
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "-o" | "--output" => {
                        i += 1;
                        let Some(val) = rest.get(i) else {
                            eprintln!("flow pkg pack: missing path after -o/--output");
                            return ExitCode::from(2);
                        };
                        output = Some(val.as_str());
                    }
                    "--name" => {
                        i += 1;
                        let Some(val) = rest.get(i) else {
                            eprintln!("flow pkg pack: missing value after --name");
                            return ExitCode::from(2);
                        };
                        name_override = Some(val.as_str());
                    }
                    "--version" => {
                        i += 1;
                        let Some(val) = rest.get(i) else {
                            eprintln!("flow pkg pack: missing value after --version");
                            return ExitCode::from(2);
                        };
                        version_override = Some(val.as_str());
                    }
                    "--release" | "--strip-debug" => release = true,
                    flag if flag.starts_with('-') => {
                        eprintln!("flow pkg pack: unknown option {flag:?}");
                        return ExitCode::from(2);
                    }
                    path if input.is_none() => input = Some(path),
                    _ => {
                        eprintln!(
                            "usage: flow pkg pack <entry.flow|flowapp.toml> -o <out.flowpkg> [--name N] [--version X.Y.Z] [--release]"
                        );
                        return ExitCode::from(2);
                    }
                }
                i += 1;
            }
            let (Some(input), Some(output)) = (input, output) else {
                eprintln!(
                    "usage: flow pkg pack <entry.flow|flowapp.toml> -o <out.flowpkg> [--name N] [--version X.Y.Z] [--release]"
                );
                return ExitCode::from(2);
            };
            let pkg = match flowcode::package::pack_project(
                Path::new(input),
                name_override,
                version_override,
                release,
            ) {
                Ok(p) => p,
                Err(error) => {
                    eprintln!("flow pkg pack: {error}");
                    return ExitCode::FAILURE;
                }
            };
            let bytes = match flowcode::package::encode_package(&pkg) {
                Ok(b) => b,
                Err(error) => {
                    eprintln!("flow pkg pack: {error}");
                    return ExitCode::FAILURE;
                }
            };
            if let Err(error) = fs::write(output, &bytes) {
                eprintln!("flow pkg pack: cannot write {output:?}: {error}");
                return ExitCode::FAILURE;
            }
            println!(
                "packed {} {} ({} bytes) -> {output}",
                pkg.name,
                pkg.version,
                bytes.len()
            );
            ExitCode::SUCCESS
        }
        "verify" => {
            if rest.len() != 1 {
                eprintln!("usage: flow pkg verify <bundle.flowpkg>");
                return ExitCode::from(2);
            }
            let bytes = match fs::read(&rest[0]) {
                Ok(b) => b,
                Err(error) => {
                    eprintln!("flow pkg verify: cannot read {:?}: {error}", rest[0]);
                    return ExitCode::FAILURE;
                }
            };
            match flowcode::package::decode_and_verify_package(
                &bytes,
                flowcode::artifact::ABI_VERSION,
            ) {
                Ok(pkg) => {
                    println!("{}: verified ({} {})", rest[0], pkg.name, pkg.version);
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("flow pkg verify: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        "info" => {
            if rest.len() != 1 {
                eprintln!("usage: flow pkg info <bundle.flowpkg>");
                return ExitCode::from(2);
            }
            let bytes = match fs::read(&rest[0]) {
                Ok(b) => b,
                Err(error) => {
                    eprintln!("flow pkg info: cannot read {:?}: {error}", rest[0]);
                    return ExitCode::FAILURE;
                }
            };
            match flowcode::package::decode_and_verify_package(
                &bytes,
                flowcode::artifact::ABI_VERSION,
            ) {
                Ok(pkg) => {
                    print!("{}", flowcode::package::format_package_info(&pkg));
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("flow pkg info: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        "diff" => {
            if rest.len() != 2 {
                eprintln!("usage: flow pkg diff <old.flowpkg> <new.flowpkg>");
                return ExitCode::from(2);
            }
            let old_bytes = match fs::read(&rest[0]) {
                Ok(b) => b,
                Err(error) => {
                    eprintln!("flow pkg diff: cannot read {:?}: {error}", rest[0]);
                    return ExitCode::FAILURE;
                }
            };
            let new_bytes = match fs::read(&rest[1]) {
                Ok(b) => b,
                Err(error) => {
                    eprintln!("flow pkg diff: cannot read {:?}: {error}", rest[1]);
                    return ExitCode::FAILURE;
                }
            };
            let old_pkg = match flowcode::package::decode_and_verify_package(
                &old_bytes,
                flowcode::artifact::ABI_VERSION,
            ) {
                Ok(p) => p,
                Err(error) => {
                    eprintln!("flow pkg diff: old package invalid: {error}");
                    return ExitCode::FAILURE;
                }
            };
            let new_pkg = match flowcode::package::decode_and_verify_package(
                &new_bytes,
                flowcode::artifact::ABI_VERSION,
            ) {
                Ok(p) => p,
                Err(error) => {
                    eprintln!("flow pkg diff: new package invalid: {error}");
                    return ExitCode::FAILURE;
                }
            };
            match flowcode::package::check_upgrade_compat(&old_pkg, &new_pkg) {
                Ok(report) => {
                    println!("relation: {:?}", report.relation);
                    println!("abi_changed: {}", report.abi_changed);
                    if report.newly_requested_capabilities.is_empty() {
                        println!("new_capabilities: none");
                    } else {
                        println!(
                            "new_capabilities: {}",
                            report.newly_requested_capabilities.join(", ")
                        );
                    }
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("flow pkg diff: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        other => {
            eprintln!(
                "flow pkg: unknown subcommand {other:?}; available: pack, verify, info, diff"
            );
            ExitCode::from(2)
        }
    }
}

fn run_new_command(args: &[String]) -> ExitCode {
    if args.len() != 2 {
        eprintln!("usage: flow new <cli|app> <directory>");
        return ExitCode::from(2);
    }
    let template = &args[0];
    let dir = Path::new(&args[1]);
    let name = dir
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("flow_project");
    match flowcode::package::scaffold_project(template, dir, name) {
        Ok(()) => {
            println!("created FlowCode {template} project at {}", dir.display());
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("flow new: {error}");
            ExitCode::FAILURE
        }
    }
}
