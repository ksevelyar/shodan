use std::{collections::HashSet, fmt::Write};

use crossterm::event::MouseEvent;
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Style},
    widgets::{Block, BorderType, Borders, Paragraph},
};

use super::{
    conversation::FormattedMessages,
    input::Input,
    markdown::format_markdown,
    selection::{ScreenSelection, Viewport, draw_selection},
    status,
    theme::Palette,
};
use crate::{
    agent::Message,
    applications::configuration::{ApplicationAction, Command, Hotkeys, InterfaceAction},
};

#[derive(Default)]
pub(super) enum View {
    #[default]
    Conversation,
    Help,
    ProviderLogin,
}

pub(super) struct Screen {
    pub(super) input: Input,
    pub(super) view: View,
    pub(super) help_scroll: usize,
    pub(super) maximum_help_scroll: usize,
    pub(super) login_messages: Vec<Message>,
    pub(super) login_active: bool,
    error: Option<String>,
    scroll_from_bottom: usize,
    maximum_scroll: usize,
    selection: Option<ScreenSelection>,
    pressed_read: Option<String>,
    expanded_reads: HashSet<String>,
    raw_responses: bool,
    area: Rect,
    formatted_messages: FormattedMessages,
    raw_formatted_messages: FormattedMessages,
}

impl Default for Screen {
    fn default() -> Self {
        Self {
            input: Input::default(),
            view: View::default(),
            help_scroll: 0,
            maximum_help_scroll: 0,
            login_messages: Vec::new(),
            login_active: false,
            error: None,
            scroll_from_bottom: usize::MAX,
            maximum_scroll: 0,
            selection: None,
            pressed_read: None,
            expanded_reads: HashSet::new(),
            raw_responses: false,
            area: Rect::default(),
            formatted_messages: FormattedMessages::default(),
            raw_formatted_messages: FormattedMessages::default(),
        }
    }
}

impl Screen {
    fn get_viewport(&self) -> Viewport {
        let area = self.area;
        let input_height = self.input.get_height(area.width, area.height);
        Viewport {
            area,
            conversation_height: area.height.saturating_sub(input_height.saturating_add(5)),
            start: self.maximum_scroll.saturating_sub(self.scroll_from_bottom),
        }
    }

    pub(super) fn get_input_width(&self) -> usize {
        usize::from(self.area.width.saturating_sub(2))
    }

    pub(super) fn show_error(&mut self, error: String) {
        self.error = Some(error);
    }

    pub(super) fn clear_error(&mut self) {
        self.error = None;
    }

    pub(super) fn scroll_to_top(&mut self) {
        self.scroll_from_bottom = self.maximum_scroll;
    }

    pub(super) fn scroll_to_bottom(&mut self) {
        self.scroll_from_bottom = 0;
    }

    pub(super) fn reset_view(&mut self) {
        self.selection = None;
        self.pressed_read = None;
        self.expanded_reads.clear();
        self.formatted_messages.clear();
        self.raw_formatted_messages.clear();
        self.scroll_from_bottom = usize::MAX;
    }

    pub(super) fn start_login(&mut self) {
        self.view = View::ProviderLogin;
        self.login_active = true;
        self.login_messages.clear();
        self.formatted_messages.clear();
        self.raw_formatted_messages.clear();
    }

    pub(super) fn finish_login(&mut self) {
        self.view = View::Conversation;
        self.login_active = false;
        self.login_messages.clear();
        self.formatted_messages.clear();
        self.raw_formatted_messages.clear();
        self.input.clear();
        self.selection = None;
        self.pressed_read = None;
        self.scroll_to_bottom();
    }

    pub(super) fn toggle_raw_responses(&mut self) {
        self.raw_responses = !self.raw_responses;
        self.selection = None;
        self.pressed_read = None;
    }

    pub(super) fn begin_selection(&mut self, mouse: MouseEvent) {
        let viewport = self.get_viewport();
        let formatted = if self.raw_responses {
            &self.raw_formatted_messages
        } else {
            &self.formatted_messages
        };
        self.pressed_read = viewport
            .get_conversation_row(mouse)
            .and_then(|row| formatted.read_call_at(row));
        self.selection = ScreenSelection::begin(&viewport, mouse);
    }

    pub(super) fn extend_selection(&mut self, mouse: MouseEvent) {
        let viewport = self.get_viewport();
        if let Some(selection) = &mut self.selection {
            selection.drag(&viewport, mouse);
        }
    }

    pub(super) fn finish_selection(&mut self, mouse: MouseEvent) {
        let viewport = self.get_viewport();
        let clicked = self
            .selection
            .as_mut()
            .is_some_and(|selection| selection.release(&viewport, mouse));
        let clicked_read = self.pressed_read.take().filter(|_| clicked);
        if let Some(call_id) = clicked_read {
            self.formatted_messages.invalidate_read(&call_id);
            self.raw_formatted_messages.invalidate_read(&call_id);
            if !self.expanded_reads.remove(&call_id) {
                self.expanded_reads.insert(call_id);
            }
            self.selection = None;
        }
    }

    pub(super) fn take_selected_text(&mut self) -> Option<String> {
        self.selection
            .as_mut()
            .and_then(ScreenSelection::take_selected_text)
    }
}

pub(super) fn scroll_up(screen: &mut Screen, lines: usize) {
    screen.scroll_from_bottom = screen
        .scroll_from_bottom
        .saturating_add(lines)
        .min(screen.maximum_scroll);
}

pub(super) fn scroll_down(screen: &mut Screen, lines: usize) {
    screen.scroll_from_bottom = screen
        .scroll_from_bottom
        .min(screen.maximum_scroll)
        .saturating_sub(lines);
}

pub(super) fn is_selection_dragging(screen: &Screen) -> bool {
    !matches!(screen.view, View::Help)
        && screen
            .selection
            .as_ref()
            .is_some_and(|selection| selection.drag_pointer.is_some())
}

pub(super) fn advance_selection_scroll(screen: &mut Screen) {
    if matches!(screen.view, View::Help) {
        return;
    }
    let Some(mouse) = screen
        .selection
        .as_ref()
        .and_then(|selection| selection.drag_pointer)
    else {
        return;
    };
    let viewport = screen.get_viewport();
    let area = viewport.area;
    let conversation_height = viewport.conversation_height;
    if conversation_height == 0 {
        return;
    }
    if mouse.row <= area.y + 2 {
        scroll_up(screen, 1);
    } else if mouse.row == area.y + conversation_height + 1 {
        scroll_down(screen, 1);
    } else {
        return;
    }
    screen.extend_selection(mouse);
}

fn draw_prompt_heading(frame: &mut Frame<'_>, heading: Rect, status: &crate::agent::DisplayStatus) {
    frame.render_widget(
        Paragraph::new("─".repeat(usize::from(heading.width)))
            .style(Style::default().fg(Color::from(Palette::DeepBlueGray))),
        heading,
    );
    if heading.width >= 2 {
        frame.render_widget(
            Paragraph::new("╰").style(Style::default().fg(Color::from(Palette::DeepBlueGray))),
            Rect::new(heading.x, heading.y, 1, heading.height),
        );
        frame.render_widget(
            Paragraph::new("╯").style(Style::default().fg(Color::from(Palette::DeepBlueGray))),
            Rect::new(heading.right() - 1, heading.y, 1, heading.height),
        );
        let title_area = Rect::new(heading.x + 1, heading.y, heading.width - 2, heading.height);
        frame.render_widget(
            Paragraph::new(format!("─ {} {} ", status.prompt_name, status.tool_count))
                .style(Style::default().fg(Color::from(Palette::MutedGray))),
            title_area,
        );
        frame.render_widget(
            Paragraph::new(format!(" {} ─", status.session_start))
                .right_aligned()
                .style(Style::default().fg(Color::from(Palette::MutedGray))),
            title_area,
        );
    }
}

fn prepare_screen(frame: &mut Frame<'_>, screen: &mut Screen) {
    if screen.area != frame.area() {
        screen.selection = None;
        screen.area = frame.area();
    }
    frame.render_widget(
        Block::default().style(
            Style::default()
                .fg(Color::from(Palette::PaleBlue))
                .bg(Color::from(Palette::DarkPurple)),
        ),
        frame.area(),
    );
}

pub(super) fn draw_screen(
    frame: &mut Frame<'_>,
    screen: &mut Screen,
    display: &super::Display,
    hotkeys: &Hotkeys,
) {
    prepare_screen(frame, screen);
    match screen.view {
        View::Conversation => draw_conversation(frame, screen, display),
        View::ProviderLogin => draw_login(frame, screen),
        View::Help => draw_help(frame, screen, hotkeys),
    }
}

pub(super) fn draw_login_screen(frame: &mut Frame<'_>, screen: &mut Screen) {
    prepare_screen(frame, screen);
    draw_login(frame, screen);
}

fn draw_login(frame: &mut Frame<'_>, screen: &mut Screen) {
    let areas = calculate_conversation_areas(frame.area(), &screen.input);
    draw_conversation_history(frame, screen, None, areas.history);
    draw_input(frame, &mut screen.input, areas.input);
    let viewport = screen.get_viewport();
    draw_selection(frame, &mut screen.selection, &viewport);
}

struct ConversationAreas {
    heading: Rect,
    history: Rect,
    input: Rect,
    status: Rect,
}

fn calculate_conversation_areas(area: Rect, input: &Input) -> ConversationAreas {
    let input_height = input.get_height(area.width, area.height);
    let panels = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(0),
    ])
    .split(area);
    let areas = Layout::vertical([
        Constraint::Min(0),
        Constraint::Length(1),
        Constraint::Length(input_height),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .split(panels[2]);
    ConversationAreas {
        heading: panels[0],
        history: areas[0],
        input: Rect::new(
            areas[1].x,
            areas[1].y,
            areas[1].width,
            areas[1].height + areas[2].height + areas[3].height,
        ),
        status: areas[4],
    }
}

fn draw_conversation(frame: &mut Frame<'_>, screen: &mut Screen, display: &super::Display) {
    let areas = calculate_conversation_areas(frame.area(), &screen.input);
    draw_prompt_heading(frame, areas.heading, &display.status);
    draw_conversation_history(frame, screen, Some(display), areas.history);
    draw_input(frame, &mut screen.input, areas.input);
    draw_status(
        frame,
        screen.error.as_deref(),
        &display.status,
        areas.status,
    );
    let viewport = screen.get_viewport();
    draw_selection(frame, &mut screen.selection, &viewport);
}

fn draw_conversation_history(
    frame: &mut Frame<'_>,
    screen: &mut Screen,
    display: Option<&super::Display>,
    area: Rect,
) {
    let formatted_messages = if screen.raw_responses {
        &mut screen.raw_formatted_messages
    } else {
        &mut screen.formatted_messages
    };
    let queued_message = screen
        .input
        .queued_message()
        .map(|message| Message::Text(message.to_owned()));
    let messages = display.map_or(&screen.login_messages, |display| &display.messages);
    formatted_messages.update(
        messages,
        queued_message.as_ref(),
        usize::from(area.width).max(1),
        &screen.expanded_reads,
        screen.raw_responses,
    );
    let height = usize::from(area.height);
    let start = update_scroll_position(
        &mut screen.scroll_from_bottom,
        &mut screen.maximum_scroll,
        formatted_messages.get_line_count(),
        height,
    );
    if let Err(error) = formatted_messages.highlight_window(start, height) {
        screen.error.get_or_insert_with(|| error.to_owned());
    }
    let visible = formatted_messages.get_visible_lines(start, height);
    frame.render_widget(Paragraph::new(visible), area);
}

fn update_scroll_position(
    scroll_from_bottom: &mut usize,
    maximum_scroll: &mut usize,
    line_count: usize,
    height: usize,
) -> usize {
    let previous_maximum = *maximum_scroll;
    *maximum_scroll = line_count.saturating_sub(height);
    if *scroll_from_bottom > 0 && *scroll_from_bottom != usize::MAX {
        *scroll_from_bottom = scroll_from_bottom
            .saturating_add(maximum_scroll.saturating_sub(previous_maximum))
            .saturating_sub(previous_maximum.saturating_sub(*maximum_scroll));
    }
    *scroll_from_bottom = (*scroll_from_bottom).min(*maximum_scroll);
    maximum_scroll.saturating_sub(*scroll_from_bottom)
}

fn draw_input(frame: &mut Frame<'_>, input: &mut Input, area: Rect) {
    let border = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(Color::from(Palette::DeepBlueGray)));
    let content = border.inner(area);
    frame.render_widget(border, area);
    input.draw(frame, content);
}

fn draw_status(
    frame: &mut Frame<'_>,
    error: Option<&str>,
    status: &crate::agent::DisplayStatus,
    area: Rect,
) {
    if let Some(error) = error {
        frame.render_widget(
            Paragraph::new(error).style(Style::default().fg(Color::from(Palette::Red))),
            area,
        );
    } else {
        status::render(frame, area, status);
    }
}

fn format_help(hotkeys: &Hotkeys) -> String {
    let mut builtin = String::new();
    let mut prompts = String::new();
    let mut models = String::new();
    let mut bindings = hotkeys.get_bindings();
    bindings.sort_by_key(|(_, command)| {
        !matches!(command, Command::Interface(InterfaceAction::ToggleHelp))
    });
    for (key, command) in bindings {
        let section = match command {
            Command::Application(ApplicationAction::SelectPrompt { .. }) => &mut prompts,
            Command::Application(ApplicationAction::SelectModel { .. }) => &mut models,
            _ => &mut builtin,
        };
        let instruction = if matches!(command, Command::Interface(InterfaceAction::ToggleHelp)) {
            " (press to close this screen)"
        } else {
            ""
        };
        writeln!(section, "| `{key}` | {command}{instruction} |")
            .expect("writing to a string succeeds");
    }
    format!(
        "## Builtin
| Hotkey | Action |
| --- | --- |
{builtin}
## Prompts
| Hotkey | Action |
| --- | --- |
{prompts}
## Models
| Hotkey | Action |
| --- | --- |
{models}"
    )
}

fn draw_help(frame: &mut Frame<'_>, screen: &mut Screen, hotkeys: &Hotkeys) {
    let area = frame.area();
    let lines = format_markdown(
        &format_help(hotkeys),
        Style::default(),
        usize::from(area.width).max(1),
        Color::Cyan,
    );
    let height = usize::from(area.height);
    screen.maximum_help_scroll = lines.len().saturating_sub(height);
    screen.help_scroll = screen.help_scroll.min(screen.maximum_help_scroll);
    let visible = lines
        .iter()
        .skip(screen.help_scroll)
        .take(height)
        .cloned()
        .collect::<Vec<_>>();
    let width = visible
        .iter()
        .map(ratatui::text::Line::width)
        .max()
        .unwrap_or_default()
        .min(usize::from(area.width));
    let width = u16::try_from(width).expect("help width fits in the terminal");
    let height = u16::try_from(visible.len()).expect("help height fits in the terminal");
    let target = Rect::new(
        area.x + (area.width - width) / 2,
        area.y + (area.height - height) / 2,
        width,
        height,
    );
    frame.render_widget(Paragraph::new(visible), target);
}
