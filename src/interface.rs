mod single_prompt;
mod tui;

pub(crate) use single_prompt::run_single_prompt;
pub use tui::TerminalMode;
pub(crate) use tui::{Settings as TuiSettings, run_tui};

use tokio::time::Instant;

use crate::{
    application::ApplicationError,
    sessions::{AbortOutcome, PartialResponse, SessionRecord, Statistics},
    tools::{ToolCall, ToolOutput},
};

pub enum UxEvent {
    MessageSubmitted(String),
    ResponseAbortRequested,
    ExitRequested,
    LoginCancelRequested,
    LoginInputSubmitted(String),
    SessionStartRequested,
    ModelSelected { provider: String, model: String },
    PromptSelected { name: String },
}

#[derive(Clone)]
pub(crate) enum McpStatus {
    Ready,
    Connecting(Instant),
    Failed(ApplicationError),
}

pub(crate) struct DisplayStatus {
    pub prompt_name: String,
    pub session_start: String,
    pub tool_count: usize,
    pub model: String,
    pub statistics: crate::sessions::Statistics,
    pub context_budget: Option<u64>,
    pub turn_started: Option<Instant>,
    pub mcp: McpStatus,
}

pub(crate) struct Display {
    pub messages: Vec<Message>,
    pub status: DisplayStatus,
}

pub(crate) enum Update {
    Status(DisplayStatus),
    Fatal(ApplicationError),
    MessageAdded(Message),
    ResponseDelta(ResponseDelta),
    ResponseFinished(ResponseOutcome),
    SessionStarted {
        messages: Vec<Message>,
        prefill: Option<String>,
    },
    SessionRequestFinished,
    TurnFinished(TurnOutcome),
    LoginMessage(String),
    LoginFinished,
    LoginFailed(String),
}

pub(crate) enum ResponseDelta {
    Text(String),
    Thinking(String),
}

pub(crate) enum ResponseOutcome {
    Completed { calls: Vec<ToolCall> },
    Interrupted { error: Option<String> },
}

pub(crate) enum TurnOutcome {
    Completed {
        response: String,
        statistics: Statistics,
    },
    Failed {
        error: ApplicationError,
        statistics: Statistics,
    },
    Aborted,
}

#[derive(Clone, PartialEq)]
pub(crate) enum Message {
    System(String),
    User(String),
    ModelResponse {
        content: String,
        thinking: String,
        tool_calls: Vec<ToolCall>,
    },
    InterruptedModelResponse {
        content: String,
        thinking: String,
    },
    ToolResult {
        call_id: String,
        result: ToolOutput,
    },
    FailedResponse(String),
    ApplicationError(String),
}

pub(crate) fn build_display_messages(history: &[SessionRecord]) -> Vec<Message> {
    let mut messages = Vec::with_capacity(history.len());
    for record in history {
        match record {
            SessionRecord::SystemMessage { content, .. } => {
                messages.push(Message::System(content.clone()));
            }
            SessionRecord::UserMessage { content, .. } => {
                messages.push(Message::User(content.clone()));
            }
            SessionRecord::Response {
                content,
                thinking,
                tool_calls,
                ..
            } => {
                messages.push(Message::ModelResponse {
                    content: content.clone(),
                    thinking: thinking.clone(),
                    tool_calls: tool_calls.clone(),
                });
            }
            SessionRecord::Retry {
                partial_response,
                error,
                ..
            } => {
                if let Some(partial) = partial_response.as_ref().and_then(display_partial) {
                    messages.push(partial);
                }
                messages.push(Message::ApplicationError(error.clone()));
            }
            SessionRecord::Failure {
                partial_response,
                error,
                ..
            } => {
                if let Some(partial) = partial_response.as_ref().and_then(display_partial) {
                    messages.push(partial);
                }
                if let Some(error) = error {
                    messages.push(Message::ApplicationError(error.clone()));
                }
            }
            SessionRecord::Abort {
                outcome: AbortOutcome::Response { partial_response },
            } => {
                if let Some(partial) = display_partial(partial_response) {
                    messages.push(partial);
                }
                messages.push(Message::ApplicationError("Request was aborted".to_owned()));
            }
            SessionRecord::ToolResult { call_id, result } => {
                messages.push(Message::ToolResult {
                    call_id: call_id.clone(),
                    result: result.clone(),
                });
            }
            SessionRecord::ApplicationError { message } => {
                messages.push(Message::ApplicationError(message.clone()));
            }
        }
    }
    messages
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
