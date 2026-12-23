use std::io::{self, BufRead, Write};
use std::path::Path;

use crate::compiler::{FrontendError, check_module};
use crate::diagnostics::{SourceFile, render};
use crate::embed::{FlowEngine, HostCapabilities};
use crate::parser::parse;

const PRELUDE: &str =
    "use io\nuse fs\nuse text\nuse collections\nuse convert\nuse math\nuse sys\n@main\n";

pub fn run<R: BufRead, W: Write, E: Write>(
    mut input: R,
    mut output: W,
    mut diagnostics: E,
    project_root: impl AsRef<Path>,
) -> io::Result<()> {
    let root = project_root.as_ref();
    let mut cell = Vec::new();
    let mut line = String::new();
    let mut continuation = false;

    writeln!(
        output,
        "FlowCode REPL (cell scope resets after each run; :help for help)"
    )?;
    loop {
        write!(output, "{}", if continuation { "....> " } else { "flow> " })?;
        output.flush()?;
        line.clear();
        if input.read_line(&mut line)? == 0 {
            if !cell.is_empty() {
                execute_cell(&cell, root, &mut output, &mut diagnostics)?;
            }
            writeln!(output)?;
            return Ok(());
        }

        let trimmed = line.trim();
        if cell.is_empty() {
            match trimmed {
                ":quit" | ":q" => {
                    writeln!(output, "Bye.")?;
                    return Ok(());
                }
                ":help" => {
                    writeln!(
                        output,
                        "Enter FlowCode statements; submit a cell with a blank line.\n\
                         Commands: :help, :quit, :q\n\
                         Each cell is checked and run independently; bindings do not persist."
                    )?;
                    continue;
                }
                "" => continue,
                _ => {}
            }
        }

        if trimmed.is_empty() {
            execute_cell(&cell, root, &mut output, &mut diagnostics)?;
            cell.clear();
            continuation = false;
        } else {
            cell.push(line.trim_end_matches(['\r', '\n']).to_owned());
            continuation = true;
        }
    }
}

fn execute_cell<W: Write, E: Write>(
    lines: &[String],
    project_root: &Path,
    output: &mut W,
    diagnostics: &mut E,
) -> io::Result<()> {
    if lines.is_empty() {
        return Ok(());
    }
    let mut source = String::from(PRELUDE);
    for line in lines {
        source.push_str("    ");
        source.push_str(line);
        source.push('\n');
    }
    let sources = [SourceFile {
        path: "<repl>".into(),
        text: source.clone(),
    }];

    let module = match parse(&source) {
        Ok(module) => module,
        Err(error) => {
            writeln!(
                diagnostics,
                "{}",
                render("error", &error.message, error.position, &sources)
            )?;
            return Ok(());
        }
    };
    let checked = match check_module(module, sources.to_vec()) {
        Ok(checked) => {
            for warning in checked.warnings() {
                writeln!(
                    diagnostics,
                    "{}",
                    render("warning", &warning.message, warning.position, &sources)
                )?;
            }
            checked
        }
        Err(FrontendError::Type { error, .. }) => {
            writeln!(
                diagnostics,
                "{}",
                render("error", &error.message, error.position, &sources)
            )?;
            return Ok(());
        }
        Err(FrontendError::Load(error)) => {
            writeln!(diagnostics, "error: {error}")?;
            return Ok(());
        }
    };

    let caps = HostCapabilities::deny_all()
        .allow_filesystem(true)
        .allow_stdin(true)
        .allow_stdout(true)
        .allow_stderr(true)
        .allow_clock(true)
        .allow_cli_args(true)
        .allow_process(false);
    let engine = match FlowEngine::from_checked_project_with_runtime_process_gate(
        &checked,
        project_root.to_path_buf(),
        caps,
    ) {
        Ok(engine) => engine,
        Err(error) => {
            writeln!(diagnostics, "error: {error}")?;
            return Ok(());
        }
    };
    if let Err(error) = engine.run_main_with_io(
        io::Cursor::new([]),
        output,
        &mut *diagnostics,
        Vec::new(),
        None,
    ) {
        if let (crate::embed::EmbedError::Runtime { message, .. }, Some(position)) =
            (&error, engine.runtime_error_position(&error))
        {
            writeln!(
                diagnostics,
                "{}",
                render("error", message, position, &sources)
            )?;
        } else {
            writeln!(diagnostics, "error: {error}")?;
        }
    }
    Ok(())
}
