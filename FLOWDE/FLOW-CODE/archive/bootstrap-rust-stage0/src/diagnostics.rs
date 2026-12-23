use std::path::PathBuf;

use crate::lexer::Position;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceFile {
    pub path: PathBuf,
    pub text: String,
}

pub fn render(severity: &str, message: &str, position: Position, sources: &[SourceFile]) -> String {
    let Some(source) = sources.get(position.source_id) else {
        return format!(
            "{severity}: {message} at {}:{}",
            position.line, position.column
        );
    };
    let Some(line) = source.text.split('\n').nth(position.line.saturating_sub(1)) else {
        return format!(
            "{severity}: {message}\n --> {}:{}:{}",
            source.path.display(),
            position.line,
            position.column
        );
    };
    let line = line.strip_suffix('\r').unwrap_or(line);
    let prefix = format!("{:>4}", position.line);
    let caret_padding = " ".repeat(position.column.saturating_sub(1));
    format!(
        "{severity}: {message}\n --> {}:{}:{}\n  |\n{prefix} | {line}\n  | {}^",
        source.path.display(),
        position.line,
        position.column,
        caret_padding
    )
}
