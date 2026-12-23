use std::collections::{BTreeSet, HashMap};

use crate::parser::{ParseError, parse};

pub fn format_source(source: &str) -> Result<String, ParseError> {
    let lines: Vec<_> = source
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .collect();
    let levels: BTreeSet<_> = lines
        .iter()
        .filter_map(|line| {
            let (indent, content) = indentation(line);
            (!content.is_empty() && !content.starts_with("//")).then_some(indent)
        })
        .collect();
    let canonical_levels: HashMap<_, _> = levels
        .iter()
        .enumerate()
        .map(|(level, indent)| (*indent, level * 4))
        .collect();

    let mut formatted_lines = Vec::with_capacity(lines.len());
    for line in lines {
        let (indent, content) = indentation(line);
        if content.is_empty() {
            formatted_lines.push(String::new());
            continue;
        }
        let canonical_indent = canonical_levels
            .get(&indent)
            .copied()
            .or_else(|| {
                canonical_levels
                    .iter()
                    .min_by_key(|(known_indent, _)| known_indent.abs_diff(indent))
                    .map(|(_, canonical)| *canonical)
            })
            .unwrap_or(0);
        formatted_lines.push(format!(
            "{}{}",
            " ".repeat(canonical_indent),
            content.trim_end_matches([' ', '\t', '\r'])
        ));
    }

    let mut formatted = formatted_lines.join("\n");
    if !formatted.is_empty() {
        while formatted.ends_with('\n') {
            formatted.pop();
        }
        formatted.push('\n');
    }
    parse(&formatted)?;
    Ok(formatted)
}

fn indentation(line: &str) -> (usize, &str) {
    let mut columns = 0;
    let mut end = 0;
    for (index, character) in line.char_indices() {
        match character {
            ' ' => columns += 1,
            '\t' => columns += 4,
            _ => {
                end = index;
                break;
            }
        }
        end = index + character.len_utf8();
    }
    (columns, &line[end..])
}
