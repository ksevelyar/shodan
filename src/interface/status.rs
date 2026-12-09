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
    sessions::Statistics,
};

pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    statistics: &Statistics,
    response_started: Option<tokio::time::Instant>,
    providers: &Providers,
    selection: &ModelSelection,
) {
    let token_statistics = format_token_statistics(statistics, providers.context_budget);
    let response_time = match response_started {
        Some(started) => format_spinner(statistics, started),
        None => format_response_time(statistics),
    };
    let model_selection = format_model_selection(providers, selection);

    let center_width = u16::try_from(response_time.width())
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
    frame.render_widget(Paragraph::new(response_time), center);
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

fn format_spinner(statistics: &Statistics, started: tokio::time::Instant) -> String {
    let spinner_frames = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];
    let frame_duration = 80;
    let elapsed = started.elapsed();
    let frame_index =
        usize::try_from(elapsed.as_millis() / frame_duration % spinner_frames.len() as u128)
            .expect("the spinner frame index fits in usize");
    let total = if statistics.timed_responses > 0 {
        let seconds = statistics
            .total_response_time
            .as_secs()
            .saturating_add(elapsed.as_secs());
        format!("{} ", format_duration(seconds))
    } else {
        String::new()
    };

    format!(
        "{total}{} {}",
        spinner_frames[frame_index],
        format_duration(elapsed.as_secs())
    )
}

fn format_response_time(statistics: &Statistics) -> String {
    statistics
        .response_time
        .map_or_else(String::new, |duration| {
            let total = if statistics.timed_responses > 1 {
                format!(
                    "{} ",
                    format_duration(statistics.total_response_time.as_secs())
                )
            } else {
                String::new()
            };

            format!("{total}⌛{}", format_duration(duration.as_secs()))
        })
}

fn format_model_selection(providers: &Providers, selection: &ModelSelection) -> String {
    let model = providers.model(selection);
    let thinking_level = model.thinking_level.map_or_else(String::new, |level| {
        format!(" {}", level.as_provider_value())
    });
    let provider = providers.provider(selection).get_name();

    format!("{provider} {}{thinking_level}", model.name)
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
