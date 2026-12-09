mod conversation;
mod input;
mod markdown;
mod selection;
mod status;
mod terminal;
mod theme;

use conversation::FormattedMessages;
use input::Input;
use selection::{
    ScreenSelection, Viewport, begin_selection, draw_selection, get_clicked_row,
    take_selected_text, update_selection,
};
use terminal::TerminalSession;

use std::{collections::HashSet, io, sync::OnceLock};

use crossterm::event::{
    Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use futures_util::{Stream, StreamExt};
use ratatui::{
    Frame, Terminal,
    backend::Backend,
    layout::{Constraint, Layout, Rect},
    style::{Color, Style},
    widgets::{Block, BorderType, Borders, Paragraph},
};
use syntect::parsing::SyntaxSet;
use theme::Palette;
use tokio::io::AsyncWriteExt;

use crate::{
    application::ApplicationError,
    sessions::{Message, Session},
};

fn get_syntaxes() -> &'static SyntaxSet {
    static SYNTAXES: OnceLock<SyntaxSet> = OnceLock::new();
    SYNTAXES.get_or_init(two_face::syntax::extra_newlines)
}

pub(crate) async fn copy_to_clipboard(text: &str, command: Option<&[String]>) -> bool {
    let automatic_command = if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        vec!["wl-copy".to_owned()]
    } else if std::env::var_os("DISPLAY").is_some() {
        vec![
            "xclip".to_owned(),
            "-selection".to_owned(),
            "clipboard".to_owned(),
        ]
    } else {
        Vec::new()
    };
    let command = command.unwrap_or(&automatic_command);
    let Some((program, arguments)) = command.split_first() else {
        return false;
    };
    let child = tokio::process::Command::new(program)
        .args(arguments)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn();
    let Ok(mut child) = child else {
        return false;
    };
    let Some(mut input) = child.stdin.take() else {
        return false;
    };
    if input.write_all(text.as_bytes()).await.is_err() {
        return false;
    }
    drop(input);
    matches!(tokio::time::timeout(std::time::Duration::from_secs(2), child.wait()).await, Ok(Ok(status)) if status.success())
}

#[derive(Clone, Copy)]
pub enum TerminalMode {
    Managed,
    Unmanaged,
}

pub struct Interface<BackendType: Backend, EventSource> {
    terminal: Terminal<BackendType>,
    events: EventSource,
    terminal_session: Option<TerminalSession>,
    formatted_messages: FormattedMessages,
    state: InterfaceState,
    clipboard_command: Option<Vec<String>>,
}

struct InterfaceState {
    input: Input,
    error: Option<String>,
    scroll_from_bottom: usize,
    maximum_scroll: usize,
    selection: Option<ScreenSelection>,
    expanded_reads: HashSet<String>,
    raw_responses: bool,
    screen_area: Rect,
}

impl InterfaceState {
    fn get_viewport(&self) -> Viewport {
        let area = self.screen_area;
        let input_height = self.input.get_height(area.width, area.height);
        Viewport {
            area,
            conversation_height: area.height.saturating_sub(input_height.saturating_add(5)),
            start: self.maximum_scroll.saturating_sub(self.scroll_from_bottom),
        }
    }
}

#[doc = "# Errors\nReturns an error if the terminal cannot be initialized."]
pub fn build_interface<BackendType: Backend, EventSource>(
    backend: BackendType,
    events: EventSource,
    terminal_mode: TerminalMode,
    clipboard_command: Option<Vec<String>>,
) -> Result<Interface<BackendType, EventSource>, ApplicationError>
where
    BackendType::Error: Send + Sync + 'static,
{
    let terminal_session = match terminal_mode {
        TerminalMode::Managed => Some(TerminalSession::start().map_err(|error| {
            ApplicationError::Terminal(format!("Failed to initialize terminal: {error}"))
        })?),
        TerminalMode::Unmanaged => None,
    };
    let terminal = Terminal::new(backend).map_err(|error| {
        ApplicationError::Terminal(format!("Failed to initialize terminal: {error}"))
    })?;
    Ok(Interface {
        terminal,
        events,
        terminal_session,
        formatted_messages: FormattedMessages::default(),
        state: InterfaceState {
            input: Input::default(),
            error: None,
            scroll_from_bottom: usize::MAX,
            maximum_scroll: 0,
            selection: None,
            expanded_reads: HashSet::new(),
            raw_responses: false,
            screen_area: Rect::default(),
        },
        clipboard_command,
    })
}

pub(crate) fn restore_terminal<BackendType: Backend, EventSource>(
    interface: &mut Interface<BackendType, EventSource>,
) -> Result<(), ApplicationError> {
    interface
        .terminal_session
        .as_mut()
        .map_or(Ok(()), TerminalSession::restore)
        .map_err(|error| ApplicationError::Terminal(format!("Failed to restore terminal: {error}")))
}

pub(crate) fn draw<BackendType: Backend, EventSource>(
    interface: &mut Interface<BackendType, EventSource>,
    session: &Session,
    providers: &crate::providers::Providers,
    mcp_tool_count: usize,
    response_started: Option<tokio::time::Instant>,
) -> Result<(), ApplicationError>
where
    BackendType::Error: Send + Sync + 'static,
{
    let state = &mut interface.state;
    interface
        .terminal
        .draw(|frame| {
            if state.screen_area != frame.area() {
                state.selection = None;
                state.screen_area = frame.area();
            }
            draw_interface(
                frame,
                state,
                &mut interface.formatted_messages,
                session,
                providers,
                mcp_tool_count,
                response_started,
            );
            let viewport = state.get_viewport();
            draw_selection(
                frame,
                &mut state.selection,
                viewport.start,
                viewport.conversation_height,
            );
        })
        .map_err(|error| ApplicationError::Terminal(format!("Terminal failed: {error}")))?;
    if let Some(text) = state.selection.as_mut().and_then(take_selected_text)
        && !text.is_empty()
    {
        let clipboard_command = interface.clipboard_command.clone();
        tokio::spawn(async move {
            copy_to_clipboard(&text, clipboard_command.as_deref()).await;
        });
    }
    Ok(())
}

pub(crate) fn take_input<BackendType: Backend, EventSource>(
    interface: &mut Interface<BackendType, EventSource>,
) -> Option<String> {
    (!interface.state.input.is_empty()).then(|| interface.state.input.take())
}

pub(crate) fn queue_input<BackendType: Backend, EventSource>(
    interface: &mut Interface<BackendType, EventSource>,
) {
    interface.state.input.queue_message();
}

pub(crate) fn take_queued_input<BackendType: Backend, EventSource>(
    interface: &mut Interface<BackendType, EventSource>,
) -> Option<String> {
    interface.state.input.take_queued_message()
}

pub(crate) fn restore_queued_input<BackendType: Backend, EventSource>(
    interface: &mut Interface<BackendType, EventSource>,
) {
    interface.state.input.restore_queued_message();
}

pub(crate) async fn edit_input<BackendType: Backend, EventSource>(
    interface: &mut Interface<BackendType, EventSource>,
) -> Result<(), ApplicationError>
where
    BackendType::Error: Send + Sync + 'static,
{
    let Some(editor) = std::env::var_os("EDITOR").filter(|value| !value.is_empty()) else {
        interface.state.error = Some("EDITOR is not set".to_owned());
        return Ok(());
    };
    let managed = interface.terminal_session.is_some();
    restore_terminal(interface)?;
    let result = input::edit_input(&editor, interface.state.input.text()).await;
    if managed {
        interface.terminal_session = Some(TerminalSession::start().map_err(|error| {
            ApplicationError::Terminal(format!("Failed to resume terminal: {error}"))
        })?);
        let area = interface.terminal.get_frame().area();
        interface.terminal.resize(area).map_err(|error| {
            ApplicationError::Terminal(format!("Failed to redraw terminal: {error}"))
        })?;
    }
    match result {
        Ok(text) => interface.state.input.replace_text(text),
        Err(error) => interface.state.error = Some(error),
    }
    Ok(())
}

pub(crate) fn scroll_to_bottom<BackendType: Backend, EventSource>(
    interface: &mut Interface<BackendType, EventSource>,
) {
    interface.state.scroll_from_bottom = 0;
}

pub(crate) fn reset_view<BackendType: Backend, EventSource>(
    interface: &mut Interface<BackendType, EventSource>,
    new_session: bool,
) {
    interface.state.selection = None;
    if new_session {
        interface.state.expanded_reads.clear();
        interface.formatted_messages.clear();
        interface.state.scroll_from_bottom = usize::MAX;
    }
}

pub(crate) fn finish_login<BackendType: Backend, EventSource>(
    interface: &mut Interface<BackendType, EventSource>,
) {
    interface.state.input.clear();
    interface.state.selection = None;
    interface.state.scroll_from_bottom = 0;
}

pub(crate) fn prepend_text<BackendType: Backend, EventSource>(
    interface: &mut Interface<BackendType, EventSource>,
    text: &str,
) {
    interface.state.input.prepend_text(text);
}

pub(crate) fn show_error<BackendType: Backend, EventSource>(
    interface: &mut Interface<BackendType, EventSource>,
    error: String,
) {
    interface.state.error = Some(error);
}

#[derive(Clone, Copy)]
pub(crate) enum Action {
    Exit,
    Submit,
    EditInput,
    PrepareHandoff,
    Abort,
    SwitchPrompt,
    SwitchModel,
    SelectModelSlot(i64),
}

pub(crate) enum InterfaceInput {
    Key(KeyEvent),
    Paste(String),
    Mouse(MouseEvent),
    Exit,
    Redraw,
}

pub(crate) async fn wait_for_input<BackendType, EventSource>(
    interface: &mut Interface<BackendType, EventSource>,
) -> Result<InterfaceInput, ApplicationError>
where
    BackendType: Backend,
    EventSource: Stream<Item = io::Result<Event>> + Unpin,
{
    match interface.events.next().await {
        Some(Ok(Event::Key(key))) if key.kind == KeyEventKind::Press => {
            Ok(InterfaceInput::Key(key))
        }
        Some(Ok(Event::Mouse(mouse))) => Ok(InterfaceInput::Mouse(mouse)),
        Some(Ok(Event::Paste(text))) => Ok(InterfaceInput::Paste(text)),
        Some(Ok(_)) => Ok(InterfaceInput::Redraw),
        Some(Err(error)) => Err(ApplicationError::Terminal(format!(
            "Terminal failed: {error}"
        ))),
        None => Ok(InterfaceInput::Exit),
    }
}

pub(crate) fn handle_input<BackendType: Backend, EventSource>(
    interface: &mut Interface<BackendType, EventSource>,
    input: InterfaceInput,
    messages: &[Message],
) -> Option<Action> {
    let state = &mut interface.state;
    if matches!(input, InterfaceInput::Key(_) | InterfaceInput::Paste(_)) {
        state.error = None;
    }
    match input {
        InterfaceInput::Exit => Some(Action::Exit),
        InterfaceInput::Key(key)
            if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) =>
        {
            Some(Action::Exit)
        }
        InterfaceInput::Key(key)
            if key.code == KeyCode::Char('r') && key.modifiers == KeyModifiers::CONTROL =>
        {
            state.raw_responses = !state.raw_responses;
            state.selection = None;
            interface.formatted_messages.clear();
            None
        }
        InterfaceInput::Key(key) => handle_key(state, key, messages),
        InterfaceInput::Paste(text) => {
            state.input.insert(&text);
            None
        }
        InterfaceInput::Mouse(mouse) => {
            match mouse.kind {
                MouseEventKind::ScrollUp => scroll_up(state, 3),
                MouseEventKind::ScrollDown => scroll_down(state, 3),
                MouseEventKind::Down(MouseButton::Left) => {
                    let viewport = state.get_viewport();
                    begin_selection(&mut state.selection, &viewport, mouse);
                }
                MouseEventKind::Drag(MouseButton::Left) => {
                    let viewport = state.get_viewport();
                    update_selection(&mut state.selection, &viewport, mouse, true);
                }
                MouseEventKind::Up(MouseButton::Left) => {
                    let viewport = state.get_viewport();
                    let clicked_row = state
                        .selection
                        .as_ref()
                        .and_then(|selection| get_clicked_row(selection, &viewport, mouse));
                    update_selection(&mut state.selection, &viewport, mouse, false);
                    if let Some(row) = clicked_row
                        && let Some(call_id) = interface.formatted_messages.read_call_at(row)
                    {
                        if !state.expanded_reads.remove(&call_id) {
                            state.expanded_reads.insert(call_id);
                        }
                        interface.formatted_messages.clear();
                        state.selection = None;
                    }
                }
                _ => {}
            }
            None
        }
        InterfaceInput::Redraw => None,
    }
}

fn handle_key(state: &mut InterfaceState, key: KeyEvent, messages: &[Message]) -> Option<Action> {
    if state.input.handle_key(
        key,
        usize::from(state.screen_area.width.saturating_sub(2)),
        messages,
    ) {
        return None;
    }
    match key.code {
        KeyCode::Esc => return Some(Action::Abort),
        KeyCode::Tab if key.modifiers.is_empty() => return Some(Action::SwitchPrompt),
        KeyCode::Enter => return Some(Action::Submit),
        KeyCode::Char('e') if key.modifiers == KeyModifiers::CONTROL => {
            return Some(Action::EditInput);
        }
        KeyCode::Char('s') if key.modifiers == KeyModifiers::CONTROL => {
            return Some(Action::PrepareHandoff);
        }
        KeyCode::Char(' ') if key.modifiers == KeyModifiers::CONTROL => {
            return Some(Action::SwitchModel);
        }
        KeyCode::Char(character)
            if key.modifiers == KeyModifiers::CONTROL && character.is_ascii_digit() =>
        {
            return Some(Action::SelectModelSlot(i64::from(
                character
                    .to_digit(10)
                    .expect("ASCII digits have a numeric value"),
            )));
        }
        KeyCode::End if key.modifiers.contains(KeyModifiers::CONTROL) => {
            state.scroll_from_bottom = 0;
        }
        KeyCode::PageUp => scroll_up(state, 8),
        KeyCode::PageDown => scroll_down(state, 8),
        _ => {}
    }
    None
}

pub(crate) fn is_selection_dragging<BackendType: Backend, EventSource>(
    interface: &Interface<BackendType, EventSource>,
) -> bool {
    let state = &interface.state;
    state
        .selection
        .as_ref()
        .is_some_and(|selection| selection.drag_pointer.is_some())
}

pub(crate) fn advance_selection_scroll<BackendType: Backend, EventSource>(
    interface: &mut Interface<BackendType, EventSource>,
) {
    let state = &mut interface.state;
    let Some(mouse) = state
        .selection
        .as_ref()
        .and_then(|selection| selection.drag_pointer)
    else {
        return;
    };
    let viewport = state.get_viewport();
    let area = viewport.area;
    let conversation_height = viewport.conversation_height;
    if conversation_height == 0 {
        return;
    }
    if mouse.row <= area.y + 2 {
        scroll_up(state, 1);
    } else if mouse.row == area.y + conversation_height + 1 {
        scroll_down(state, 1);
    } else {
        return;
    }
    let viewport = state.get_viewport();
    update_selection(&mut state.selection, &viewport, mouse, true);
}

fn scroll_up(state: &mut InterfaceState, lines: usize) {
    state.scroll_from_bottom = state
        .scroll_from_bottom
        .saturating_add(lines)
        .min(state.maximum_scroll);
}

fn scroll_down(state: &mut InterfaceState, lines: usize) {
    state.scroll_from_bottom = state
        .scroll_from_bottom
        .min(state.maximum_scroll)
        .saturating_sub(lines);
}

fn draw_prompt_heading(
    frame: &mut Frame<'_>,
    heading: Rect,
    session: &Session,
    mcp_tool_count: usize,
) {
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
            Paragraph::new(format!(
                "─ {} {} ",
                session.get_prompt().name,
                session.get_prompt().tools.len() + mcp_tool_count
            ))
            .style(Style::default().fg(Color::from(Palette::MutedGray))),
            title_area,
        );
        frame.render_widget(
            Paragraph::new(format!(" {} ─", session.get_start()))
                .right_aligned()
                .style(Style::default().fg(Color::from(Palette::MutedGray))),
            title_area,
        );
    }
}

fn draw_interface(
    frame: &mut Frame<'_>,
    state: &mut InterfaceState,
    formatted_messages: &mut FormattedMessages,
    session: &Session,
    providers: &crate::providers::Providers,
    mcp_tool_count: usize,
    response_started: Option<tokio::time::Instant>,
) {
    frame.render_widget(
        Block::default().style(
            Style::default()
                .fg(Color::from(Palette::PaleBlue))
                .bg(Color::from(Palette::DarkPurple)),
        ),
        frame.area(),
    );
    let input_height = state
        .input
        .get_height(frame.area().width, frame.area().height);
    let statistics = &session.statistics;
    let scroll_from_bottom = &mut state.scroll_from_bottom;
    let maximum_scroll = &mut state.maximum_scroll;
    let panels = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(0),
    ])
    .split(frame.area());
    draw_prompt_heading(frame, panels[0], session, mcp_tool_count);
    let areas = Layout::vertical([
        Constraint::Min(0),
        Constraint::Length(1),
        Constraint::Length(input_height),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .split(panels[2]);
    let width = usize::from(areas[0].width).max(1);
    let queued_message = state
        .input
        .queued_message()
        .map(|message| Message::User(message.to_owned()));
    formatted_messages.update(
        &session.messages,
        queued_message.as_ref(),
        width,
        &state.expanded_reads,
        state.raw_responses,
    );
    let line_count = formatted_messages.get_line_count();
    let height = usize::from(areas[0].height);
    let previous_maximum_scroll = *maximum_scroll;
    *maximum_scroll = line_count.saturating_sub(height);
    if *scroll_from_bottom > 0 && *scroll_from_bottom != usize::MAX {
        *scroll_from_bottom = scroll_from_bottom
            .saturating_add(maximum_scroll.saturating_sub(previous_maximum_scroll))
            .saturating_sub(previous_maximum_scroll.saturating_sub(*maximum_scroll));
    }
    *scroll_from_bottom = (*scroll_from_bottom).min(*maximum_scroll);
    let start = maximum_scroll.saturating_sub(*scroll_from_bottom);
    let visible = formatted_messages.get_visible_lines(start, height);
    frame.render_widget(Paragraph::new(visible), areas[0]);
    let input_area = Rect::new(
        areas[1].x,
        areas[1].y,
        areas[1].width,
        areas[1].height + areas[2].height + areas[3].height,
    );
    let input_border = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(Color::from(Palette::DeepBlueGray)));
    let input_content = input_border.inner(input_area);
    frame.render_widget(input_border, input_area);
    state.input.draw(frame, input_content);
    if let Some(error) = &state.error {
        frame.render_widget(
            Paragraph::new(error.as_str()).style(Style::default().fg(Color::from(Palette::Red))),
            areas[4],
        );
    } else {
        status::render(
            frame,
            areas[4],
            statistics,
            response_started,
            providers,
            &session.selection,
        );
    }
}
