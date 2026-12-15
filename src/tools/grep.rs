use std::{
    fmt::Write as _,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use regex::RegexBuilder;
use serde::Deserialize;

use super::{
    Cancellation, resolve_path,
    search::{compile_glob, create_walker, matches_glob},
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SearchArguments {
    pattern: String,
    path: Option<PathBuf>,
    glob: Option<String>,
    ignore_case: Option<bool>,
    literal: Option<bool>,
    limit: Option<usize>,
}

pub(super) fn describe() -> serde_json::Value {
    serde_json::json!({"type":"function","function":{"name":"grep","description":"Search file contents for a pattern. Returns matching lines with paths and line numbers. Respects .gitignore. Defaults to 50 matches and limits output to 20 KiB. Long matching lines are limited to 500 characters.","parameters":{"type":"object","properties":{"pattern":{"type":"string","description":"Regular expression or literal text"},"path":{"type":"string","description":"File or directory to search, defaults to current directory"},"glob":{"type":"string","description":"Glob pattern to filter files"},"ignoreCase":{"type":"boolean","description":"Ignore case"},"literal":{"type":"boolean","description":"Search for literal text"},"limit":{"type":"integer","minimum":1,"description":"Maximum number of matching lines, defaults to 50"}},"required":["pattern"]}}})
}

pub(super) async fn search(
    arguments: SearchArguments,
    working_directory: PathBuf,
) -> Result<String, String> {
    let cancelled = Arc::new(AtomicBool::new(false));
    let _cancellation = Cancellation(cancelled.clone());
    tokio::task::spawn_blocking(move || search_files(arguments, &working_directory, &cancelled))
        .await
        .map_err(|error| error.to_string())?
}

fn format_matching_line(line: &str, matching_range: std::ops::Range<usize>) -> String {
    let line_limit = 500;
    if line.chars().count() <= line_limit {
        return line.to_owned();
    }
    let start_marker = "[start truncated]";
    let end_marker = "[end truncated]";
    let match_truncated_marker = "[match truncated]";
    let excerpt_limit = line_limit - start_marker.len() - match_truncated_marker.len();
    let match_start = line[..matching_range.start].chars().count();
    let match_length = line[matching_range].chars().count();
    let preceding_context = excerpt_limit.saturating_sub(match_length) / 2;
    let character_count = line.chars().count();
    let excerpt_start = match_start
        .saturating_sub(preceding_context)
        .min(character_count - excerpt_limit);
    let excerpt_end = excerpt_start + excerpt_limit;
    let mut excerpt = String::new();
    if excerpt_start > 0 {
        excerpt.push_str(start_marker);
    }
    excerpt.extend(line.chars().skip(excerpt_start).take(excerpt_limit));
    if match_start + match_length > excerpt_end {
        excerpt.push_str(match_truncated_marker);
    } else if excerpt_end < character_count {
        excerpt.push_str(end_marker);
    }
    excerpt
}

fn search_files(
    arguments: SearchArguments,
    working_directory: &Path,
    cancelled: &AtomicBool,
) -> Result<String, String> {
    let path = resolve_path(
        working_directory,
        &arguments.path.unwrap_or_else(|| PathBuf::from(".")),
    )?;
    let metadata =
        std::fs::metadata(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    let pattern = if arguments.literal.unwrap_or(false) {
        regex::escape(&arguments.pattern)
    } else {
        arguments.pattern
    };
    let expression = RegexBuilder::new(&pattern)
        .case_insensitive(arguments.ignore_case.unwrap_or(false))
        .build()
        .map_err(|error| error.to_string())?;
    let filter = arguments.glob.as_deref().map(compile_glob).transpose()?;
    let mut output = String::new();
    let mut matches = 0;
    let match_limit = arguments.limit.unwrap_or(50);
    if match_limit == 0 {
        return Err("limit must be greater than zero".to_owned());
    }
    let output_limit = 20 * 1024;
    for entry in create_walker(&path) {
        if cancelled.load(Ordering::Relaxed) {
            return Err("Search aborted".to_owned());
        }
        let entry = entry.map_err(|error| error.to_string())?;
        if !entry
            .file_type()
            .is_some_and(|file_type| file_type.is_file())
        {
            continue;
        }
        let relative = if metadata.is_file() {
            entry.path().file_name().map_or(entry.path(), Path::new)
        } else {
            entry.path().strip_prefix(&path).unwrap_or(entry.path())
        };
        if filter
            .as_ref()
            .is_some_and(|matcher| !matches_glob(matcher, relative))
        {
            continue;
        }
        let file = std::fs::File::open(entry.path())
            .map_err(|error| format!("{}: {error}", entry.path().display()))?;
        for (number, line) in BufReader::new(file).lines().enumerate() {
            if cancelled.load(Ordering::Relaxed) {
                return Err("Search aborted".to_owned());
            }
            let line = match line {
                Ok(line) => line,
                Err(error) if error.kind() == std::io::ErrorKind::InvalidData => break,
                Err(error) => return Err(error.to_string()),
            };
            if line.contains('\0') {
                break;
            }
            if let Some(matching_text) = expression.find(&line) {
                let excerpt = format_matching_line(&line, matching_text.range());
                let formatted = format!("{}:{}:{}\n", relative.display(), number + 1, excerpt);
                if matches == match_limit {
                    write!(output, "[results truncated: limit {match_limit} matches]")
                        .expect("writing to a string succeeds");
                    return Ok(output);
                }
                if output.len() + formatted.len() > output_limit {
                    output.push_str("[results truncated: output limit 20 KiB]");
                    return Ok(output);
                }
                output.push_str(&formatted);
                matches += 1;
            }
        }
    }
    if output.is_empty() {
        Ok("No matches found".to_owned())
    } else {
        Ok(output.trim_end_matches('\n').to_owned())
    }
}
