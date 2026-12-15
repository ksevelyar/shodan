use std::collections::VecDeque;

use tokio::time::Instant;

use crate::{
    application::ApplicationEvent,
    application::{Application, ApplicationError},
    providers,
    sessions::Message,
    settings::Mode,
    tools,
};

pub(crate) fn send_message(
    application: &mut Application,
    content: String,
) -> Result<(), ApplicationError> {
    if application.get_mcp_servers().is_none() {
        return Err(ApplicationError::Tool(
            "MCP servers are not ready".to_owned(),
        ));
    }
    let messages = application.session.prepare_user_request(content)?;
    application.turn_provider_and_model = Some((
        application
            .providers
            .provider(&application.session.selection)
            .clone(),
        application
            .providers
            .model(&application.session.selection)
            .clone(),
    ));
    application.response_started = Some(Instant::now());
    start_response(application, messages);
    Ok(())
}

fn start_response(application: &mut Application, messages: Vec<Message>) {
    let (provider, selected_model) = application
        .turn_provider_and_model
        .as_ref()
        .expect("an active turn has a provider and model");
    let provider = provider.clone();
    let session_identifier = application.session.get_identifier().to_owned();
    let mut available_tools = tools::describe_tools(&application.session.get_prompt().tools);
    available_tools.extend(
        application
            .get_mcp_servers()
            .expect("an active response has connected MCP servers")
            .describe_tools(),
    );
    let model = selected_model.name.clone();
    let thinking_level = selected_model.thinking_level;
    let event_sender = application.event_sender.clone();
    let turn = application.session.turn;
    let retry_delays = application.retry_delays.clone();
    application.active_request = Some(tokio::spawn(async move {
        let request = providers::ResponseRequest {
            model: &model,
            thinking_level,
            messages: &messages,
            tools: &available_tools,
            session_identifier: &session_identifier,
            turn,
        };
        providers::stream_response(&provider, &request, &event_sender, &retry_delays).await;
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
    application.turn_provider_and_model = None;
    application.session.mark_response_aborted()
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
    let selected_tool = application
        .get_mcp_servers()
        .expect("an active response has connected MCP servers")
        .select_tool(&call.name);
    let tools = application.tools.clone();
    application.active_request = Some(tokio::spawn(async move {
        let result = if let Some(tool) = selected_tool {
            match tool.call(&call.arguments).await {
                Ok(result) => result,
                Err(error) => {
                    let _ =
                        event_sender.send(ApplicationEvent::McpToolRecordingFailed { turn, error });
                    return;
                }
            }
        } else if allowed {
            tools.execute(&call.name, &call.arguments).await
        } else {
            Err("Error: tool unavailable for selected system prompt".to_owned())
        };
        let _ = event_sender.send(ApplicationEvent::ToolResult {
            turn,
            call_id: call.id,
            result,
        });
    }));
}

fn handle_failed_request(
    application: &mut Application,
    error: ApplicationError,
    cost: Option<f64>,
) -> Result<(), ApplicationError> {
    application.active_request = None;
    application.response_started = None;
    if matches!(error, ApplicationError::Recording(_))
        || matches!(application.mode, Mode::SinglePrompt(_))
    {
        application.session.fail_response(None, cost)?;
        return Err(error);
    }
    application
        .session
        .fail_response(Some(format!("Request failed: {error}")), cost)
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
    let (error, cost) = match error {
        providers::ProviderError::RecoverableRequest { message, cost }
        | providers::ProviderError::NonRecoverableRequest { message, cost } => {
            (ApplicationError::Provider(message), cost)
        }
        providers::ProviderError::Recording(message) => {
            (ApplicationError::Recording(message), None)
        }
    };
    handle_failed_request(application, error, cost)
}

fn handle_exhausted_retries(
    application: &mut Application,
    explanation: &str,
    retries: usize,
    cost: Option<f64>,
) -> Result<(), ApplicationError> {
    application.active_request = None;
    application.response_started = None;
    let message = application
        .session
        .finish_exhausted_request(explanation, retries, cost)?;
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
    cost: Option<f64>,
) -> Result<(), ApplicationError> {
    application.active_request = None;
    let response_time = application
        .response_started
        .map(|started| started.elapsed());
    let tool_calls = application.session.complete_response(
        prompt_tokens,
        completion_tokens,
        cached_tokens,
        usage_available,
        response_time,
        cost,
    )?;
    let Some(tool_calls) = tool_calls else {
        return Ok(());
    };
    if tool_calls.is_empty() {
        application.response_started = None;
    } else {
        application.pending_tool_calls = VecDeque::from(tool_calls);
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
    cost: Option<f64>,
) -> Result<(), ApplicationError> {
    application
        .session
        .schedule_retry(explanation, delay, retry_number, retry_limit, cost)
}

pub(crate) fn apply_event(
    application: &mut Application,
    event: ApplicationEvent,
) -> Result<(), ApplicationError> {
    match event {
        ApplicationEvent::ModelTextDelta { turn, content }
            if turn == application.session.turn && application.response_started.is_some() =>
        {
            if let Some(Message::ModelResponse {
                content: message, ..
            }) = application.session.messages.last_mut()
            {
                message.push_str(&content);
            }
        }
        ApplicationEvent::ModelThinkingDelta { turn, content }
            if turn == application.session.turn && application.response_started.is_some() =>
        {
            let Some(Message::ModelResponse { thinking, .. }) =
                application.session.messages.last_mut()
            else {
                return Ok(());
            };
            thinking.push_str(&content);
        }
        ApplicationEvent::ModelToolRequest { turn, call }
            if turn == application.session.turn && application.response_started.is_some() =>
        {
            let Some(Message::ModelResponse { tool_calls, .. }) =
                application.session.messages.last_mut()
            else {
                return Ok(());
            };
            tool_calls.push(call);
        }
        ApplicationEvent::ModelItemsReceived { turn, items }
            if turn == application.session.turn && application.response_started.is_some() =>
        {
            application.session.set_provider_items(items);
        }
        ApplicationEvent::ModelResponseCompleted {
            turn,
            prompt_tokens,
            completion_tokens,
            cached_tokens,
            usage_available,
            cost,
        } if turn == application.session.turn && application.response_started.is_some() => {
            finish_response(
                application,
                prompt_tokens,
                completion_tokens,
                cached_tokens,
                usage_available,
                cost,
            )?;
        }
        ApplicationEvent::ToolResult {
            turn,
            call_id,
            result,
        } if turn == application.session.turn && application.response_started.is_some() => {
            complete_tool(application, call_id, result)?;
        }
        ApplicationEvent::ModelRetryScheduled {
            turn,
            explanation,
            delay,
            retry_number,
            retry_limit,
            cost,
        } if turn == application.session.turn && application.response_started.is_some() => {
            schedule_retry(
                application,
                &explanation,
                delay,
                retry_number,
                retry_limit,
                cost,
            )?;
        }
        ApplicationEvent::ModelRetriesExhausted {
            turn,
            explanation,
            retries,
            cost,
        } if turn == application.session.turn && application.response_started.is_some() => {
            handle_exhausted_retries(application, &explanation, retries, cost)?;
        }
        ApplicationEvent::ModelRequestFailed { turn, error }
            if turn == application.session.turn && application.response_started.is_some() =>
        {
            handle_provider_failure(application, error)?;
        }
        ApplicationEvent::McpToolRecordingFailed { turn, error }
            if turn == application.session.turn && application.response_started.is_some() =>
        {
            handle_failed_request(application, error, None)?;
        }
        _ => {}
    }
    Ok(())
}
