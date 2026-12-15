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

use std::{fmt::Write, io};

use crossterm::event::{Event, KeyEvent, KeyEventKind, MouseEvent};
use futures_util::{Stream, StreamExt};
use ratatui::backend::Backend;

use crate::{
    application::ApplicationError,
    sessions::{Message, Session},
    settings::{CONFIGURED_HOTKEY_DESCRIPTION, Hotkeys},
};

pub(crate) use clipboard::copy_to_clipboard;

pub fn format_command_line_hotkeys() -> String {
    let mut output = String::from("Hotkeys:\n");
    for (key, command) in Hotkeys::default().get_bindings() {
        writeln!(output, "  {key:<26}  {command}").expect("writing to a string succeeds");
    }
    write!(
        output,
        "  {:<26}  {CONFIGURED_HOTKEY_DESCRIPTION}",
        "Configured hotkey"
    )
    .expect("writing to a string succeeds");
    output
}

#[derive(Clone, Copy)]
pub enum TerminalMode {
    Managed,
    Unmanaged,
}

pub struct Interface<BackendType: Backend, EventSource> {
    terminal: Console<BackendType>,
    events: EventSource,
    screen: Screen,
    clipboard_command: Option<Vec<String>>,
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
    let terminal = Console::start(backend, terminal_mode)?;
    Ok(Interface {
        terminal,
        events,
        screen: Screen::default(),
        clipboard_command,
    })
}

pub(crate) fn restore_terminal<BackendType: Backend, EventSource>(
    interface: &mut Interface<BackendType, EventSource>,
) -> Result<(), ApplicationError>
where
    BackendType::Error: Send + Sync + 'static,
{
    interface.terminal.restore()
}

#[derive(Clone, Copy)]
pub(crate) enum McpStatus {
    Ready,
    Connecting(tokio::time::Instant),
    Failed,
}

pub(crate) fn draw<BackendType: Backend, EventSource>(
    interface: &mut Interface<BackendType, EventSource>,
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
    let screen = &mut interface.screen;
    interface.terminal.draw(|frame| {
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
        let clipboard_command = interface.clipboard_command.clone();
        tokio::spawn(async move {
            copy_to_clipboard(&text, clipboard_command.as_deref()).await;
        });
    }
    Ok(())
}

pub(crate) fn finish_turn<BackendType: Backend, EventSource>(
    interface: &mut Interface<BackendType, EventSource>,
    ready: bool,
    event_sender: &crate::application::ApplicationEventSender,
) {
    if !ready {
        interface.screen.input.restore_queued_message();
        return;
    }
    if let Some(message) = interface.screen.input.take_queued_message() {
        event_sender
            .send(crate::application::ApplicationEvent::UxMessageSubmitted(
                message,
            ))
            .expect("the application event receiver is available");
        interface.screen.scroll_to_bottom();
    }
}

pub(crate) fn restore_queued_input<BackendType: Backend, EventSource>(
    interface: &mut Interface<BackendType, EventSource>,
) {
    interface.screen.input.restore_queued_message();
}

pub(crate) async fn edit_input<BackendType: Backend, EventSource>(
    interface: &mut Interface<BackendType, EventSource>,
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
        interface.screen.show_error("EDITOR is not set".to_owned());
        return Ok(());
    };
    let managed = interface.terminal.is_managed();
    interface.terminal.restore()?;
    let result = input::edit_input(&editor, interface.screen.input.text(), working_directory).await;
    if managed {
        interface.terminal.resume()?;
    }
    match result {
        Ok(text) => interface.screen.input.replace_text(text),
        Err(error) => interface.screen.show_error(error),
    }
    Ok(())
}

pub(crate) fn scroll_to_bottom<BackendType: Backend, EventSource>(
    interface: &mut Interface<BackendType, EventSource>,
) {
    interface.screen.scroll_to_bottom();
}

pub(crate) fn reset_view<BackendType: Backend, EventSource>(
    interface: &mut Interface<BackendType, EventSource>,
    new_session: bool,
) {
    interface.screen.reset_view(new_session);
}

pub(crate) fn start_login<BackendType: Backend, EventSource>(
    interface: &mut Interface<BackendType, EventSource>,
) {
    interface.screen.start_login();
}

pub(crate) fn show_login_message<BackendType: Backend, EventSource>(
    interface: &mut Interface<BackendType, EventSource>,
    message: String,
) {
    interface
        .screen
        .login_messages
        .push(Message::FailedResponse(message));
}

pub(crate) fn show_login_error<BackendType: Backend, EventSource>(
    interface: &mut Interface<BackendType, EventSource>,
    error: String,
) {
    interface.screen.login_active = false;
    interface
        .screen
        .login_messages
        .push(Message::ApplicationError(error));
}

pub(crate) fn finish_login<BackendType: Backend, EventSource>(
    interface: &mut Interface<BackendType, EventSource>,
) {
    interface.screen.finish_login();
}

pub(crate) fn prepend_text<BackendType: Backend, EventSource>(
    interface: &mut Interface<BackendType, EventSource>,
    text: &str,
) {
    interface.screen.input.prepend_text(text);
}

pub(crate) fn show_error<BackendType: Backend, EventSource>(
    interface: &mut Interface<BackendType, EventSource>,
    error: String,
) {
    interface.screen.show_error(error);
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

#[derive(Clone, Copy)]
pub(crate) enum SubmissionStatus {
    Unavailable,
    Responding,
    Ready,
}

pub(crate) fn handle_input<BackendType: Backend, EventSource>(
    interface: &mut Interface<BackendType, EventSource>,
    input: InterfaceInput,
    messages: &[Message],
    hotkeys: &crate::settings::Hotkeys,
    status: SubmissionStatus,
) -> Option<crate::application::ApplicationEvent> {
    controls::handle_input(&mut interface.screen, input, messages, hotkeys, status)
}

pub(crate) fn is_selection_dragging<BackendType: Backend, EventSource>(
    interface: &Interface<BackendType, EventSource>,
) -> bool {
    screen::is_selection_dragging(&interface.screen)
}

pub(crate) fn advance_selection_scroll<BackendType: Backend, EventSource>(
    interface: &mut Interface<BackendType, EventSource>,
) {
    screen::advance_selection_scroll(&mut interface.screen);
}
