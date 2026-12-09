use ansi_to_tui::IntoText as _;
use ratatui::{
    style::Style,
    text::{Line, Span},
};

pub(super) fn format_output(
    content: &str,
    style: Style,
    width: usize,
) -> Option<Vec<Line<'static>>> {
    let text = content.trim_end_matches('\n').into_text().ok()?;
    Some(
        text.lines
            .iter()
            .flat_map(|line| wrap_line(line, style, width))
            .collect(),
    )
}

fn wrap_line(line: &Line<'_>, style: Style, width: usize) -> Vec<Line<'static>> {
    let content = line
        .spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect::<String>();
    let options =
        textwrap::Options::new(width).word_splitter(textwrap::WordSplitter::NoHyphenation);
    let wrapped = if content.is_empty() {
        vec![std::borrow::Cow::Borrowed("")]
    } else {
        textwrap::wrap(&content, options)
    };
    let mut consumed = 0;
    wrapped
        .into_iter()
        .map(|part| {
            let start = consumed
                + content[consumed..]
                    .find(part.as_ref())
                    .expect("wrapped text belongs to the original line");
            let end = start + part.len();
            consumed = end;
            let mut offset = 0;
            let spans = line
                .spans
                .iter()
                .filter_map(|span| {
                    let span_start = offset;
                    offset += span.content.len();
                    let overlap_start = start.max(span_start);
                    let overlap_end = end.min(offset);
                    (overlap_start < overlap_end).then(|| {
                        Span::styled(
                            span.content[overlap_start - span_start..overlap_end - span_start]
                                .to_owned(),
                            span.style,
                        )
                    })
                })
                .collect::<Vec<_>>();
            Line::from(spans).style(style)
        })
        .collect()
}
