use ratatui::{
    Frame,
    layout::{Constraint, Flex, Layout, Rect},
    style::{Color, Style},
    widgets::{Block, Paragraph},
};
use unicode_width::UnicodeWidthStr;

use super::theme::Palette;
use crate::{
    providers::{ModelSelection, Providers},
    sessions::{Session, Statistics},
};

pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    session: &Session,
    response_started: Option<tokio::time::Instant>,
    mcp_status: super::McpStatus,
    providers: &Providers,
) {
    let statistics = &session.statistics;
    let token_statistics = format_token_statistics(statistics, session.get_context_budget());
    let status = match (response_started, mcp_status) {
        (Some(started), _) => format_spinner(statistics.total_response_time, started),
        (None, super::McpStatus::Connecting(started)) => {
            format!("MCP {}", get_spinner_frame(started))
        }
        (None, super::McpStatus::Failed) => "Tab to reconnect".to_owned(),
        (None, super::McpStatus::Ready) => format_response_time(statistics),
    };
    let model_selection = format_model_selection(providers, &session.selection);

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
    frame.render_widget(Paragraph::new(model_selection).right_aligned(), right);
}

fn format_token_statistics(statistics: &Statistics, context_budget: Option<u64>) -> String {
    let sent = statistics
        .prompt_tokens
        .saturating_sub(statistics.cached_tokens);
    let prompt_tokens = u128::from(statistics.prompt_tokens);
    let cache_percentage = (u128::from(statistics.cached_tokens) * 100 + prompt_tokens / 2)
        .checked_div(prompt_tokens)
        .unwrap_or(0);
    let context =
        statistics
            .context_usage
            .zip(context_budget)
            .map_or_else(String::new, |(usage, budget)| {
                let percentage =
                    (u128::from(usage) * 100 + u128::from(budget) / 2) / u128::from(budget);
                let rounded_budget = budget / 1000;
                format!(" CX{percentage}%/{rounded_budget}k")
            });

    let cost = statistics
        .cost
        .map_or_else(String::new, |cost| format!(" ${cost:.3}"));

    format!(
        "↑{} ↓{} CH{cache_percentage}%{context}{cost}",
        format_count(sent),
        format_count(statistics.completion_tokens),
    )
}

fn format_spinner(
    total_response_time: std::time::Duration,
    started: tokio::time::Instant,
) -> String {
    let elapsed = started.elapsed();
    let seconds = total_response_time.saturating_add(elapsed).as_secs();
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
    let total = format_total_time(statistics.total_response_time.as_secs());

    match statistics.response_time {
        Some(duration) => format!("{total}⌛{}", format_duration(duration.as_secs())),
        None => total.trim_end().to_owned(),
    }
}

fn format_model_selection(providers: &Providers, selection: &ModelSelection) -> String {
    let model = providers.model(selection);
    let thinking_level = model.thinking_level.map_or_else(String::new, |level| {
        format!(" {}", level.as_provider_value())
    });
    let provider = providers.provider(selection).get_name();

    format!("{provider} {}{thinking_level}", model.name)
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
