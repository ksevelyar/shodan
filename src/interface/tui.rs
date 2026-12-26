mod ansi;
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
    application::{ApplicationError, ApplicationEvent, ApplicationEventSender},
    clipboard::copy_to_clipboard,
    interface::{Display, McpStatus, Message, ResponseDelta, ResponseOutcome, TurnOutcome, Update},
};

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
    turn: TurnState,
    pending_session_requests: usize,
}

enum TurnState {
    Idle,
    Responding,
    ReadyForNextTurn,
    Stopped,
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
        turn: TurnState::Idle,
        pending_session_requests: 0,
    })
}

pub(crate) fn draw<BackendType: Backend, EventSource>(
    tui: &mut Tui<BackendType, EventSource>,
    display: &Display,
    hotkeys: &crate::settings::Hotkeys,
) -> Result<(), ApplicationError>
where
    BackendType::Error: Send + Sync + 'static,
{
    let screen = &mut tui.screen;
    tui.terminal.draw(|frame| {
        screen::draw_screen(frame, screen, display, hotkeys);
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

fn push_user_message(display: &mut Display, content: &str) {
    display.messages.push(Message::User(content.to_owned()));
}

fn submit_queued_message<BackendType: Backend, EventSource>(
    tui: &mut Tui<BackendType, EventSource>,
    display: &mut Display,
) -> Option<crate::interface::UxEvent> {
    tui.turn = TurnState::Idle;
    let message = tui.screen.input.take_queued_message()?;
    push_user_message(display, &message);
    tui.turn = TurnState::Responding;
    tui.screen.scroll_to_bottom();
    Some(crate::interface::UxEvent::MessageSubmitted(message))
}

fn restore_queued_input<BackendType: Backend, EventSource>(
    tui: &mut Tui<BackendType, EventSource>,
) {
    tui.turn = TurnState::Idle;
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
    display: &mut Display,
    hotkeys: &crate::settings::Hotkeys,
    status: SubmissionStatus,
    settings: &InputSettings<'_>,
) -> Result<Option<crate::interface::UxEvent>, ApplicationError>
where
    BackendType::Error: Send + Sync + 'static,
{
    use crate::interface::UxEvent;

    match controls::handle_input(&mut tui.screen, input, &display.messages, hotkeys, status) {
        Some(controls::InputAction::Ux(UxEvent::MessageSubmitted(message))) => {
            push_user_message(display, &message);
            tui.turn = TurnState::Responding;
            Ok(Some(UxEvent::MessageSubmitted(message)))
        }
        Some(controls::InputAction::Ux(event)) => {
            if matches!(
                event,
                UxEvent::SessionStartRequested | UxEvent::PromptSelected { .. }
            ) {
                tui.pending_session_requests += 1;
            }
            Ok(Some(event))
        }
        Some(controls::InputAction::Edit) => {
            edit_input(tui, settings.working_directory, settings.editor).await?;
            Ok(None)
        }
        Some(controls::InputAction::Handoff) => {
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
        None => Ok(None),
    }
}

fn finish_partial_response(display: &mut Display) {
    if let Some(Message::ModelResponse { .. }) = display.messages.last() {
        let Some(Message::ModelResponse {
            content, thinking, ..
        }) = display.messages.pop()
        else {
            unreachable!("the active response is a model message")
        };
        let thinking = thinking.trim_end_matches('\n').to_owned();
        if !content.is_empty() || !thinking.is_empty() {
            display
                .messages
                .push(Message::InterruptedModelResponse { content, thinking });
        }
    }
}

fn apply_update<BackendType: Backend, EventSource>(
    tui: &mut Tui<BackendType, EventSource>,
    display: &mut Display,
    update: Update,
) -> Result<Option<crate::interface::UxEvent>, ApplicationError> {
    match update {
        Update::Status(status) => {
            display.status = status;
        }
        Update::Fatal(error) => return Err(error),
        Update::MessageAdded(message) => display.messages.push(message),
        Update::ResponseDelta(ResponseDelta::Text(text)) => {
            if let Some(Message::ModelResponse { content, .. }) = display.messages.last_mut() {
                content.push_str(&text);
            }
        }
        Update::ResponseDelta(ResponseDelta::Thinking(text)) => {
            if let Some(Message::ModelResponse { thinking, .. }) = display.messages.last_mut() {
                thinking.push_str(&text);
            }
        }
        Update::ResponseFinished(ResponseOutcome::Completed { calls }) => {
            if let Some(Message::ModelResponse { tool_calls, .. }) = display.messages.last_mut() {
                *tool_calls = calls;
            }
        }
        Update::ResponseFinished(ResponseOutcome::Interrupted { error }) => {
            finish_partial_response(display);
            if let Some(error) = error {
                display.messages.push(Message::ApplicationError(error));
            }
        }
        Update::SessionStarted { messages, prefill } => {
            tui.screen.input.take_queued_message();
            tui.turn = TurnState::Idle;
            display.messages = messages;
            tui.screen.reset_view();
            if let Some(text) = prefill {
                tui.screen.input.prepend_text(&text);
            }
        }
        Update::SessionRequestFinished => {
            tui.pending_session_requests = tui
                .pending_session_requests
                .checked_sub(1)
                .expect("a session request is awaiting acknowledgement");
        }
        Update::TurnFinished(TurnOutcome::Completed { .. }) => {
            tui.turn = TurnState::ReadyForNextTurn;
        }
        Update::TurnFinished(TurnOutcome::Failed { .. } | TurnOutcome::Aborted) => {
            tui.turn = TurnState::Stopped;
        }
        Update::LoginMessage(message) => tui
            .screen
            .login_messages
            .push(Message::FailedResponse(message)),
        Update::LoginFinished => tui.screen.finish_login(),
        Update::LoginFailed(error) => {
            tui.screen.login_active = false;
            tui.screen
                .login_messages
                .push(Message::ApplicationError(error));
        }
    }
    if tui.pending_session_requests > 0 {
        return Ok(None);
    }
    Ok(match (&tui.turn, &display.status.mcp) {
        (TurnState::ReadyForNextTurn, McpStatus::Ready) => submit_queued_message(tui, display),
        (TurnState::ReadyForNextTurn, McpStatus::Failed(_)) | (TurnState::Stopped, _) => {
            restore_queued_input(tui);
            None
        }
        _ => None,
    })
}

pub(crate) struct Settings {
    pub hotkeys: crate::settings::Hotkeys,
    pub working_directory: std::path::PathBuf,
    pub state_directory: std::path::PathBuf,
    pub editor: Option<String>,
    pub clipboard_command: Option<Vec<String>>,
    pub resumed_session: bool,
    pub login: bool,
}

async fn run_interface<BackendType, EventSource>(
    mut tui: Tui<BackendType, EventSource>,
    mut display: Display,
    settings: Settings,
    events: ApplicationEventSender,
    mut updates: tokio::sync::mpsc::UnboundedReceiver<Update>,
) -> Result<(), ApplicationError>
where
    BackendType: Backend + Send + 'static,
    BackendType::Error: Send + Sync + 'static,
    EventSource: Stream<Item = io::Result<Event>> + Unpin + Send + 'static,
{
    let Settings {
        mut hotkeys,
        working_directory,
        state_directory,
        editor,
        ..
    } = settings;
    let result = 'interface: loop {
        let job = tokio::task::spawn_blocking(move || {
            let result = draw(&mut tui, &display, &hotkeys);
            (tui, display, hotkeys, result)
        })
        .await
        .map_err(|error| ApplicationError::Terminal(format!("Terminal draw failed: {error}")))?;
        (tui, display, hotkeys, _) = job;
        if let Err(error) = job.3 {
            break Err(error);
        }
        tokio::select! {
            biased;
            update = updates.recv() => {
                let Some(mut update) = update else { break Ok(()); };
                loop {
                    match apply_update(&mut tui, &mut display, update) {
                        Ok(Some(event)) => { let _ = events.send(ApplicationEvent::Ux(event)); }
                        Ok(None) => {}
                        Err(error) => break 'interface Err(error),
                    }
                    match updates.try_recv() {
                        Ok(next) => update = next,
                        Err(_) => break,
                    }
                }
            }
            input = wait_for_input(&mut tui) => {
                let input = match input { Ok(input) => input, Err(error) => break Err(error) };
                let status = if tui.pending_session_requests > 0 {
                    SubmissionStatus::Unavailable
                } else {
                    match (&tui.turn, &display.status.mcp) {
                        (TurnState::Responding, _) => SubmissionStatus::Responding,
                        (TurnState::Idle, McpStatus::Ready) => SubmissionStatus::Ready,
                        _ => SubmissionStatus::Unavailable,
                    }
                };
                let settings = InputSettings { working_directory: &working_directory, state_directory: &state_directory, editor: editor.as_deref() };
                match handle_input(&mut tui, input, &mut display, &hotkeys, status, &settings).await {
                    Ok(Some(event)) => {
                        let exiting = matches!(event, crate::interface::UxEvent::ExitRequested);
                        if events.send(ApplicationEvent::Ux(event)).is_err() || exiting {
                            break Ok(());
                        }
                    }
                    Ok(None) => {}
                    Err(error) => break Err(error),
                }
            }
            () = tokio::time::sleep(std::time::Duration::from_millis(80)), if display.status.turn_started.is_some() || matches!(&display.status.mcp, McpStatus::Connecting(_)) || screen::is_selection_dragging(&tui.screen) => {
                screen::advance_selection_scroll(&mut tui.screen);
            }
        }
    };
    let restoration = tui.terminal.restore();
    result.and(restoration)
}

pub(crate) async fn run_tui<BackendType, EventSource>(
    create_terminal_resources: impl FnOnce() -> (BackendType, EventSource, TerminalMode),
    display: Display,
    settings: Settings,
    events: ApplicationEventSender,
    updates: tokio::sync::mpsc::UnboundedReceiver<Update>,
) -> Result<(), ApplicationError>
where
    BackendType: Backend + Send + 'static,
    BackendType::Error: Send + Sync + 'static,
    EventSource: Stream<Item = io::Result<crossterm::event::Event>> + Unpin + Send + 'static,
{
    let (backend, terminal_events, terminal_mode) = create_terminal_resources();
    let mut tui = build_tui(
        backend,
        terminal_events,
        terminal_mode,
        settings.clipboard_command.clone(),
    )?;
    if settings.resumed_session {
        tui.screen.scroll_to_bottom();
    }
    if settings.login {
        tui.screen.start_login();
    }
    run_interface(tui, display, settings, events, updates).await
}
