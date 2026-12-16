use eventsource_stream::Eventsource;
use futures_util::StreamExt;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::time::{Duration, Instant, timeout_at};

use super::ProviderError;
use crate::{
    application::{ApplicationEvent, ApplicationEventSender, ProviderEvent},
    sessions::Message,
    tools::{ResultPart, ToolCall},
};

pub(super) trait ResponsesProvider {
    fn name(&self) -> &'static str;
    fn configure_request(
        &self,
        body: &mut Value,
        thinking_level: Option<crate::settings::ThinkingLevel>,
    );
    fn describe_http_error(&self, status: reqwest::StatusCode) -> &'static str;
    fn classify_http_error(
        &self,
        status: reqwest::StatusCode,
        error: ProviderError,
    ) -> ProviderError;
    fn get_cost(&self, cost: Option<f64>) -> Option<f64>;
    fn retains_provider_items(&self) -> bool {
        true
    }
    fn classify_incomplete_stream(&self) -> ProviderError {
        ProviderError::RecoverableRequest {
            message: format!("{} response stream ended before completion", self.name()),
            cost: None,
        }
    }
}

fn build_input(messages: &[Message], provider: &impl ResponsesProvider) -> (String, Vec<Value>) {
    let mut instructions = String::new();
    let mut input = Vec::new();
    for message in messages {
        match message {
            Message::System(content) => instructions.push_str(content),
            Message::User(content) => input.push(json!({"role": "user", "content": content})),
            Message::ModelResponse {
                provider_items,
                content,
                tool_calls,
                ..
            } => {
                if provider_items.is_empty() || !provider.retains_provider_items() {
                    if !content.is_empty() {
                        input.push(
                            json!({"type": "message", "role": "assistant", "content": content}),
                        );
                    }
                    for call in tool_calls {
                        input.push(json!({"type": "function_call", "call_id": call.id, "name": call.name, "arguments": call.arguments}));
                    }
                } else {
                    input.extend(provider_items.iter().cloned());
                }
            }
            Message::ToolResult { call_id, result } => {
                let output = match result {
                    Ok(result)
                        if result
                            .parts
                            .iter()
                            .all(|part| matches!(part, ResultPart::Text(_))) =>
                    {
                        json!(result.display_text())
                    }
                    Ok(result) => {
                        let mut parts = Vec::new();
                        if !result.successful {
                            parts.push(json!({"type": "input_text", "text": "Error: tool failed"}));
                        }
                        parts.extend(result.parts.iter().map(|part| match part {
                            ResultPart::Text(text) => json!({"type": "input_text", "text": text}),
                            ResultPart::Image(image) => json!({"type": "input_image", "detail": "auto", "image_url": image.url}),
                        }));
                        json!(parts)
                    }
                    Err(error) => json!(error),
                };
                input.push(
                    json!({"type": "function_call_output", "call_id": call_id, "output": output}),
                );
            }
            Message::InterruptedModelResponse { .. }
            | Message::FailedResponse(_)
            | Message::ApplicationError(_) => {}
        }
    }
    (instructions, input)
}

fn describe_response_tools(tools: &[Value]) -> Vec<Value> {
    tools.iter().map(|tool| {
        let function = &tool["function"];
        json!({"type": "function", "name": function["name"], "description": function["description"], "parameters": function["parameters"], "strict": false})
    }).collect()
}

#[derive(Default, Deserialize)]
struct ResponseUsage {
    cost: Option<f64>,
    input_tokens: u64,
    output_tokens: u64,
    #[serde(default)]
    input_tokens_details: InputTokenDetails,
}

#[derive(Default, Deserialize)]
struct InputTokenDetails {
    cached_tokens: u64,
}

#[derive(Deserialize)]
struct CompletedResponse {
    output: Vec<Value>,
    usage: Option<ResponseUsage>,
}

#[derive(Deserialize)]
struct FailedResponse {
    error: Option<ResponseError>,
    usage: Option<ResponseUsage>,
    incomplete_details: Option<IncompleteDetails>,
}

#[derive(Deserialize)]
struct IncompleteDetails {
    reason: Option<String>,
}

impl FailedResponse {
    fn classify(self, provider: &impl ResponsesProvider) -> ProviderError {
        let cost = provider.get_cost(self.usage.as_ref().and_then(|usage| usage.cost));
        let mut error = self.error.unwrap_or(ResponseError {
            message: None,
            code: None,
            headers: None,
        });
        if error.message.is_none() {
            error.message = self
                .incomplete_details
                .and_then(|details| details.reason)
                .map(|reason| format!("Provider response incomplete: {reason}"));
        }
        error.classify(cost)
    }
}

#[derive(Deserialize)]
struct ResponseError {
    message: Option<String>,
    code: Option<Value>,
    headers: Option<std::collections::HashMap<String, String>>,
}

impl ResponseError {
    fn classify(self, cost: Option<f64>) -> super::ProviderError {
        let mut message = self
            .message
            .unwrap_or_else(|| "Provider response did not complete".to_owned());
        if let Some(delay) = self
            .headers
            .as_ref()
            .and_then(|headers| headers.get("retry-after"))
            .and_then(|delay| delay.parse::<u64>().ok())
        {
            message = format!("{message} Provider requested a {delay}-second delay.");
        }
        if matches!(
            self.code.as_ref().and_then(Value::as_str),
            Some("server_is_overloaded" | "subscription_sharing_user_unavailable")
        ) {
            ProviderError::RecoverableRequest { message, cost }
        } else {
            ProviderError::NonRecoverableRequest { message, cost }
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "type")]
enum ResponseEvent {
    #[serde(rename = "response.output_text.delta")]
    OutputTextDelta { delta: String },
    #[serde(rename = "response.reasoning_summary_part.added")]
    ReasoningSummaryPartAdded,
    #[serde(rename = "response.reasoning_summary_text.delta")]
    ReasoningSummaryDelta { delta: String },
    #[serde(rename = "response.reasoning_text.delta")]
    ReasoningDelta { delta: String },
    #[serde(rename = "response.function_call_arguments.delta")]
    FunctionCallArgumentsDelta { delta: Option<String> },
    #[serde(rename = "response.refusal.delta")]
    RefusalDelta { delta: Option<String> },
    #[serde(rename = "response.output_item.added")]
    OutputItemAdded,
    #[serde(rename = "response.output_item.done")]
    OutputItemDone,
    #[serde(rename = "response.content_part.added")]
    ContentPartAdded,
    #[serde(rename = "response.content_part.done")]
    ContentPartDone,
    #[serde(rename = "response.output_text.done")]
    OutputTextDone,
    #[serde(rename = "response.output_text.annotation.added")]
    OutputTextAnnotationAdded,
    #[serde(rename = "response.reasoning_summary_part.done")]
    ReasoningSummaryPartDone,
    #[serde(rename = "response.reasoning_summary_text.done")]
    ReasoningSummaryDone,
    #[serde(rename = "response.reasoning_text.done")]
    ReasoningDone,
    #[serde(rename = "response.reasoning_part.added")]
    ReasoningPartAdded,
    #[serde(rename = "response.reasoning_part.done")]
    ReasoningPartDone,
    #[serde(rename = "response.function_call_arguments.done")]
    FunctionCallArgumentsDone,
    #[serde(rename = "response.refusal.done")]
    RefusalDone,
    #[serde(rename = "response.completed")]
    Completed { response: CompletedResponse },
    #[serde(rename = "response.failed")]
    Failed { response: FailedResponse },
    #[serde(rename = "response.incomplete")]
    Incomplete { response: FailedResponse },
    #[serde(rename = "error")]
    Error {
        error: Option<ResponseError>,
        message: Option<String>,
        code: Option<Value>,
        headers: Option<std::collections::HashMap<String, String>>,
    },
    #[serde(other)]
    Other,
}

impl ResponseEvent {
    fn indicates_progress(&self) -> bool {
        match self {
            Self::OutputTextDelta { delta }
            | Self::ReasoningSummaryDelta { delta }
            | Self::ReasoningDelta { delta } => !delta.is_empty(),
            Self::FunctionCallArgumentsDelta { delta } | Self::RefusalDelta { delta } => {
                delta.as_ref().is_some_and(|delta| !delta.is_empty())
            }
            Self::ReasoningSummaryPartAdded
            | Self::OutputItemAdded
            | Self::OutputItemDone
            | Self::ContentPartAdded
            | Self::ContentPartDone
            | Self::OutputTextDone
            | Self::OutputTextAnnotationAdded
            | Self::ReasoningSummaryPartDone
            | Self::ReasoningSummaryDone
            | Self::ReasoningDone
            | Self::ReasoningPartAdded
            | Self::ReasoningPartDone
            | Self::FunctionCallArgumentsDone
            | Self::RefusalDone => true,
            Self::Completed { .. }
            | Self::Failed { .. }
            | Self::Incomplete { .. }
            | Self::Error { .. }
            | Self::Other => false,
        }
    }
}

async fn classify_error_response(
    response: reqwest::Response,
    recording: Option<super::Recording>,
    provider: &impl ResponsesProvider,
) -> Result<ProviderError, ProviderError> {
    let status = response.status();
    let detail = provider.describe_http_error(status);
    let mut chunks = super::ProviderConnection::record_stream(response, recording);
    let mut body = Vec::new();
    while let Some(chunk) = chunks.next().await {
        body.extend_from_slice(chunk?.as_ref());
    }
    let explanation = serde_json::from_slice::<FailedResponse>(&body)
        .ok()
        .and_then(|response| response.error);
    let Some(mut explanation) = explanation else {
        return Ok(ProviderError::NonRecoverableRequest {
            message: format!("{} returned {status}{detail}", provider.name()),
            cost: None,
        });
    };
    if !detail.is_empty() {
        explanation.message = Some(format!(
            "{}{}",
            explanation.message.unwrap_or_default(),
            detail
        ));
    }
    Ok(provider.classify_http_error(status, explanation.classify(None)))
}

fn build_request(request: &super::ResponseRequest<'_>, provider: &impl ResponsesProvider) -> Value {
    let (instructions, input) = build_input(request.messages, provider);
    let mut body = json!({"model": request.model, "instructions": instructions, "input": input,
            "tools": describe_response_tools(request.tools), "store": false, "stream": true});
    provider.configure_request(&mut body, request.thinking_level);
    body
}

pub(super) fn prepare_request(
    connection: &super::ProviderConnection,
    address: &str,
    token: Option<&str>,
    request: &super::ResponseRequest<'_>,
    provider: &impl ResponsesProvider,
) -> super::HttpRequest {
    let body = build_request(request, provider);
    let path = "/v1/responses";
    let builder = connection
        .client
        .post(format!("{address}{path}"))
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .header("session_id", request.session_identifier);
    let builder = if let Some(token) = token {
        builder.bearer_auth(token)
    } else {
        builder
    };
    super::HttpRequest {
        builder,
        path,
        body,
    }
}

pub(super) async fn stream_events(
    http_response: super::HttpResponse,
    provider: &impl ResponsesProvider,
    turn: u64,
    event_sender: &ApplicationEventSender,
) -> Result<(), ProviderError> {
    let super::HttpResponse {
        response,
        recording,
    } = http_response;
    if !response.status().is_success() {
        return Err(classify_error_response(response, recording, provider).await?);
    }
    let provider_name = provider.name();
    let mut events = super::ProviderConnection::record_stream(response, recording).eventsource();
    let mut has_thinking = false;
    let mut new_thinking_part = false;
    let progress_timeout = Duration::from_secs(120);
    let mut progress_deadline = Instant::now() + progress_timeout;
    while let Some(event) = timeout_at(progress_deadline, events.next())
        .await
        .map_err(|_| ProviderError::RecoverableRequest {
            message: format!("{provider_name} response stalled for 2 minutes"),
            cost: None,
        })?
    {
        let event = event.map_err(|error| match error {
            eventsource_stream::EventStreamError::Transport(error) => error,
            error => ProviderError::NonRecoverableRequest {
                message: format!("Invalid {provider_name} event stream: {error}"),
                cost: None,
            },
        })?;
        let event: ResponseEvent = serde_json::from_str(&event.data).map_err(|error| {
            ProviderError::NonRecoverableRequest {
                message: format!("Invalid {provider_name} response: {error}"),
                cost: None,
            }
        })?;
        if event.indicates_progress() {
            progress_deadline = Instant::now() + progress_timeout;
        }
        match event {
            ResponseEvent::OutputTextDelta { delta } => {
                let _ = event_sender.send(ApplicationEvent::Provider(ProviderEvent::TextDelta {
                    turn,
                    content: delta,
                }));
            }
            ResponseEvent::ReasoningSummaryPartAdded => {
                new_thinking_part = has_thinking;
            }
            ResponseEvent::ReasoningSummaryDelta { delta }
            | ResponseEvent::ReasoningDelta { delta } => {
                if !delta.is_empty() {
                    let content = if new_thinking_part {
                        format!("\n\n{delta}")
                    } else {
                        delta
                    };
                    has_thinking = true;
                    new_thinking_part = false;
                    let _ = event_sender.send(ApplicationEvent::Provider(
                        ProviderEvent::ThinkingDelta { turn, content },
                    ));
                }
            }
            ResponseEvent::Completed { response } => {
                return finish_response(response, turn, event_sender, provider);
            }
            ResponseEvent::Failed { response } | ResponseEvent::Incomplete { response } => {
                return Err(response.classify(provider));
            }
            ResponseEvent::Error {
                error,
                message,
                code,
                headers,
            } => {
                let error = error.unwrap_or(ResponseError {
                    message,
                    code,
                    headers,
                });
                return Err(error.classify(None));
            }
            _ => {}
        }
    }
    Err(provider.classify_incomplete_stream())
}

fn finish_response(
    response: CompletedResponse,
    turn: u64,
    event_sender: &ApplicationEventSender,
    provider: &impl ResponsesProvider,
) -> Result<(), ProviderError> {
    let calls = response
        .output
        .iter()
        .filter(|item| item["type"] == "function_call")
        .map(|item| {
            let get_field = |name: &str| {
                item[name]
                    .as_str()
                    .filter(|field| !field.is_empty())
                    .map(str::to_owned)
                    .ok_or_else(|| ProviderError::NonRecoverableRequest {
                        message: format!("Incomplete {} tool call: {name}", provider.name()),
                        cost: None,
                    })
            };
            Ok(ToolCall {
                id: get_field("call_id")?,
                name: get_field("name")?,
                arguments: get_field("arguments")?,
            })
        })
        .collect::<Result<Vec<_>, ProviderError>>()?;
    for call in calls {
        let _ = event_sender.send(ApplicationEvent::Provider(ProviderEvent::ToolRequest {
            turn,
            call,
        }));
    }
    if provider.retains_provider_items() {
        let _ = event_sender.send(ApplicationEvent::Provider(ProviderEvent::ItemsReceived {
            turn,
            items: response.output,
        }));
    }
    let usage_available = response.usage.is_some();
    let usage = response.usage.unwrap_or_default();
    let _ = event_sender.send(ApplicationEvent::Provider(
        ProviderEvent::ResponseCompleted {
            turn,
            usage_available,
            cost: provider.get_cost(usage.cost),
            prompt_tokens: usage.input_tokens,
            completion_tokens: usage.output_tokens,
            cached_tokens: usage.input_tokens_details.cached_tokens,
        },
    ));
    Ok(())
}
