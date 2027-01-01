use std::{collections::BTreeMap, ops::Range};

use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};
use syntect::easy::HighlightLines;

use super::theme::{Palette, get_syntax_theme, get_syntaxes};
use unicode_width::UnicodeWidthStr;

fn hide_delimiters(visible: &mut [bool], range: Range<usize>, length: usize) {
    if range.len() >= length * 2 {
        visible[range.start..range.start + length].fill(false);
        visible[range.end - length..range.end].fill(false);
    }
}

fn hide_code_fences(content: &str, range: Range<usize>, visible: &mut [bool]) {
    let block = &content[range.clone()];
    let marker = block.as_bytes()[0];
    let length = block.bytes().take_while(|byte| *byte == marker).count();
    let Some(opening_end) = block.find('\n') else {
        visible[range].fill(false);
        return;
    };
    visible[range.start..=range.start + opening_end].fill(false);
    let remaining = &block[opening_end + 1..];
    let closing_start = remaining.rfind('\n').map_or(0, |position| position + 1);
    let closing = remaining[closing_start..].trim_start_matches([' ', '\t', '>']);
    let marker_length = closing.bytes().take_while(|byte| *byte == marker).count();
    if marker_length >= length && closing[marker_length..].trim().is_empty() {
        let start = range.start + opening_end + 1 + closing_start;
        let end = range.end + usize::from(content.as_bytes().get(range.end) == Some(&b'\n'));
        visible[start..end].fill(false);
    }
}

fn highlight_code(content: &str, range: Range<usize>, language: &str, styles: &mut [Style]) {
    let syntaxes = get_syntaxes();
    let Some(syntax) = syntaxes.find_syntax_by_token(language) else {
        return;
    };
    let mut highlighter = HighlightLines::new(syntax, get_syntax_theme());
    let mut position = range.start;
    for line in content[range.clone()].split_inclusive('\n') {
        if let Ok(segments) = highlighter.highlight_line(line, syntaxes) {
            for (style, segment) in segments {
                let end = (position + segment.len()).min(range.end);
                let color = style.foreground;
                let background = style.background;
                let background = (Some(background) != get_syntax_theme().settings.background)
                    .then_some(Color::Rgb(background.r, background.g, background.b));
                for character_style in &mut styles[position..end] {
                    *character_style = character_style.fg(Color::Rgb(color.r, color.g, color.b));
                    if let Some(background) = background {
                        *character_style = character_style.bg(background);
                    }
                }
                position = end;
            }
        } else {
            position += line.len();
        }
    }
}

fn highlight_list_marker(content: &str, range: Range<usize>, styles: &mut [Style]) {
    let line = content[range.clone()]
        .split('\n')
        .next()
        .unwrap_or_default();
    let marker_start = line.len() - line.trim_start_matches([' ', '\t', '>']).len();
    let marker = &line[marker_start..];
    let marker_length = if marker.starts_with(['-', '*', '+']) {
        1
    } else {
        let digits = marker.bytes().take_while(u8::is_ascii_digit).count();
        if digits > 0 && matches!(marker.as_bytes().get(digits), Some(b'.' | b')')) {
            digits + 1
        } else {
            0
        }
    };
    for style in &mut styles[range.start + marker_start..range.start + marker_start + marker_length]
    {
        *style = style.fg(Color::from(Palette::Yellow));
    }
}

fn format_table(
    rows: &[Vec<&str>],
    base_style: Style,
    width: usize,
    code_color: Color,
) -> Vec<Line<'static>> {
    let column_count = rows.first().map_or(0, Vec::len);
    if column_count == 0 {
        return Vec::new();
    }
    let cell_style = Style {
        bg: None,
        ..base_style
    };
    let mut column_widths = vec![1; column_count];
    for row in rows {
        for (column, cell) in row.iter().enumerate().take(column_count) {
            let lines = format_plain_markdown(cell.trim(), cell_style, usize::MAX, code_color);
            let cell_width = lines.iter().map(Line::width).max().unwrap_or_default();
            column_widths[column] = column_widths[column].max(cell_width);
        }
    }
    let spacing = 2 * column_count.saturating_sub(1);
    if width < column_count + spacing {
        return rows
            .iter()
            .flat_map(|row| row.iter())
            .flat_map(|cell| format_markdown(cell.trim(), base_style, width.max(1), code_color))
            .collect();
    }
    while column_widths.iter().sum::<usize>() + spacing > width {
        let widest = column_widths
            .iter_mut()
            .max()
            .expect("a table has at least one column");
        *widest -= 1;
    }
    let mut result = Vec::new();
    for (row_index, row) in rows.iter().enumerate() {
        let cells: Vec<_> = column_widths
            .iter()
            .enumerate()
            .map(|(column, &column_width)| {
                format_plain_markdown(
                    row.get(column).copied().unwrap_or_default().trim(),
                    cell_style,
                    column_width,
                    code_color,
                )
            })
            .collect();
        let height = cells.iter().map(Vec::len).max().unwrap_or_default();
        for line_index in 0..height {
            let mut spans = Vec::new();
            for (column, cell) in cells.iter().enumerate() {
                let line = cell.get(line_index);
                if let Some(line) = line {
                    spans.extend(line.spans.clone());
                }
                if column + 1 < column_count {
                    let cell_width = line.map_or(0, Line::width);
                    spans.push(Span::styled(
                        " ".repeat(column_widths[column].saturating_sub(cell_width) + 2),
                        base_style,
                    ));
                }
            }
            result.push(Line::from(spans).style(base_style));
        }
        if row_index == 0 {
            let separator = column_widths
                .iter()
                .map(|&column_width| "─".repeat(column_width))
                .collect::<Vec<_>>()
                .join("  ");
            result.push(Line::styled(separator, base_style));
        }
    }
    result
}

pub(super) fn format_markdown(
    content: &str,
    base_style: Style,
    width: usize,
    code_color: Color,
) -> Vec<Line<'static>> {
    let mut tables = Vec::new();
    let mut table = None;
    for (event, range) in Parser::new_ext(content, Options::ENABLE_TABLES).into_offset_iter() {
        match event {
            Event::Start(Tag::Table(_)) => table = Some((range, Vec::<Vec<&str>>::new())),
            Event::Start(Tag::TableHead | Tag::TableRow) => {
                if let Some((_, rows)) = &mut table {
                    rows.push(Vec::new());
                }
            }
            Event::Start(Tag::TableCell) => {
                if let Some((_, rows)) = &mut table
                    && let Some(row) = rows.last_mut()
                {
                    row.push(&content[range]);
                }
            }
            Event::End(TagEnd::Table) => {
                if let Some(value) = table.take() {
                    tables.push(value);
                }
            }
            _ => {}
        }
    }
    if tables.is_empty() {
        return format_plain_markdown(content, base_style, width, code_color);
    }
    let mut lines = Vec::new();
    let mut position = 0;
    for (range, rows) in tables {
        if position < range.start {
            let preceding = &content[position..range.start];
            let mut preceding_lines =
                format_plain_markdown(preceding, base_style, width, code_color);
            if preceding.ends_with('\n') {
                preceding_lines.pop();
            }
            lines.extend(preceding_lines);
        }
        lines.extend(format_table(&rows, base_style, width, code_color));
        position = range.end;
    }
    if position < content.len() {
        lines.extend(format_plain_markdown(
            &content[position..],
            base_style,
            width,
            code_color,
        ));
    }
    lines
}

fn format_line(
    mut spans: Vec<Span<'static>>,
    base_style: Style,
    width: usize,
    length: usize,
) -> Line<'static> {
    let style = spans
        .first()
        .and_then(|span| span.style.bg)
        .map_or(base_style, |background| base_style.bg(background));
    if style.bg.is_some() {
        spans.push(Span::styled(
            " ".repeat(width.saturating_sub(length)),
            style,
        ));
    }
    Line::from(spans).style(style)
}

fn format_plain_markdown(
    content: &str,
    base_style: Style,
    width: usize,
    code_color: Color,
) -> Vec<Line<'static>> {
    let heading_color = Color::from(Palette::Yellow);
    let mut visible = vec![true; content.len()];
    let mut styles = vec![base_style; content.len()];
    let mut replacements = BTreeMap::new();
    let mut code_language = None;
    for (event, range) in Parser::new(content).into_offset_iter() {
        match event {
            Event::Start(Tag::Heading { .. }) => {
                for style in &mut styles[range] {
                    *style = style.fg(heading_color).add_modifier(Modifier::BOLD);
                }
            }
            Event::Start(Tag::Item) => highlight_list_marker(content, range, &mut styles),
            Event::Start(Tag::Strong) => {
                for style in &mut styles[range.clone()] {
                    *style = style.add_modifier(Modifier::BOLD);
                }
                hide_delimiters(&mut visible, range, 2);
            }
            Event::Start(Tag::Emphasis) => hide_delimiters(&mut visible, range, 1),
            Event::Start(Tag::Link { dest_url, .. }) => {
                visible[range.clone()].fill(false);
                replacements.insert(range.start, dest_url.into_string());
            }
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(language))) => {
                hide_code_fences(content, range, &mut visible);
                code_language = Some(
                    language
                        .split_whitespace()
                        .next()
                        .unwrap_or_default()
                        .to_owned(),
                );
            }
            Event::End(TagEnd::CodeBlock) => code_language = None,
            Event::Text(_) if code_language.is_some() && base_style.fg.is_none() => {
                highlight_code(
                    content,
                    range,
                    code_language.as_deref().unwrap_or_default(),
                    &mut styles,
                );
            }
            Event::Code(_) => {
                let delimiter_length = content[range.clone()]
                    .bytes()
                    .take_while(|byte| *byte == b'`')
                    .count();
                hide_delimiters(&mut visible, range.clone(), delimiter_length);
                if base_style.fg.is_none() {
                    for style in &mut styles[range] {
                        *style = style.fg(code_color);
                    }
                }
            }
            _ => {}
        }
    }
    let mut rendered = String::new();
    let mut rendered_styles = Vec::new();
    for (position, character) in content.char_indices() {
        if let Some(replacement) = replacements.get(&position) {
            rendered.push_str(replacement);
            rendered_styles.extend(std::iter::repeat_n(styles[position], replacement.len()));
        }
        if visible[position] {
            rendered.push(character);
            rendered_styles.extend(std::iter::repeat_n(styles[position], character.len_utf8()));
        }
    }
    let mut lines = Vec::new();
    let mut position = 0;
    for line in rendered.split('\n') {
        let options =
            textwrap::Options::new(width).word_splitter(textwrap::WordSplitter::NoHyphenation);
        let wrapped = if line.is_empty() {
            vec![std::borrow::Cow::Borrowed("")]
        } else {
            textwrap::wrap(line, options)
        };
        let mut consumed = 0;
        for part in wrapped {
            let part = part.as_ref();
            let offset = consumed + line[consumed..].find(part).unwrap_or_default();
            consumed = offset + part.len();
            let mut spans = Vec::new();
            for (character_position, character) in part.char_indices() {
                let style = rendered_styles[position + offset + character_position];
                spans.push(Span::styled(character.to_string(), style));
            }
            lines.push(format_line(spans, base_style, width, part.width()));
        }
        position += line.len() + 1;
    }
    lines
}
