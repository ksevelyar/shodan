use std::collections::VecDeque;

use tokio::time::Instant;

use crate::{
    application::{Application, ApplicationError},
    events::Event,
    providers,
    sessions::Message,
    settings::Mode,
    tools,
};

fn append_model_message(application: &mut Application) {
    application.session.messages.push(Message::Model {
        content: String::new(),
        thinking: String::new(),
        tool_calls: Vec::new(),
        provider_items: Vec::new(),
        aborted: false,
    });
}

pub(crate) fn send_message(
    application: &mut Application,
    content: String,
) -> Result<(), ApplicationError> {
    application.session.turn = application.session.turn.wrapping_add(1);
    application.session.messages.push(Message::User(content));
    application.session.save(true)?;
    application.session.request_start = application.session.messages.len();
    let messages = application.session.messages.clone();
    append_model_message(application);
    application.response_started = Some(Instant::now());
    start_response(application, messages);
    Ok(())
}

fn remove_unfinished_tool_calls(application: &mut Application) {
    let messages = &mut application.session.messages;
    let Some(model_position) = messages[..application.session.request_start]
        .iter()
        .rposition(|message| matches!(message, Message::Model { tool_calls, .. } if !tool_calls.is_empty()))
    else {
        return;
    };
    let completed_calls: Vec<_> = messages[model_position + 1..]
        .iter()
        .filter_map(|message| match message {
            Message::ToolResult { call_id, .. } => Some(call_id.clone()),
            _ => None,
        })
        .collect();
    if let Message::Model {
        tool_calls,
        provider_items,
        ..
    } = &mut messages[model_position]
    {
        tool_calls.retain(|call| completed_calls.contains(&call.id));
        provider_items.retain(|item| {
            item["type"] != "function_call"
                || item["call_id"]
                    .as_str()
                    .is_some_and(|identifier| completed_calls.iter().any(|call| call == identifier))
        });
    }
}

fn take_partial_response(application: &mut Application) -> (String, String) {
    remove_unfinished_tool_calls(application);
    let mut partial_thinking = String::new();
    let mut partial_response = String::new();
    for message in application
        .session
        .messages
        .drain(application.session.request_start..)
    {
        if let Message::Model {
            thinking, content, ..
        } = message
        {
            if !thinking.is_empty() {
                partial_thinking.push_str(&thinking);
                partial_thinking.push('\n');
            }
            partial_response.push_str(&content);
        }
    }
    (partial_thinking, partial_response)
}

fn mark_response_aborted(application: &mut Application) {
    let (partial_thinking, partial_response) = take_partial_response(application);
    application.session.messages.push(Message::Model {
        content: partial_response,
        thinking: partial_thinking.trim_end_matches('\n').to_owned(),
        tool_calls: Vec::new(),
        provider_items: Vec::new(),
        aborted: true,
    });
}

fn start_response(application: &mut Application, messages: Vec<Message>) {
    let mut provider = application.session.provider.clone();
    application
        .session
        .get_identifier()
        .clone_into(&mut provider.connection.session_identifier);
    let mut available_tools = tools::describe_tools(&application.session.get_prompt().tools);
    available_tools.extend(application.mcp_servers.describe_tools());
    provider.connection.tools = available_tools;
    let selected_model = application.session.get_selected_model();
    let model = selected_model.name.clone();
    let thinking_level = selected_model.thinking_level;
    let event_sender = application.event_sender.clone();
    let turn = application.session.turn;
    application.active_request = Some(tokio::spawn(async move {
        providers::stream_response(
            &provider,
            &model,
            thinking_level,
            &messages,
            turn,
            &event_sender,
        )
        .await;
    }));
}

pub(crate) fn abort_response(application: &mut Application) -> Result<(), ApplicationError> {
    let Some(request) = application.active_request.take() else {
        return Ok(());
    };
    request.abort();
    application.session.turn = application.session.turn.wrapping_add(1);
    application.pending_tool_calls.clear();
    application.response_started = None;
    mark_response_aborted(application);
    application.session.save(false)
}

fn start_next_tool(application: &mut Application) {
    let Some(call) = application.pending_tool_calls.pop_front() else {
        let messages = application.session.messages.clone();
        append_model_message(application);
        start_response(application, messages);
        return;
    };
    let turn = application.session.turn;
    let event_sender = application.event_sender.clone();
    let allowed = application.session.get_prompt().tools.contains(&call.name);
    let selected_tool = application.mcp_servers.select_tool(&call.name);
    application.active_request = Some(tokio::spawn(async move {
        let result = if let Some(tool) = selected_tool {
            match tool.call(&call.arguments).await {
                Ok(result) => result,
                Err(error) => {
                    let _ = event_sender.send(Event::RequestFailed { turn, error });
                    return;
                }
            }
        } else if allowed {
            tools::execute(&call.name, &call.arguments).await
        } else {
            Err("Error: tool unavailable for selected system prompt".to_owned())
        };
        let _ = event_sender.send(Event::ToolCompleted {
            turn,
            call_id: call.id,
            result,
        });
    }));
}

fn finish_login(application: &mut Application) {
    application.active_request = None;
    application.pending_authorization = None;
    application.session.clear_messages();
    application.mode = crate::settings::Mode::Interactive;
}

fn save_provider_items(application: &mut Application, items: Vec<serde_json::Value>) {
    if let Some(Message::Model { provider_items, .. }) = application.session.messages.last_mut() {
        *provider_items = items;
    }
}

fn handle_failed_request(
    application: &mut Application,
    error: ApplicationError,
) -> Result<(), ApplicationError> {
    application.active_request = None;
    application.response_started = None;
    let (partial_thinking, partial_response) = take_partial_response(application);
    application
        .session
        .messages
        .push(Message::FailedResponse(format!(
            "{partial_thinking}{partial_response}"
        )));
    if matches!(error, ApplicationError::Recording(_))
        || matches!(application.mode, Mode::SinglePrompt(_))
    {
        return Err(error);
    }
    application
        .session
        .messages
        .push(Message::ApplicationError(format!(
            "Request failed: {error}"
        )));
    application.session.save(false)
}

pub(crate) fn apply_event(
    application: &mut Application,
    event: Event,
) -> Result<(), ApplicationError> {
    match event {
        Event::McpRecordingFailed(message) => return Err(ApplicationError::Recording(message)),
        Event::LoginMessage(message) => application
            .session
            .messages
            .push(Message::FailedResponse(message)),
        Event::LoginSucceeded => finish_login(application),
        Event::LoginFailed(error) => {
            application.active_request = None;
            application.pending_authorization = None;
            application
                .session
                .messages
                .push(Message::ApplicationError(error));
        }
        Event::MessageDelta { turn, content }
            if turn == application.session.turn && application.response_started.is_some() =>
        {
            let Some(Message::Model {
                content: message, ..
            }) = application.session.messages.last_mut()
            else {
                return Ok(());
            };
            message.push_str(&content);
        }
        Event::ThinkingDelta { turn, content }
            if turn == application.session.turn && application.response_started.is_some() =>
        {
            let Some(Message::Model { thinking, .. }) = application.session.messages.last_mut()
            else {
                return Ok(());
            };
            thinking.push_str(&content);
        }
        Event::ToolCallReceived { turn, call }
            if turn == application.session.turn && application.response_started.is_some() =>
        {
            let Some(Message::Model { tool_calls, .. }) = application.session.messages.last_mut()
            else {
                return Ok(());
            };
            tool_calls.push(call);
        }
        Event::ProviderItemsReceived { turn, items }
            if turn == application.session.turn && application.response_started.is_some() =>
        {
            save_provider_items(application, items);
        }
        Event::ResponseEnded {
            turn,
            prompt_tokens,
            completion_tokens,
            cached_tokens,
        } if turn == application.session.turn && application.response_started.is_some() => {
            application.active_request = None;
            application.session.statistics.prompt_tokens += prompt_tokens;
            application.session.statistics.cached_tokens += cached_tokens;
            application.session.statistics.completion_tokens += completion_tokens;
            let Some(Message::Model { tool_calls, .. }) = application.session.messages.last()
            else {
                application.session.save(false)?;
                return Ok(());
            };
            if tool_calls.is_empty() {
                application.session.statistics.response_time = application
                    .response_started
                    .take()
                    .map(|started| started.elapsed());
                application.session.save(false)?;
            } else {
                application.pending_tool_calls = VecDeque::from(tool_calls.clone());
                application.session.request_start = application.session.messages.len();
                application.session.save(false)?;
                start_next_tool(application);
            }
        }
        Event::ToolCompleted {
            turn,
            call_id,
            result,
        } if turn == application.session.turn && application.response_started.is_some() => {
            application.active_request = None;
            application.session.messages.push(Message::ToolResult {
                call_id,
                result: result.map(Into::into),
            });
            application.session.request_start = application.session.messages.len();
            application.session.save(false)?;
            start_next_tool(application);
        }
        Event::RequestFailed { turn, error }
            if turn == application.session.turn && application.response_started.is_some() =>
        {
            handle_failed_request(application, error)?;
        }
        _ => {}
    }
    crate::application::apply_pending_model_selection(application)
}
