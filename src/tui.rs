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
    application::{ApplicationError, DisplayStatus, McpStatus, Update},
    clipboard::copy_to_clipboard,
    sessions::{AbortOutcome, Message, PartialResponse, SessionRecord},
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

pub(crate) struct Display {
    pub messages: Vec<Message>,
    retry_start: usize,
    has_retry_partials: bool,
    pub status: DisplayStatus,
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

pub(crate) fn finish_turn<BackendType: Backend, EventSource>(
    tui: &mut Tui<BackendType, EventSource>,
    ready: bool,
) -> Option<crate::application::UxEvent> {
    tui.waiting = false;
    if !ready {
        tui.screen.input.restore_queued_message();
        return None;
    }
    let message = tui.screen.input.take_queued_message()?;
    tui.waiting = true;
    tui.screen.scroll_to_bottom();
    Some(crate::application::UxEvent::MessageSubmitted(message))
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
) -> Result<Option<crate::application::UxEvent>, ApplicationError>
where
    BackendType::Error: Send + Sync + 'static,
{
    use crate::application::UxEvent;

    let status = if tui.waiting {
        SubmissionStatus::Responding
    } else {
        status
    };
    match controls::handle_input(&mut tui.screen, input, messages, hotkeys, status) {
        Some(controls::InputAction::Ux(event @ UxEvent::MessageSubmitted(_))) => {
            tui.waiting = true;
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
        Some(controls::InputAction::Ux(event)) => Ok(Some(event)),
        None => Ok(None),
    }
}

fn build_display_messages(history: &[SessionRecord]) -> Vec<Message> {
    let mut messages: Vec<Option<Message>> = Vec::with_capacity(history.len());
    let mut retry_partials = Vec::new();
    for record in history {
        match record {
            SessionRecord::SystemMessage { content, .. } => {
                messages.push(Some(Message::System(content.clone())));
            }
            SessionRecord::UserMessage {
                content,
                provider,
                model,
            } => {
                retry_partials.clear();
                messages.push(Some(Message::User {
                    content: content.clone(),
                    provider: provider.clone(),
                    model: model.clone(),
                }));
            }
            SessionRecord::Response {
                content,
                thinking,
                tool_calls,
                ..
            } => {
                for index in retry_partials.drain(..) {
                    messages[index] = None;
                }
                messages.push(Some(Message::ModelResponse {
                    content: content.clone(),
                    thinking: thinking.clone(),
                    tool_calls: tool_calls.clone(),
                    provider_output: Vec::new(),
                }));
            }
            SessionRecord::Retry {
                partial_response,
                error,
                ..
            } => {
                if let Some(partial) = partial_response.as_ref().and_then(display_partial) {
                    retry_partials.push(messages.len());
                    messages.push(Some(partial));
                }
                messages.push(Some(Message::ApplicationError(error.clone())));
            }
            SessionRecord::Failure {
                partial_response,
                error,
                ..
            } => {
                retry_partials.clear();
                if let Some(partial) = partial_response.as_ref().and_then(display_partial) {
                    messages.push(Some(partial));
                }
                if let Some(error) = error {
                    messages.push(Some(Message::ApplicationError(error.clone())));
                }
            }
            SessionRecord::Abort {
                outcome: AbortOutcome::Response { partial_response },
            } => {
                retry_partials.clear();
                if let Some(partial) = display_partial(partial_response) {
                    messages.push(Some(partial));
                }
                messages.push(Some(Message::ApplicationError(
                    "Request was aborted".to_owned(),
                )));
            }
            SessionRecord::ToolResult { call_id, result } => {
                retry_partials.clear();
                messages.push(Some(Message::ToolResult {
                    call_id: call_id.clone(),
                    result: result.clone(),
                }));
            }
            SessionRecord::ApplicationError { message } => {
                messages.push(Some(Message::ApplicationError(message.clone())));
            }
        }
    }
    messages.into_iter().flatten().collect()
}

fn display_partial(partial: &PartialResponse) -> Option<Message> {
    if partial.content.is_empty() && partial.thinking.is_empty() {
        return None;
    }
    Some(Message::InterruptedModelResponse {
        content: partial.content.clone(),
        thinking: partial.thinking.clone(),
    })
}

fn finish_partial_response(display: &mut Display) -> bool {
    if display.retry_start >= display.messages.len() {
        return false;
    }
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
            return true;
        }
    }
    false
}

fn apply_update<BackendType: Backend, EventSource>(
    tui: &mut Tui<BackendType, EventSource>,
    display: &mut Display,
    update: Update,
) -> Option<crate::application::UxEvent> {
    match update {
        Update::Status(status) => display.status = status,
        Update::MessageAdded(message) => {
            let starts_request =
                matches!(message, Message::User { .. } | Message::ToolResult { .. });
            display.messages.push(message);
            if starts_request {
                display.retry_start = display.messages.len();
                display.has_retry_partials = false;
            }
        }
        Update::ResponseStarted => display.messages.push(Message::ModelResponse {
            content: String::new(),
            thinking: String::new(),
            tool_calls: Vec::new(),
            provider_output: Vec::new(),
        }),
        Update::TextAdded(text) => {
            if let Some(Message::ModelResponse { content, .. }) = display.messages.last_mut() {
                content.push_str(&text);
            }
        }
        Update::ThinkingAdded(text) => {
            if let Some(Message::ModelResponse { thinking, .. }) = display.messages.last_mut() {
                thinking.push_str(&text);
            }
        }
        Update::ResponseCompleted { calls } => {
            if let Some(Message::ModelResponse { tool_calls, .. }) = display.messages.last_mut() {
                *tool_calls = calls;
            }
            if display.has_retry_partials {
                let mut index = 0;
                display.messages.retain(|message| {
                    let keep = index < display.retry_start
                        || !matches!(message, Message::InterruptedModelResponse { .. });
                    index += 1;
                    keep
                });
                display.has_retry_partials = false;
            }
            display.retry_start = display.messages.len();
        }
        Update::Retry(error) => {
            display.has_retry_partials |= finish_partial_response(display);
            display.messages.push(Message::ApplicationError(error));
        }
        Update::ResponseFailed(error) => {
            finish_partial_response(display);
            if let Some(error) = error {
                display.messages.push(Message::ApplicationError(error));
            }
            display.retry_start = display.messages.len();
            display.has_retry_partials = false;
        }
        Update::ResponseAborted => {
            finish_partial_response(display);
            display
                .messages
                .push(Message::ApplicationError("Request was aborted".to_owned()));
            display.retry_start = display.messages.len();
            display.has_retry_partials = false;
        }
        Update::SessionStarted { message, prefill } => {
            display.messages.clear();
            display.messages.push(message);
            display.retry_start = display.messages.len();
            display.has_retry_partials = false;
            tui.screen.reset_view();
            if let Some(text) = prefill {
                tui.screen.input.prepend_text(&text);
            }
        }
        Update::TurnCompleted => {
            return finish_turn(tui, matches!(display.status.mcp, McpStatus::Ready));
        }
        Update::TurnStopped => restore_queued_input(tui),
        Update::SubmissionRejected(message) => {
            restore_queued_input(tui);
            tui.screen.input.prepend_text(&message);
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
    None
}

pub(crate) struct Settings {
    pub hotkeys: crate::settings::Hotkeys,
    pub working_directory: std::path::PathBuf,
    pub state_directory: std::path::PathBuf,
    pub editor: Option<String>,
}

async fn run_interface<BackendType, EventSource>(
    mut tui: Tui<BackendType, EventSource>,
    mut display: Display,
    settings: Settings,
    application_events: crate::application::ApplicationEventSender,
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
    } = settings;
    let result = loop {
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
                let Some(update) = update else { break Ok(()); };
                if let Some(event) = apply_update(&mut tui, &mut display, update) {
                    let _ = application_events.send(crate::application::ApplicationEvent::Ux(event));
                }
                while let Ok(update) = updates.try_recv() {
                    if let Some(event) = apply_update(&mut tui, &mut display, update) {
                        let _ = application_events.send(crate::application::ApplicationEvent::Ux(event));
                    }
                }
            }
            input = wait_for_input(&mut tui) => {
                let input = match input { Ok(input) => input, Err(error) => break Err(error) };
                let status = if !matches!(display.status.mcp, McpStatus::Ready) {
                    SubmissionStatus::Unavailable
                } else if display.status.response_started.is_some() {
                    SubmissionStatus::Responding
                } else {
                    SubmissionStatus::Ready
                };
                let settings = InputSettings { working_directory: &working_directory, state_directory: &state_directory, editor: editor.as_deref() };
                match handle_input(&mut tui, input, &display.messages, &hotkeys, status, &settings).await {
                    Ok(Some(event)) => {
                        let exiting = matches!(event, crate::application::UxEvent::ExitRequested);
                        if application_events.send(crate::application::ApplicationEvent::Ux(event)).is_err() || exiting {
                            break Ok(());
                        }
                    }
                    Ok(None) => {}
                    Err(error) => break Err(error),
                }
            }
            () = tokio::time::sleep(std::time::Duration::from_millis(80)), if display.status.response_started.is_some() || matches!(display.status.mcp, McpStatus::Connecting(_)) || screen::is_selection_dragging(&tui.screen) => {
                screen::advance_selection_scroll(&mut tui.screen);
            }
        }
    };
    let restoration = tui.terminal.restore();
    result.and(restoration)
}

pub(crate) async fn run_interactive<BackendType, EventSource>(
    mut application: crate::application::Application,
    mut application_events: crate::application::ApplicationEvents,
    create_terminal_resources: impl FnOnce() -> (BackendType, EventSource, TerminalMode),
    login: bool,
) -> Result<(), ApplicationError>
where
    BackendType: Backend + Send + 'static,
    BackendType::Error: Send + Sync + 'static,
    EventSource: Stream<Item = io::Result<crossterm::event::Event>> + Unpin + Send + 'static,
{
    let (backend, events, terminal_mode) = create_terminal_resources();
    let mut tui = build_tui(
        backend,
        events,
        terminal_mode,
        application.clipboard_command.clone(),
    )?;
    tui.screen.models = application
        .models
        .iter()
        .map(|(model, _)| model.clone())
        .collect();
    tui.screen.selected_model = Some(application.session.selection.clone());
    if application.resumed_session {
        tui.screen.scroll_to_bottom();
    }
    if login {
        tui.screen.start_login();
        crate::application::start_login(&mut application)?;
    }
    let display = Display {
        messages: build_display_messages(&application.session.history),
        status: application.get_display_status(),
        retry_start: 0,
        has_retry_partials: false,
    };
    let (update_sender, updates) = tokio::sync::mpsc::unbounded_channel();
    let ui = run_interface(
        tui,
        display,
        Settings {
            hotkeys: application.hotkeys.clone(),
            working_directory: application.working_directory.clone(),
            state_directory: application.state_directory.clone(),
            editor: application.editor.clone(),
        },
        application.event_sender.clone(),
        updates,
    );
    let mut tasks = tokio::task::JoinSet::new();
    tasks.spawn(async move {
        let result = crate::application::run_interactive_application(
            &mut application,
            &mut application_events,
            update_sender,
        )
        .await;
        crate::application::stop_interactive(&mut application);
        result
    });
    tokio::select! {
        result = tasks.join_next() => match result.expect("the application task is running") {
            Ok(result) => result,
            Err(error) if error.is_panic() => std::panic::resume_unwind(error.into_panic()),
            Err(error) => Err(ApplicationError::Output(format!("Application task failed: {error}"))),
        },
        result = ui => result,
    }
}
