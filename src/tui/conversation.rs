mod ansi;

use std::{collections::HashSet, fmt::Write as _, ops::Range, path::Path};

use ratatui::{
    style::{Color, Style},
    text::{Line, Span},
};
use similar::{ChangeTag, TextDiff};
use syntect::easy::HighlightLines;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use super::{
    markdown,
    theme::{Palette, get_syntax_theme, get_syntaxes},
};
use crate::{
    sessions::{Message, ToolPresentation},
    tools::ToolCall,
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

fn format_bash_command(command: &str, successful: bool, width: usize) -> Vec<Line<'static>> {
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

fn find_read_line_range(call: &ToolCall, messages: &[Message]) -> Option<(usize, usize)> {
    messages.iter().find_map(|message| match message {
        Message::ToolResult { call_id, result } if call_id == &call.id => {
            let result = result.as_ref().ok()?;
            match &result.presentation {
                ToolPresentation::ReadText {
                    offset, line_count, ..
                } if *line_count > 0 => Some((*offset, offset + line_count - 1)),
                _ => None,
            }
        }
        _ => None,
    })
}

fn format_search_call(call: &ToolCall) -> String {
    let Ok(serde_json::Value::Object(mut arguments)) = serde_json::from_str(&call.arguments) else {
        return format!("{} {}", call.name, call.arguments);
    };
    let mut formatted_arguments = Vec::new();
    for name in ["pattern", "path"] {
        if let Some(value) = arguments.remove(name) {
            formatted_arguments.push(format!("{name}={value}"));
        }
    }
    formatted_arguments.extend(
        arguments
            .into_iter()
            .map(|(name, value)| format!("{name}={value}")),
    );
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
) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    for call in tool_calls {
        let start = lines.len();
        let result = messages.iter().find(
            |message| matches!(message, Message::ToolResult { call_id, .. } if call_id == &call.id),
        );
        let successful = !matches!(result, Some(Message::ToolResult { result, .. }) if !result.as_ref().is_ok_and(|output| output.successful));
        let style = get_tool_result_style(successful);
        lines.push(message_padding(style, width));
        let command = if call.name == "bash" {
            serde_json::from_str::<serde_json::Value>(&call.arguments)
                .ok()
                .and_then(|arguments| arguments["command"].as_str().map(str::to_owned))
        } else {
            None
        };
        if let Some(command) = command {
            lines.extend(format_bash_command(&command, successful, width));
        } else {
            let path = matches!(call.name.as_str(), "edit" | "read" | "ls" | "write")
                .then(|| serde_json::from_str::<serde_json::Value>(&call.arguments).ok())
                .flatten()
                .and_then(|arguments| arguments["path"].as_str().map(str::to_owned));
            let content = if call.name == "read" {
                let path = path.as_deref().unwrap_or(&call.arguments);
                let mut content = match find_read_line_range(call, messages) {
                    Some((first_line, last_line)) => {
                        format!("read {path} {first_line}-{last_line}")
                    }
                    None => format!("read {path}"),
                };
                if let Ok(serde_json::Value::Object(arguments)) =
                    serde_json::from_str(&call.arguments)
                {
                    for (name, value) in arguments {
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
                format_search_call(call)
            } else if call.name == "fetch" {
                let url = serde_json::from_str::<serde_json::Value>(&call.arguments)
                    .ok()
                    .and_then(|arguments| arguments["url"].as_str().map(str::to_owned));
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
        if let Some(result) = result {
            let successful_read = call.name == "read"
                && matches!(result, Message::ToolResult { result: Ok(output), .. } if output.successful);
            if !successful_read || expanded_reads.contains(&call.id) {
                lines.push(Line::default().style(style));
                lines.extend(format_tool_result(result, width));
            }
        }
        lines.push(message_padding(style, width));
        if call.name == "read"
            && matches!(result, Some(Message::ToolResult { result: Ok(output), .. }) if output.successful)
        {
            read_calls.push((start..lines.len(), call.id.clone()));
        }
        lines.push(Line::default());
    }
    lines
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

fn format_file_result(message: &Message, width: usize) -> Option<Vec<Line<'static>>> {
    let Message::ToolResult {
        result: Ok(result), ..
    } = message
    else {
        return None;
    };
    match &result.presentation {
        ToolPresentation::ReadText {
            path,
            offset,
            preceding_content,
            ..
        } => Some(format_read_result(
            result.first_text(),
            path,
            *offset,
            preceding_content,
            width,
        )),
        ToolPresentation::ReadImage { path } => {
            Some(format_read_result(result.first_text(), path, 1, "", width))
        }
        ToolPresentation::Write { path, file_content } => {
            Some(format_read_result(file_content, path, 1, "", width))
        }
        ToolPresentation::Standard
        | ToolPresentation::AnsiText { .. }
        | ToolPresentation::Edit { .. } => None,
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
) -> Vec<Line<'static>> {
    let diff = TextDiff::from_lines(original, updated);
    let original = highlight_source(original, path, "");
    let updated = highlight_source(updated, path, "");
    let number_width = original.len().max(updated.len()).to_string().len();
    let mut lines = Vec::new();
    let context_lines = 3;
    for (group_number, group) in diff.grouped_ops(context_lines).iter().enumerate() {
        if group_number > 0 {
            lines.push(
                Line::from("...").style(Style::default().bg(Color::from(Palette::DarkGrayPurple))),
            );
        }
        for operation in group {
            for change in diff.iter_changes(operation) {
                let (marker, number, segments, foreground, background) = match change.tag() {
                    ChangeTag::Delete => {
                        let index = change
                            .old_index()
                            .expect("deleted lines have original positions");
                        (
                            '-',
                            index + 1,
                            &original[index],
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
                            index + 1,
                            &updated[index],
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
                            index + 1,
                            &original[index],
                            Color::from(Palette::MutedBlueGray),
                            Color::from(Palette::DarkGrayPurple),
                        )
                    }
                };
                let prefix = format!("{marker} {number:>number_width$}  ");
                lines.extend(format_source_line(
                    &prefix, segments, foreground, background, width,
                ));
            }
        }
    }
    lines
}

fn format_tool_result(message: &Message, width: usize) -> Vec<Line<'static>> {
    let Message::ToolResult { result, .. } = message else {
        unreachable!("tool results are formatted as tool results")
    };
    if let Ok(result) = result
        && result.successful
    {
        if let ToolPresentation::Edit {
            path,
            original,
            updated,
        } = &result.presentation
        {
            return format_edit_result(path, original, updated, width);
        }
        if let Some(lines) = format_file_result(message, width) {
            return lines;
        }
    }
    if let Ok(output) = result
        && let ToolPresentation::AnsiText { content } = &output.presentation
        && let Some(lines) =
            ansi::format_output(content, get_tool_result_style(output.successful), width)
    {
        return lines;
    }
    let content = match result {
        Ok(output) => output.display_text(),
        Err(error) => error.clone(),
    };
    let successful = result.as_ref().is_ok_and(|output| output.successful);
    wrap_message_section(
        content.trim_end_matches('\n'),
        get_tool_result_style(successful),
        width,
    )
}

fn format_messages(
    messages: &[Message],
    conversation: &[Message],
    width: usize,
    expanded_reads: &HashSet<String>,
    read_calls: &mut Vec<(Range<usize>, String)>,
    raw_responses: bool,
) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    for message in messages {
        if let Message::ToolResult { call_id, .. } = message
            && conversation.iter().any(|candidate| matches!(candidate, Message::ModelResponse { tool_calls, .. } if tool_calls.iter().any(|call| &call.id == call_id)))
        {
            continue;
        }
        if let Message::ToolResult { result, .. } = message {
            let style =
                get_tool_result_style(result.as_ref().is_ok_and(|output| output.successful));
            lines.push(message_padding(style, width));
            lines.extend(format_tool_result(message, width));
            lines.push(message_padding(style, width));
            lines.push(Line::default());
            continue;
        }
        let (sections, user) = match message {
            Message::System(content) => (
                vec![(content.trim_end_matches('\n').to_owned(), Style::default())],
                false,
            ),
            Message::User { content, .. } => (vec![(content.clone(), Style::default())], true),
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
            let start = lines.len();
            let mut calls = Vec::new();
            lines.extend(format_tool_calls(
                tool_calls,
                conversation,
                width,
                expanded_reads,
                &mut calls,
            ));
            read_calls.extend(
                calls
                    .into_iter()
                    .map(|(range, call_id)| (range.start + start..range.end + start, call_id)),
            );
        }
        if !matches!(message, Message::InterruptedModelResponse { .. })
            && lines.last().is_some_and(|line| !line.spans.is_empty())
        {
            lines.push(Line::default());
        }
    }
    for line in &mut lines {
        if line.style.bg.is_some() {
            let padding = width.saturating_sub(line.width());
            line.spans.push(Span::raw(" ".repeat(padding)));
        }
    }
    lines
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
            let lines = format_messages(
                std::slice::from_ref(message),
                messages,
                width,
                expanded_reads,
                &mut read_calls,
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
            };
            if position == self.messages.len() {
                self.messages.push(formatted);
            } else {
                self.messages[position] = formatted;
            }
        }
    }
}
