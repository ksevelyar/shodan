mod clipboard;
mod controls;
mod conversation;
mod input;
mod markdown;
mod screen;
mod selection;
mod status;
mod terminal;
mod theme;

use screen::Screen;
use terminal::Console;

use std::io;

use crossterm::event::{Event, KeyEvent, KeyEventKind, MouseEvent};
use futures_util::{Stream, StreamExt};
use ratatui::backend::Backend;

use crate::{
    application::ApplicationError,
    sessions::{Message, Session},
};

pub(crate) use clipboard::copy_to_clipboard;

#[derive(Clone, Copy)]
pub enum TerminalMode {
    Managed,
    Unmanaged,
}

pub struct Tui<BackendType: Backend, EventSource> {
    terminal: Console<BackendType>,
    events: EventSource,
    screen: Screen,
    clipboard_command: Option<Vec<String>>,
    waiting: bool,
}

#[doc = "# Errors\nReturns an error if the terminal cannot be initialized."]
pub fn build_tui<BackendType: Backend, EventSource>(
    backend: BackendType,
    events: EventSource,
    terminal_mode: TerminalMode,
    clipboard_command: Option<Vec<String>>,
) -> Result<Tui<BackendType, EventSource>, ApplicationError>
where
    BackendType::Error: Send + Sync + 'static,
{
    let terminal = Console::start(backend, terminal_mode)?;
    Ok(Tui {
        terminal,
        events,
        screen: Screen::default(),
        clipboard_command,
        waiting: false,
    })
}

pub(crate) fn restore_terminal<BackendType: Backend, EventSource>(
    tui: &mut Tui<BackendType, EventSource>,
) -> Result<(), ApplicationError>
where
    BackendType::Error: Send + Sync + 'static,
{
    tui.terminal.restore()
}

#[derive(Clone, Copy)]
pub(crate) enum McpStatus {
    Ready,
    Connecting(tokio::time::Instant),
    Failed,
}

pub(crate) fn draw<BackendType: Backend, EventSource>(
    tui: &mut Tui<BackendType, EventSource>,
    session: &Session,
    providers: &crate::providers::Providers,
    mcp_tool_count: usize,
    response_started: Option<tokio::time::Instant>,
    mcp_status: McpStatus,
    hotkeys: &crate::settings::Hotkeys,
) -> Result<(), ApplicationError>
where
    BackendType::Error: Send + Sync + 'static,
{
    let screen = &mut tui.screen;
    tui.terminal.draw(|frame| {
        screen::draw_screen(
            frame,
            screen,
            session,
            providers,
            mcp_tool_count,
            (response_started, mcp_status),
            hotkeys,
        );
    })?;
    if let Some(text) = screen.take_selected_text()
        && !text.is_empty()
    {
        let clipboard_command = tui.clipboard_command.clone();
        tokio::spawn(async move {
            copy_to_clipboard(&text, clipboard_command.as_deref()).await;
        });
    }
    Ok(())
}

pub(crate) fn finish_turn<BackendType: Backend, EventSource>(
    tui: &mut Tui<BackendType, EventSource>,
    ready: bool,
    event_sender: &crate::application::ApplicationEventSender,
) {
    tui.waiting = false;
    if !ready {
        tui.screen.input.restore_queued_message();
        return;
    }
    if let Some(message) = tui.screen.input.take_queued_message() {
        tui.waiting = true;
        event_sender
            .send(crate::application::ApplicationEvent::Ux(
                crate::application::UxEvent::MessageSubmitted(message),
            ))
            .expect("the application event receiver is available");
        tui.screen.scroll_to_bottom();
    }
}

pub(crate) fn restore_queued_input<BackendType: Backend, EventSource>(
    tui: &mut Tui<BackendType, EventSource>,
) {
    tui.waiting = false;
    tui.screen.input.restore_queued_message();
}

pub(crate) async fn edit_input<BackendType: Backend, EventSource>(
    tui: &mut Tui<BackendType, EventSource>,
    working_directory: &std::path::Path,
    editor: Option<&str>,
) -> Result<(), ApplicationError>
where
    BackendType::Error: Send + Sync + 'static,
{
    let Some(editor) = editor
        .map(std::ffi::OsString::from)
        .or_else(|| std::env::var_os("EDITOR"))
        .filter(|value| !value.is_empty())
    else {
        tui.screen.show_error("EDITOR is not set".to_owned());
        return Ok(());
    };
    let managed = tui.terminal.is_managed();
    tui.terminal.restore()?;
    let result = input::edit_input(&editor, tui.screen.input.text(), working_directory).await;
    if managed {
        tui.terminal.resume()?;
    }
    match result {
        Ok(text) => tui.screen.input.replace_text(text),
        Err(error) => tui.screen.show_error(error),
    }
    Ok(())
}

pub(crate) fn scroll_to_bottom<BackendType: Backend, EventSource>(
    tui: &mut Tui<BackendType, EventSource>,
) {
    tui.screen.scroll_to_bottom();
}

pub(crate) fn reset_view<BackendType: Backend, EventSource>(
    tui: &mut Tui<BackendType, EventSource>,
    new_session: bool,
) {
    tui.screen.reset_view(new_session);
}

pub(crate) fn start_login<BackendType: Backend, EventSource>(
    tui: &mut Tui<BackendType, EventSource>,
) {
    tui.screen.start_login();
}

pub(crate) fn show_login_message<BackendType: Backend, EventSource>(
    tui: &mut Tui<BackendType, EventSource>,
    message: String,
) {
    tui.screen
        .login_messages
        .push(Message::FailedResponse(message));
}

pub(crate) fn show_login_error<BackendType: Backend, EventSource>(
    tui: &mut Tui<BackendType, EventSource>,
    error: String,
) {
    tui.screen.login_active = false;
    tui.screen
        .login_messages
        .push(Message::ApplicationError(error));
}

pub(crate) fn finish_login<BackendType: Backend, EventSource>(
    tui: &mut Tui<BackendType, EventSource>,
) {
    tui.screen.finish_login();
}

pub(crate) fn prepend_text<BackendType: Backend, EventSource>(
    tui: &mut Tui<BackendType, EventSource>,
    text: &str,
) {
    tui.screen.input.prepend_text(text);
}

pub(crate) enum TerminalInput {
    Key(KeyEvent),
    Paste(String),
    Mouse(MouseEvent),
    Exit,
    Redraw,
}

pub(crate) async fn wait_for_input<BackendType, EventSource>(
    tui: &mut Tui<BackendType, EventSource>,
) -> Result<TerminalInput, ApplicationError>
where
    BackendType: Backend,
    EventSource: Stream<Item = io::Result<Event>> + Unpin,
{
    match tui.events.next().await {
        Some(Ok(Event::Key(key))) if key.kind == KeyEventKind::Press => Ok(TerminalInput::Key(key)),
        Some(Ok(Event::Mouse(mouse))) => Ok(TerminalInput::Mouse(mouse)),
        Some(Ok(Event::Paste(text))) => Ok(TerminalInput::Paste(text)),
        Some(Ok(_)) => Ok(TerminalInput::Redraw),
        Some(Err(error)) => Err(ApplicationError::Terminal(format!(
            "Terminal failed: {error}"
        ))),
        None => Ok(TerminalInput::Exit),
    }
}

#[derive(Clone, Copy)]
pub(crate) enum SubmissionStatus {
    Unavailable,
    Responding,
    Ready,
}

pub(crate) struct InputSettings<'a> {
    pub working_directory: &'a std::path::Path,
    pub state_directory: &'a std::path::Path,
    pub editor: Option<&'a str>,
}

pub(crate) async fn handle_input<BackendType: Backend, EventSource>(
    tui: &mut Tui<BackendType, EventSource>,
    input: TerminalInput,
    messages: &[Message],
    hotkeys: &crate::settings::Hotkeys,
    status: SubmissionStatus,
    settings: &InputSettings<'_>,
) -> Result<Option<crate::application::ApplicationEvent>, ApplicationError>
where
    BackendType::Error: Send + Sync + 'static,
{
    use crate::application::{ApplicationEvent, UxEvent};

    let status = if tui.waiting {
        SubmissionStatus::Responding
    } else {
        status
    };
    match controls::handle_input(&mut tui.screen, input, messages, hotkeys, status) {
        Some(event @ UxEvent::MessageSubmitted(_)) => {
            tui.waiting = true;
            Ok(Some(ApplicationEvent::Ux(event)))
        }
        Some(UxEvent::InputEditRequested) => {
            edit_input(tui, settings.working_directory, settings.editor).await?;
            Ok(None)
        }
        Some(UxEvent::HandoffRequested) => {
            match crate::settings::read_handoff(settings.state_directory) {
                Ok(request) => {
                    let request = request.trim_end();
                    if !request.is_empty() {
                        tui.screen.input.prepend_text(request);
                    }
                }
                Err(error) => tui
                    .screen
                    .show_error(format!("Failed to read handoff request: {error}")),
            }
            Ok(None)
        }
        event => Ok(event.map(ApplicationEvent::Ux)),
    }
}

pub(crate) fn is_selection_dragging<BackendType: Backend, EventSource>(
    tui: &Tui<BackendType, EventSource>,
) -> bool {
    screen::is_selection_dragging(&tui.screen)
}

pub(crate) fn advance_selection_scroll<BackendType: Backend, EventSource>(
    tui: &mut Tui<BackendType, EventSource>,
) {
    screen::advance_selection_scroll(&mut tui.screen);
}
