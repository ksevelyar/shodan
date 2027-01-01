use std::{collections::HashSet, fmt::Write as _, ops::Range, path::Path};

use ratatui::{
    style::{Color, Style},
    text::{Line, Span},
};
use similar::{ChangeTag, TextDiff};
use syntect::easy::HighlightLines;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use super::{
    ansi, markdown,
    theme::{Palette, get_syntax_theme, get_syntaxes},
};
use crate::{
    agent::Message,
    tools::{DEFAULT_TIMEOUT_SECONDS, Presentation, ToolCall, ToolOutput},
};

#[derive(Default)]
pub(super) struct FormattedMessages {
    width: usize,
    messages: Vec<FormattedMessage>,
}

struct FormattedMessage {
    message: Message,
    tool_results: Vec<Message>,
    lines: Vec<Line<'static>>,
    read_calls: Vec<(Range<usize>, String)>,
    dirty: bool,
    pending_edits: Vec<PendingEdit>,
}

struct PendingEdit {
    call_id: String,
    path: String,
    lines: Range<usize>,
}

fn format_model_message(content: &str, thinking: &str) -> Vec<(String, Style)> {
    let mut sections = Vec::new();
    if !thinking.is_empty() {
        sections.push((
            thinking.trim_end_matches('\n').to_owned(),
            Style::default().fg(Color::from(Palette::DeepBlueGray)),
        ));
    }
    if !content.is_empty() {
        sections.push((content.to_owned(), Style::default()));
    }
    sections
}

fn wrap_message_section(content: &str, style: Style, width: usize) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    for line in content.split('\n') {
        let wrapped_lines = if line.is_empty() {
            vec![std::borrow::Cow::Borrowed("")]
        } else {
            let options =
                textwrap::Options::new(width).word_splitter(textwrap::WordSplitter::NoHyphenation);
            textwrap::wrap(line, options)
        };
        for wrapped_line in wrapped_lines {
            lines.push(Line::from(wrapped_line.into_owned()).style(style));
        }
    }
    lines
}

fn format_bash_timeout(seconds: u64) -> String {
    if seconds < 60 {
        return format!("{seconds}s");
    }
    if seconds.is_multiple_of(60) {
        return format!("{}m", seconds / 60);
    }
    format!("{}m{}s", seconds / 60, seconds % 60)
}

fn format_bash_command(
    command: &str,
    arguments: &serde_json::Value,
    successful: bool,
    width: usize,
) -> Vec<Line<'static>> {
    let timeout = match arguments.get("timeout") {
        None | Some(serde_json::Value::Null) => format_bash_timeout(DEFAULT_TIMEOUT_SECONDS),
        Some(value) => value
            .as_u64()
            .map_or_else(|| value.to_string(), format_bash_timeout),
    };
    let command = format!("timeout={timeout} {command}");
    let background = get_tool_result_style(successful)
        .bg
        .expect("tool styles have a background");
    let syntaxes = get_syntaxes();
    let syntax = syntaxes
        .find_syntax_by_extension("sh")
        .expect("Bash syntax is available");
    let mut highlighter = HighlightLines::new(syntax, get_syntax_theme());
    let mut lines = Vec::new();
    let line_style = if successful {
        Style::default().bg(background)
    } else {
        get_tool_result_style(false)
    };
    let mut spans = vec![Span::styled(
        "$ ",
        Style::default()
            .fg(Color::from(Palette::Lavender))
            .bg(background),
    )];
    let mut used_width = 2;
    for line in command.split_inclusive('\n') {
        let segments = highlighter
            .highlight_line(line, syntaxes)
            .unwrap_or_else(|_| vec![(syntect::highlighting::Style::default(), line)]);
        for (style, text) in segments {
            let foreground = if successful {
                Color::Rgb(style.foreground.r, style.foreground.g, style.foreground.b)
            } else {
                Color::from(Palette::WarmWhite)
            };
            let mut fragment = String::new();
            for character in text.chars() {
                let character_width = character.width().unwrap_or(0);
                if character == '\n' || (used_width + character_width > width && used_width > 0) {
                    if !fragment.is_empty() {
                        spans.push(Span::styled(
                            std::mem::take(&mut fragment),
                            Style::default().fg(foreground).bg(background),
                        ));
                    }
                    lines.push(Line::from(std::mem::take(&mut spans)).style(line_style));
                    used_width = 0;
                    if character == '\n' {
                        continue;
                    }
                }
                fragment.push(character);
                used_width += character_width;
            }
            if !fragment.is_empty() {
                spans.push(Span::styled(
                    fragment,
                    Style::default().fg(foreground).bg(background),
                ));
            }
        }
    }
    if !spans.is_empty() {
        lines.push(Line::from(spans).style(line_style));
    }
    lines
}

fn format_read_result(
    content: &str,
    path: &str,
    offset: usize,
    preceding_content: &str,
    width: usize,
) -> Vec<Line<'static>> {
    let line_count = content.lines().count();
    let number_width = (offset + line_count.saturating_sub(1)).to_string().len();
    let background = Color::from(Palette::DarkGrayPurple);
    highlight_source(content, path, preceding_content)
        .iter()
        .enumerate()
        .flat_map(|(position, segments)| {
            let prefix = format!("{:>number_width$}  ", offset + position);
            format_source_line(
                &prefix,
                segments,
                Color::from(Palette::MutedBlueGray),
                background,
                width,
            )
        })
        .collect()
}

fn parse_call_arguments(call: &ToolCall) -> serde_json::Value {
    serde_json::from_str(&call.arguments).unwrap_or_default()
}

fn get_string_argument(arguments: &serde_json::Value, name: &str) -> Option<String> {
    arguments.get(name)?.as_str().map(str::to_owned)
}

fn format_search_call(call: &ToolCall, arguments: &serde_json::Value) -> String {
    let serde_json::Value::Object(arguments) = arguments else {
        return format!("{} {}", call.name, call.arguments);
    };
    let formatted_arguments = ["pattern", "path"]
        .into_iter()
        .filter_map(|name| arguments.get(name).map(|value| format!("{name}={value}")))
        .chain(
            arguments
                .iter()
                .filter(|(name, _)| *name != "pattern" && *name != "path")
                .map(|(name, value)| format!("{name}={value}")),
        )
        .collect::<Vec<_>>();
    if formatted_arguments.is_empty() {
        call.name.clone()
    } else {
        format!("{} {}", call.name, formatted_arguments.join(" "))
    }
}

fn message_padding(style: Style, width: usize) -> Line<'static> {
    Line::from(Span::styled(" ".repeat(width), style))
}

fn format_tool_calls(
    tool_calls: &[ToolCall],
    messages: &[Message],
    width: usize,
    expanded_reads: &HashSet<String>,
    read_calls: &mut Vec<(Range<usize>, String)>,
    pending_edits: &mut Vec<PendingEdit>,
    lines: &mut Vec<Line<'static>>,
) {
    for call in tool_calls {
        let start = lines.len();
        let arguments = parse_call_arguments(call);
        let result = messages.iter().find_map(|message| match message {
            Message::ToolResult { call_id, result } if call_id == &call.id => Some(result),
            _ => None,
        });
        let successful = result.is_none_or(|output| output.successful);
        let successful_read = call.name == "read" && result.is_some() && successful;
        let style = get_tool_result_style(successful);
        lines.push(message_padding(style, width));
        let command = if call.name == "bash" {
            get_string_argument(&arguments, "command")
        } else {
            None
        };
        if let Some(command) = command {
            lines.extend(format_bash_command(&command, &arguments, successful, width));
        } else {
            let path = matches!(call.name.as_str(), "edit" | "read" | "ls" | "write")
                .then(|| get_string_argument(&arguments, "path"))
                .flatten();
            let content = if call.name == "read" {
                let path = path.as_deref().unwrap_or(&call.arguments);
                let read = result.map(|output| &output.presentation);
                let mut content = match read {
                    Some(Presentation::Read {
                        offset, line_count, ..
                    }) if *line_count > 0 => {
                        format!("read {path} {offset}-{}", offset + line_count - 1)
                    }
                    _ => format!("read {path}"),
                };
                if let serde_json::Value::Object(fields) = &arguments {
                    for (name, value) in fields {
                        if name != "path" && name != "offset" {
                            write!(content, " {name}={value}")
                                .expect("writing to a string succeeds");
                        }
                    }
                }
                content
            } else if call.name == "ls" && path.is_none() {
                "ls".to_owned()
            } else if matches!(call.name.as_str(), "find" | "grep") {
                format_search_call(call, &arguments)
            } else if call.name == "fetch" {
                let url = get_string_argument(&arguments, "url");
                format!("fetch {}", url.as_deref().unwrap_or(&call.arguments))
            } else {
                format!(
                    "{} {}",
                    call.name,
                    path.as_deref().unwrap_or(&call.arguments)
                )
            };
            let mut call_lines = wrap_message_section(&content, style, width);
            if let Some(line) = call_lines.first_mut() {
                let text = line
                    .spans
                    .iter()
                    .map(|span| span.content.as_ref())
                    .collect::<String>();
                if let Some(arguments) = text.strip_prefix(&call.name) {
                    line.spans = vec![
                        Span::styled(
                            call.name.clone(),
                            Style::default().fg(Color::from(Palette::Lavender)),
                        ),
                        Span::raw(arguments.to_owned()),
                    ];
                }
            }
            lines.extend(call_lines);
        }
        if let Some(result) = result
            && (!successful_read || expanded_reads.contains(&call.id))
        {
            lines.push(Line::default().style(style));
            let start = lines.len();
            lines.extend(format_tool_result(Some(call), result, width));
            if result.successful
                && matches!(result.presentation, Presentation::Diff { .. })
                && let Some(path) = get_string_argument(&arguments, "path")
            {
                pending_edits.push(PendingEdit {
                    call_id: call.id.clone(),
                    path,
                    lines: start..lines.len(),
                });
            }
        }
        lines.push(message_padding(style, width));
        if successful_read {
            read_calls.push((start..lines.len(), call.id.clone()));
        }
        lines.push(Line::default());
    }
}

fn format_conversation_section(
    content: &str,
    style: Style,
    user: bool,
    message: &Message,
    width: usize,
    raw_responses: bool,
) -> Vec<Line<'static>> {
    if raw_responses
        && matches!(
            message,
            Message::ModelResponse { .. } | Message::InterruptedModelResponse { .. }
        )
    {
        return wrap_message_section(content, style, width);
    }
    let markdown_message = user
        || matches!(
            message,
            Message::System(_)
                | Message::ModelResponse { .. }
                | Message::InterruptedModelResponse { .. }
        );
    if markdown_message {
        let message_style = if user {
            style
                .fg(Color::from(Palette::WarmWhite))
                .bg(Color::from(Palette::DarkGrayPurple))
        } else if matches!(message, Message::System(_)) {
            style
                .fg(Color::from(Palette::Yellow))
                .bg(Color::from(Palette::DarkGrayPurple))
        } else {
            style
        };
        let mut lines =
            markdown::format_markdown(content, message_style, width, Color::from(Palette::Teal));
        if user || matches!(message, Message::System(_)) {
            let padding = message_padding(message_style, width);
            lines.insert(0, padding.clone());
            lines.push(padding);
        }
        if !user && !matches!(message, Message::System(_)) && style.fg.is_none() {
            for line in &mut lines {
                line.style = line.style.fg(Color::from(Palette::WarmWhite));
            }
        }
        lines
    } else {
        wrap_message_section(content, style, width)
    }
}

fn format_file_result(
    call: &ToolCall,
    output: &ToolOutput,
    width: usize,
) -> Option<Vec<Line<'static>>> {
    let arguments = parse_call_arguments(call);
    let path = get_string_argument(&arguments, "path")?;
    match &output.presentation {
        Presentation::Read {
            offset,
            preceding_content,
            ..
        } => Some(format_read_result(
            &output.display_text(),
            &path,
            *offset,
            preceding_content,
            width,
        )),
        Presentation::Diff { original, updated } => {
            Some(format_edit_result(&path, original, updated, width, false))
        }
        _ if call.name == "write" => Some(format_read_result(
            &get_string_argument(&arguments, "content")?,
            &path,
            1,
            "",
            width,
        )),
        _ => None,
    }
}

fn get_tool_result_style(successful: bool) -> Style {
    let background = Color::from(if successful {
        Palette::DarkGrayPurple
    } else {
        Palette::DarkRed
    });
    let foreground = if successful {
        Color::from(Palette::PaleBlue)
    } else {
        Color::from(Palette::WarmWhite)
    };
    Style::default().fg(foreground).bg(background)
}

fn highlight_source<'a>(
    content: &'a str,
    path: &str,
    preceding_content: &str,
) -> Vec<Vec<(syntect::highlighting::Style, &'a str)>> {
    let syntaxes = get_syntaxes();
    let syntax = Path::new(path)
        .extension()
        .and_then(|extension| extension.to_str())
        .and_then(|extension| syntaxes.find_syntax_by_extension(extension))
        .unwrap_or_else(|| syntaxes.find_syntax_plain_text());
    let mut highlighter = HighlightLines::new(syntax, get_syntax_theme());
    for line in preceding_content.split_inclusive('\n') {
        let _ = highlighter.highlight_line(line, syntaxes);
    }
    content
        .split_inclusive('\n')
        .map(|line| {
            highlighter
                .highlight_line(line, syntaxes)
                .unwrap_or_else(|_| vec![(syntect::highlighting::Style::default(), line)])
        })
        .collect()
}

fn format_source_line(
    prefix: &str,
    segments: &[(syntect::highlighting::Style, &str)],
    foreground: Color,
    background: Color,
    width: usize,
) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    let mut spans = vec![Span::styled(
        prefix.to_owned(),
        Style::default().fg(foreground).bg(background),
    )];
    let mut used_width = prefix.width();
    for (style, text) in segments {
        let foreground = Color::Rgb(style.foreground.r, style.foreground.g, style.foreground.b);
        let mut fragment = String::new();
        for character in text.trim_end_matches(['\r', '\n']).chars() {
            let character_width = character.width().unwrap_or(0);
            if used_width + character_width > width && used_width > prefix.width() {
                if !fragment.is_empty() {
                    spans.push(Span::styled(
                        std::mem::take(&mut fragment),
                        Style::default().fg(foreground).bg(background),
                    ));
                }
                lines.push(
                    Line::from(std::mem::take(&mut spans)).style(Style::default().bg(background)),
                );
                spans.push(Span::styled(
                    " ".repeat(prefix.width()),
                    Style::default().bg(background),
                ));
                used_width = prefix.width();
            }
            fragment.push(character);
            used_width += character_width;
        }
        if !fragment.is_empty() {
            spans.push(Span::styled(
                fragment,
                Style::default().fg(foreground).bg(background),
            ));
        }
    }
    lines.push(Line::from(spans).style(Style::default().bg(background)));
    lines
}

fn format_edit_result(
    path: &str,
    original: &str,
    updated: &str,
    width: usize,
    highlight_edits: bool,
) -> Vec<Line<'static>> {
    let diff = TextDiff::from_lines(original, updated);
    let original_highlights = highlight_edits.then(|| highlight_source(original, path, ""));
    let updated_highlights = highlight_edits.then(|| highlight_source(updated, path, ""));
    let number_width = diff
        .old_slices()
        .len()
        .max(diff.new_slices().len())
        .to_string()
        .len();
    let plain_style = syntect::highlighting::Style {
        foreground: get_syntax_theme()
            .settings
            .foreground
            .expect("the syntax theme has a foreground"),
        ..syntect::highlighting::Style::default()
    };
    let mut lines = Vec::new();
    for (group_number, group) in diff.grouped_ops(3).iter().enumerate() {
        if group_number > 0 {
            lines.push(
                Line::from("...").style(Style::default().bg(Color::from(Palette::DarkGrayPurple))),
            );
        }
        for operation in group {
            for change in diff.iter_changes(operation) {
                let (marker, index, highlights, foreground, background) = match change.tag() {
                    ChangeTag::Delete => {
                        let index = change
                            .old_index()
                            .expect("deleted lines have original positions");
                        (
                            '-',
                            index,
                            original_highlights.as_ref(),
                            Color::from(Palette::Red),
                            Color::from(Palette::DarkRed),
                        )
                    }
                    ChangeTag::Insert => {
                        let index = change
                            .new_index()
                            .expect("added lines have updated positions");
                        (
                            '+',
                            index,
                            updated_highlights.as_ref(),
                            Color::from(Palette::MutedGreen),
                            Color::from(Palette::DarkGreen),
                        )
                    }
                    ChangeTag::Equal => {
                        let index = change
                            .old_index()
                            .expect("context lines have original positions");
                        (
                            ' ',
                            index,
                            original_highlights.as_ref(),
                            Color::from(Palette::MutedBlueGray),
                            Color::from(Palette::DarkGrayPurple),
                        )
                    }
                };
                let plain = [(plain_style, change.value())];
                let segments = highlights.map_or(plain.as_slice(), |lines| lines[index].as_slice());
                let number = index + 1;
                let prefix = format!("{marker} {number:>number_width$}  ");
                lines.extend(format_source_line(
                    &prefix, segments, foreground, background, width,
                ));
            }
        }
    }
    lines
}

fn format_tool_result(
    call: Option<&ToolCall>,
    output: &ToolOutput,
    width: usize,
) -> Vec<Line<'static>> {
    let style = get_tool_result_style(output.successful);
    if output.successful
        && let Some(call) = call
        && let Some(lines) = format_file_result(call, output, width)
    {
        return lines;
    }
    if let Presentation::Ansi(content) = &output.presentation
        && let Some(lines) = ansi::format_output(content, style, width)
    {
        return lines;
    }
    wrap_message_section(output.display_text().trim_end_matches('\n'), style, width)
}

fn format_message(
    message: &Message,
    conversation: &[Message],
    width: usize,
    expanded_reads: &HashSet<String>,
    read_calls: &mut Vec<(Range<usize>, String)>,
    pending_edits: &mut Vec<PendingEdit>,
    raw_responses: bool,
) -> Vec<Line<'static>> {
    if let Message::ToolResult { call_id, .. } = message
        && conversation.iter().any(|candidate| matches!(candidate, Message::ModelResponse { tool_calls, .. } if tool_calls.iter().any(|call| &call.id == call_id)))
    {
        return Vec::new();
    }
    let mut lines = Vec::new();
    if let Message::ToolResult { result, .. } = message {
        let style = get_tool_result_style(result.successful);
        lines.push(message_padding(style, width));
        lines.extend(format_tool_result(None, result, width));
        lines.push(message_padding(style, width));
        lines.push(Line::default());
        pad_backgrounds(&mut lines, width);
        return lines;
    }
    let (sections, user) = match message {
        Message::System(content) => (
            vec![(content.trim_end_matches('\n').to_owned(), Style::default())],
            false,
        ),
        Message::Text(content) => (vec![(content.clone(), Style::default())], true),
        Message::Image(_) => (vec![("[image]".to_owned(), Style::default())], true),
        Message::FailedResponse(content) | Message::ApplicationError(content) => (
            vec![(
                content.clone(),
                Style::default().fg(Color::from(Palette::Red)),
            )],
            false,
        ),
        Message::ToolResult { .. } => unreachable!("tool results are formatted separately"),
        Message::ModelResponse {
            content, thinking, ..
        }
        | Message::InterruptedModelResponse { content, thinking } => {
            (format_model_message(content, thinking), false)
        }
    };
    for (position, (content, style)) in sections.into_iter().enumerate() {
        if position > 0 {
            lines.push(Line::default());
        }
        lines.extend(format_conversation_section(
            &content,
            style,
            user,
            message,
            width,
            raw_responses,
        ));
    }
    if let Message::ModelResponse { tool_calls, .. } = message {
        if !tool_calls.is_empty() && !lines.is_empty() {
            lines.push(Line::default());
        }
        format_tool_calls(
            tool_calls,
            conversation,
            width,
            expanded_reads,
            read_calls,
            pending_edits,
            &mut lines,
        );
    }
    if !matches!(message, Message::InterruptedModelResponse { .. })
        && lines.last().is_some_and(|line| !line.spans.is_empty())
    {
        lines.push(Line::default());
    }
    pad_backgrounds(&mut lines, width);
    lines
}

fn pad_backgrounds(lines: &mut [Line<'static>], width: usize) {
    for line in lines {
        if line.style.bg.is_some() {
            let padding = width.saturating_sub(line.width());
            line.spans.push(Span::raw(" ".repeat(padding)));
        }
    }
}

impl FormattedMessages {
    pub(super) fn clear(&mut self) {
        self.messages.clear();
    }

    pub(super) fn get_line_count(&self) -> usize {
        self.messages
            .iter()
            .map(|message| message.lines.len())
            .sum()
    }

    pub(super) fn get_visible_lines(&self, start: usize, height: usize) -> Vec<Line<'static>> {
        self.messages
            .iter()
            .flat_map(|message| message.lines.iter())
            .skip(start)
            .take(height)
            .cloned()
            .collect()
    }

    pub(super) fn highlight_window(
        &mut self,
        start: usize,
        height: usize,
    ) -> Result<(), &'static str> {
        let mut result = Ok(());
        let mut row = 0;
        let range_start = start.saturating_sub(height);
        let range_end = start.saturating_add(height.saturating_mul(2));
        for formatted in &mut self.messages {
            let end = row + formatted.lines.len();
            if end > range_start && row < range_end {
                for edit in std::mem::take(&mut formatted.pending_edits) {
                    let Some(Presentation::Diff { original, updated }) = formatted
                        .tool_results
                        .iter()
                        .find_map(|message| match message {
                            Message::ToolResult { call_id, result } if call_id == &edit.call_id => {
                                Some(&result.presentation)
                            }
                            _ => None,
                        })
                    else {
                        result = Err("Failed to highlight an edit");
                        continue;
                    };
                    let mut lines =
                        format_edit_result(&edit.path, original, updated, self.width, true);
                    pad_backgrounds(&mut lines, self.width);
                    let original_lines = &formatted.lines[edit.lines.clone()];
                    let same_layout = original_lines.len() == lines.len()
                        && original_lines
                            .iter()
                            .zip(&lines)
                            .all(|(original, highlighted)| {
                                original
                                    .spans
                                    .iter()
                                    .flat_map(|span| span.content.chars())
                                    .eq(highlighted
                                        .spans
                                        .iter()
                                        .flat_map(|span| span.content.chars()))
                            });
                    if same_layout {
                        formatted.lines.splice(edit.lines, lines);
                    } else {
                        result = Err("Failed to highlight an edit");
                    }
                }
            }
            row = end;
        }
        result
    }

    pub(super) fn read_call_at(&self, row: usize) -> Option<String> {
        let mut start = 0;
        for message in &self.messages {
            if let Some((_, call_id)) = message
                .read_calls
                .iter()
                .find(|(range, _)| range.contains(&row.saturating_sub(start)) && row >= start)
            {
                return Some(call_id.clone());
            }
            start += message.lines.len();
        }
        None
    }

    pub(super) fn invalidate_read(&mut self, call_id: &str) {
        if let Some(message) = self
            .messages
            .iter_mut()
            .find(|message| message.read_calls.iter().any(|(_, id)| id == call_id))
        {
            message.dirty = true;
        }
    }

    pub(super) fn update(
        &mut self,
        messages: &[Message],
        queued_message: Option<&Message>,
        width: usize,
        expanded_reads: &HashSet<String>,
        raw_responses: bool,
    ) {
        if self.width != width {
            self.messages.clear();
            self.width = width;
        }
        self.messages
            .truncate(messages.len() + usize::from(queued_message.is_some()));
        for (position, message) in messages.iter().chain(queued_message).enumerate() {
            let tool_results = || {
                messages.iter().filter(|candidate| {
                    matches!((message, candidate),
                        (Message::ModelResponse { tool_calls, .. }, Message::ToolResult { call_id, .. })
                        if tool_calls.iter().any(|call| &call.id == call_id))
                })
            };
            if self.messages.get(position).is_some_and(|formatted| {
                !formatted.dirty
                    && formatted.message == *message
                    && if matches!(message, Message::ModelResponse { .. }) {
                        formatted.tool_results.iter().eq(tool_results())
                    } else {
                        formatted.tool_results.is_empty()
                    }
            }) {
                continue;
            }
            let mut read_calls = Vec::new();
            let mut pending_edits = Vec::new();
            let lines = format_message(
                message,
                messages,
                width,
                expanded_reads,
                &mut read_calls,
                &mut pending_edits,
                raw_responses,
            );
            let formatted = FormattedMessage {
                message: message.clone(),
                tool_results: if matches!(message, Message::ModelResponse { .. }) {
                    tool_results().cloned().collect()
                } else {
                    Vec::new()
                },
                lines,
                read_calls,
                dirty: false,
                pending_edits,
            };
            if position == self.messages.len() {
                self.messages.push(formatted);
            } else {
                self.messages[position] = formatted;
            }
        }
    }
}
