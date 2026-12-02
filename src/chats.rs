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

pub(crate) fn send_message(
    application: &mut Application,
    content: String,
) -> Result<(), ApplicationError> {
    let messages = application.session.prepare_user_request(content)?;
    application.response_started = Some(Instant::now());
    start_response(application, messages);
    Ok(())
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
    let retry_delays = application.retry_delays.clone();
    application.active_request = Some(tokio::spawn(async move {
        providers::stream_response(
            &provider,
            &model,
            thinking_level,
            &messages,
            turn,
            &event_sender,
            &retry_delays,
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
    application.session.mark_response_aborted();
    application.session.save(false)
}

fn start_next_tool(application: &mut Application) {
    let Some(call) = application.pending_tool_calls.pop_front() else {
        let messages = application.session.prepare_model_request();
        start_response(application, messages);
        return;
    };
    let turn = application.session.turn;
    let event_sender = application.event_sender.clone();
    let allowed = application.session.get_prompt().tools.contains(&call.name);
    let selected_tool = application.mcp_servers.select_tool(&call.name);
    let tools = application.tools.clone();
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
            tools.execute(&call.name, &call.arguments).await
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

fn fail_login(application: &mut Application, error: String) {
    application.active_request = None;
    application.pending_authorization = None;
    application
        .session
        .messages
        .push(Message::ApplicationError(error));
}

fn handle_failed_request(
    application: &mut Application,
    error: ApplicationError,
) -> Result<(), ApplicationError> {
    application.active_request = None;
    application.response_started = None;
    application.session.mark_response_failed();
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

fn complete_tool(
    application: &mut Application,
    call_id: String,
    result: Result<tools::ToolOutput, String>,
) -> Result<(), ApplicationError> {
    application.active_request = None;
    application.session.record_tool_result(call_id, result)?;
    start_next_tool(application);
    Ok(())
}

fn handle_provider_failure(
    application: &mut Application,
    error: providers::ProviderError,
) -> Result<(), ApplicationError> {
    let error = match error {
        providers::ProviderError::RecoverableRequest(message)
        | providers::ProviderError::NonRecoverableRequest(message) => {
            ApplicationError::Provider(message)
        }
        providers::ProviderError::Recording(message) => ApplicationError::Recording(message),
    };
    handle_failed_request(application, error)
}

fn handle_exhausted_retries(
    application: &mut Application,
    explanation: &str,
    retries: usize,
) -> Result<(), ApplicationError> {
    application.active_request = None;
    application.response_started = None;
    let message = application
        .session
        .finish_exhausted_request(explanation, retries)?;
    if matches!(application.mode, Mode::SinglePrompt(_)) {
        return Err(ApplicationError::Provider(message));
    }
    Ok(())
}

fn finish_response(
    application: &mut Application,
    prompt_tokens: u64,
    completion_tokens: u64,
    cached_tokens: u64,
    usage_available: bool,
) -> Result<(), ApplicationError> {
    application.active_request = None;
    crate::application::refresh_context_budget(application);
    let response_time = application
        .response_started
        .map(|started| started.elapsed());
    let tool_calls = application.session.complete_response(
        prompt_tokens,
        completion_tokens,
        cached_tokens,
        response_time,
    );
    if !usage_available {
        application.session.statistics.context_usage = None;
    }
    let Some(tool_calls) = tool_calls else {
        return application.session.save(false);
    };
    if tool_calls.is_empty() {
        application.response_started = None;
        application.session.save(false)?;
    } else {
        application.pending_tool_calls = VecDeque::from(tool_calls);
        application.session.save(false)?;
        start_next_tool(application);
    }
    Ok(())
}

fn schedule_retry(
    application: &mut Application,
    explanation: &str,
    delay: std::time::Duration,
    retry_number: usize,
    retry_limit: usize,
) -> Result<(), ApplicationError> {
    application
        .session
        .schedule_retry(explanation, delay, retry_number, retry_limit)
}

pub(crate) fn apply_event(
    application: &mut Application,
    event: Event,
) -> Result<(), ApplicationError> {
    match event {
        Event::ContextBudgetReceived { generation, budget }
            if generation == application.context_budget_generation =>
        {
            application.session.context_budget = budget;
        }
        Event::McpRecordingFailed(message) => return Err(ApplicationError::Recording(message)),
        Event::LoginMessage(message) => application
            .session
            .messages
            .push(Message::FailedResponse(message)),
        Event::LoginSucceeded => finish_login(application),
        Event::LoginFailed(error) => fail_login(application, error),
        Event::MessageDelta { turn, content }
            if turn == application.session.turn && application.response_started.is_some() =>
        {
            let Some(Message::ModelResponse {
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
            let Some(Message::ModelResponse { thinking, .. }) =
                application.session.messages.last_mut()
            else {
                return Ok(());
            };
            thinking.push_str(&content);
        }
        Event::ToolCallReceived { turn, call }
            if turn == application.session.turn && application.response_started.is_some() =>
        {
            let Some(Message::ModelResponse { tool_calls, .. }) =
                application.session.messages.last_mut()
            else {
                return Ok(());
            };
            tool_calls.push(call);
        }
        Event::ProviderItemsReceived { turn, items }
            if turn == application.session.turn && application.response_started.is_some() =>
        {
            application.session.set_provider_items(items);
        }
        Event::ResponseEnded {
            turn,
            prompt_tokens,
            completion_tokens,
            cached_tokens,
            usage_available,
        } if turn == application.session.turn && application.response_started.is_some() => {
            finish_response(
                application,
                prompt_tokens,
                completion_tokens,
                cached_tokens,
                usage_available,
            )?;
        }
        Event::ToolCompleted {
            turn,
            call_id,
            result,
        } if turn == application.session.turn && application.response_started.is_some() => {
            complete_tool(application, call_id, result)?;
        }
        Event::RetryScheduled {
            turn,
            explanation,
            delay,
            retry_number,
            retry_limit,
        } if turn == application.session.turn && application.response_started.is_some() => {
            schedule_retry(application, &explanation, delay, retry_number, retry_limit)?;
        }
        Event::RetryExhausted {
            turn,
            explanation,
            retries,
        } if turn == application.session.turn && application.response_started.is_some() => {
            handle_exhausted_retries(application, &explanation, retries)?;
        }
        Event::ProviderFailed { turn, error }
            if turn == application.session.turn && application.response_started.is_some() =>
        {
            handle_provider_failure(application, error)?;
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
