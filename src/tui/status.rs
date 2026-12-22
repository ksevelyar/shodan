use ratatui::{
    Frame,
    layout::{Constraint, Flex, Layout, Rect},
    style::{Color, Style},
    widgets::{Block, Paragraph},
};
use unicode_width::UnicodeWidthStr;

use super::theme::Palette;
use crate::sessions::Statistics;

pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    display: &crate::application::DisplayStatus,
) {
    let statistics = &display.statistics;
    let token_statistics = format_token_statistics(statistics, display.context_budget);
    let status = match (display.response_started, display.mcp) {
        (Some(started), _) => format_spinner(statistics.total_response_duration, started),
        (None, crate::application::McpStatus::Connecting(started)) => {
            format!("MCP {}", get_spinner_frame(started))
        }
        (None, crate::application::McpStatus::Failed) => "Tab to reconnect".to_owned(),
        (None, crate::application::McpStatus::Ready) => format_response_time(statistics),
    };

    let center_width = u16::try_from(status.width())
        .unwrap_or(u16::MAX)
        .min(area.width);
    let [center] = Layout::horizontal([Constraint::Length(center_width)])
        .flex(Flex::Center)
        .areas(area);
    let left = Rect::new(area.x, area.y, center.x - area.x, area.height);
    let right = Rect::new(
        center.right(),
        area.y,
        area.right() - center.right(),
        area.height,
    );

    frame.render_widget(
        Block::default().style(Style::default().fg(Color::from(Palette::MutedGray))),
        area,
    );
    frame.render_widget(Paragraph::new(token_statistics), left);
    frame.render_widget(Paragraph::new(status), center);
    frame.render_widget(
        Paragraph::new(display.model.as_str()).right_aligned(),
        right,
    );
}

fn format_token_statistics(statistics: &Statistics, context_budget: Option<u64>) -> String {
    let sent = statistics
        .total_input_tokens
        .saturating_sub(statistics.total_cached_tokens);
    let input_tokens = u128::from(statistics.total_input_tokens);
    let cache_percentage = (u128::from(statistics.total_cached_tokens) * 100 + input_tokens / 2)
        .checked_div(input_tokens)
        .unwrap_or(0);
    let context = statistics.context_tokens.zip(context_budget).map_or_else(
        String::new,
        |(usage, budget)| {
            let percentage =
                (u128::from(usage) * 100 + u128::from(budget) / 2) / u128::from(budget);
            let rounded_budget = budget / 1000;
            format!(" CX{percentage}%/{rounded_budget}k")
        },
    );

    let cost = statistics
        .total_cost
        .map_or_else(String::new, |cost| format!(" ${cost:.3}"));

    format!(
        "↑{} ↓{} CH{cache_percentage}%{context}{cost}",
        format_count(sent),
        format_count(statistics.total_output_tokens),
    )
}

fn format_spinner(
    total_response_duration: std::time::Duration,
    started: tokio::time::Instant,
) -> String {
    let elapsed = started.elapsed();
    let seconds = total_response_duration.saturating_add(elapsed).as_secs();
    let total = format_total_time(seconds);

    format!(
        "{total}{} {}",
        get_spinner_frame(started),
        format_duration(elapsed.as_secs())
    )
}

fn get_spinner_frame(started: tokio::time::Instant) -> char {
    let frames = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];
    let frame = started.elapsed().as_millis() / 80 % frames.len() as u128;
    frames[usize::try_from(frame).expect("the spinner frame index fits in usize")]
}

fn format_response_time(statistics: &Statistics) -> String {
    let total = format_total_time(statistics.total_response_duration.as_secs());

    match statistics.response_duration {
        Some(duration) => format!("{total}⌛{}", format_duration(duration.as_secs())),
        None => total.trim_end().to_owned(),
    }
}

fn format_total_time(seconds: u64) -> String {
    if seconds >= 60 {
        format!("{}m ", seconds / 60)
    } else {
        String::new()
    }
}

fn format_duration(seconds: u64) -> String {
    let seconds_per_minute = 60;
    if seconds < seconds_per_minute {
        format!("{seconds}s")
    } else {
        let minutes = seconds / seconds_per_minute;
        let remaining_seconds = seconds % seconds_per_minute;
        format!("{minutes}m{remaining_seconds}s")
    }
}

fn format_count(count: u64) -> String {
    if count >= 1000 {
        format!("{}k", count / 1000)
    } else {
        count.to_string()
    }
}
