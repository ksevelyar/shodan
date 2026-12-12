use std::{io, time::Duration};

use crossterm::event::Event as TerminalEvent;
use futures_util::Stream;
use ratatui::backend::Backend;
use tokio::sync::mpsc;

use crate::{
    application::{Application, ApplicationError},
    chats,
    interface::{self, Interface},
    sessions::Message,
    tools::{ToolCall, ToolOutput},
};

pub enum Event {
    ContextBudgetReceived {
        generation: u64,
        budget: Option<u64>,
    },
    McpConnected {
        attempt: uuid::Uuid,
        result: Result<crate::mcp::Servers, ApplicationError>,
    },
    McpRecordingFailed(String),
    LoginMessage(String),
    LoginSucceeded,
    LoginFailed(String),
    MessageDelta {
        turn: u64,
        content: String,
    },
    ThinkingDelta {
        turn: u64,
        content: String,
    },
    ToolCallReceived {
        turn: u64,
        call: ToolCall,
    },
    ProviderItemsReceived {
        turn: u64,
        items: Vec<serde_json::Value>,
    },
    ResponseEnded {
        turn: u64,
        prompt_tokens: u64,
        completion_tokens: u64,
        cached_tokens: u64,
        usage_available: bool,
        cost: Option<f64>,
    },
    ToolCompleted {
        turn: u64,
        call_id: String,
        result: Result<ToolOutput, String>,
    },
    ProviderFailed {
        turn: u64,
        error: crate::providers::ProviderError,
    },
    RetryScheduled {
        turn: u64,
        explanation: String,
        delay: Duration,
        retry_number: usize,
        retry_limit: usize,
        cost: Option<f64>,
    },
    RetryExhausted {
        turn: u64,
        explanation: String,
        retries: usize,
        cost: Option<f64>,
    },
    RequestFailed {
        turn: u64,
        error: ApplicationError,
    },
}

pub type Events = mpsc::UnboundedReceiver<Event>;
pub(crate) type EventSender = mpsc::UnboundedSender<Event>;

pub(crate) async fn run_single_prompt_loop(
    application: &mut Application,
    background_events: &mut Events,
) -> Result<String, ApplicationError> {
    while application.response_started.is_some() {
        let request = application
            .active_request
            .as_mut()
            .expect("an active response has an active request");
        let request_identifier = request.id();
        if let Err(error) = request.await {
            if error.is_panic() {
                std::panic::resume_unwind(error.into_panic());
            }
            panic!("active request was cancelled unexpectedly: {error}");
        }
        while let Ok(event) = background_events.try_recv() {
            crate::application::apply_event(application, event)?;
            if application
                .active_request
                .as_ref()
                .is_none_or(|request| request.id() != request_identifier)
            {
                break;
            }
        }
        if application.response_started.is_some()
            && application
                .active_request
                .as_ref()
                .is_none_or(|request| request.id() == request_identifier)
        {
            panic!("request ended without completing its work");
        }
    }
    match application.session.messages.last() {
        Some(Message::ModelResponse { content, .. }) => Ok(content.clone()),
        _ => panic!("completed conversation has a final model response"),
    }
}

pub(crate) async fn run_interactive_loop<BackendType, EventSource>(
    application: &mut Application,
    interface: &mut Interface<BackendType, EventSource>,
    events: &mut Events,
) -> Result<(), ApplicationError>
where
    BackendType: Backend,
    BackendType::Error: Send + Sync + 'static,
    EventSource: Stream<Item = io::Result<TerminalEvent>> + Unpin,
{
    loop {
        interface::draw(
            interface,
            &application.session,
            &application.providers,
            application
                .get_mcp_servers()
                .map_or(0, crate::mcp::Servers::count_tools),
            application.response_started,
            application.get_mcp_status(),
            &application.hotkeys,
        )?;
        tokio::select! {
            input = interface::wait_for_input(interface) => {
                let action = interface::handle_input(interface, input?, &application.session.messages, &application.hotkeys, matches!(application.mode, crate::settings::Mode::Interactive));
                if crate::application::handle_action(application, interface, action).await? {
                    return Ok(());
                }
            }
            event = events.recv() => {
                let event = event.expect("the application holds an event sender");
                let login_succeeded = matches!(event, Event::LoginSucceeded);
                let response_failed = matches!(event, Event::ProviderFailed { .. } | Event::RetryExhausted { .. } | Event::RequestFailed { .. });
                let response_was_active = application.response_started.is_some();
                crate::application::apply_event(application, event)?;
                if response_was_active && application.response_started.is_none() {
                    if response_failed || application.get_mcp_servers().is_none() {
                        interface::restore_queued_input(interface);
                    } else if let Some(message) = interface::take_queued_input(interface) {
                        chats::send_message(application, message)?;
                        interface::scroll_to_bottom(interface);
                    }
                }
                if login_succeeded {
                    interface::finish_login(interface);
                    crate::application::connect_mcp_servers(application);
                }
            }
            () = tokio::time::sleep(Duration::from_millis(80)), if application.response_started.is_some() || matches!(application.get_mcp_status(), interface::McpStatus::Connecting(_)) || interface::is_selection_dragging(interface) => {
                interface::advance_selection_scroll(interface);
            }
        }
    }
}
