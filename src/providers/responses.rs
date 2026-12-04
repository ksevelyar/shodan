use eventsource_stream::Eventsource;
use futures_util::StreamExt;
use serde::Deserialize;
use serde_json::{Value, json};

use super::ProviderError;
use crate::{
    events::{Event, EventSender},
    models::ThinkingLevel,
    sessions::Message,
    tools::{ResultPart, ToolCall},
};

#[derive(Clone, Copy)]
pub(super) enum ResponsesProvider {
    Openai,
    Openrouter,
}

impl ResponsesProvider {
    fn name(self) -> &'static str {
        match self {
            Self::Openai => "OpenAI",
            Self::Openrouter => "OpenRouter",
        }
    }
}

pub(super) struct ResponseTarget<'a> {
    pub address: &'a str,
    pub token: &'a str,
    pub provider: ResponsesProvider,
}

fn build_input(messages: &[Message]) -> (String, Vec<Value>) {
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
                if provider_items.is_empty() {
                    if !content.is_empty() {
                        input.push(json!({"role": "assistant", "content": content}));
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
    fn classify(self, provider: ResponsesProvider) -> ProviderError {
        let cost = if matches!(provider, ResponsesProvider::Openrouter) {
            self.usage.as_ref().and_then(|usage| usage.cost)
        } else {
            None
        };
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
        if self.code.as_ref().and_then(Value::as_str) == Some("server_is_overloaded") {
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
    #[serde(
        rename = "response.reasoning_summary_text.delta",
        alias = "response.reasoning_text.delta"
    )]
    ReasoningSummaryDelta { delta: String },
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

async fn classify_error_response(
    response: reqwest::Response,
    recording: Option<super::Recording>,
    provider: ResponsesProvider,
) -> Result<ProviderError, ProviderError> {
    let status = response.status();
    let detail = match (status, provider) {
        (reqwest::StatusCode::UNAUTHORIZED, ResponsesProvider::Openrouter) => {
            ". Check OPENROUTER_API_KEY"
        }
        (reqwest::StatusCode::UNAUTHORIZED, ResponsesProvider::Openai) => {
            ". Run shodan login openai"
        }
        (reqwest::StatusCode::PAYMENT_REQUIRED, ResponsesProvider::Openrouter) => {
            ". Check your OpenRouter credits"
        }
        _ => "",
    };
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
    let error = explanation.classify(None);
    if matches!(provider, ResponsesProvider::Openrouter)
        && (status == reqwest::StatusCode::TOO_MANY_REQUESTS || status.is_server_error())
    {
        Ok(ProviderError::RecoverableRequest {
            message: error.to_string(),
            cost: None,
        })
    } else {
        Ok(error)
    }
}

pub(crate) async fn stream_openrouter_response(
    connection: &super::ProviderConnection,
    address: &str,
    model: &str,
    thinking_level: Option<ThinkingLevel>,
    messages: &[Message],
    turn: u64,
    event_sender: &EventSender,
) -> Result<(), ProviderError> {
    let token = std::env::var("OPENROUTER_API_KEY")
        .ok()
        .filter(|key| !key.trim().is_empty())
        .ok_or_else(|| ProviderError::NonRecoverableRequest {
            message: "Set OPENROUTER_API_KEY to use OpenRouter".to_owned(),
            cost: None,
        })?;
    stream_responses(
        connection,
        ResponseTarget {
            address,
            token: &token,
            provider: ResponsesProvider::Openrouter,
        },
        model,
        thinking_level,
        messages,
        turn,
        event_sender,
    )
    .await
}

fn build_request(
    connection: &super::ProviderConnection,
    model: &str,
    thinking_level: Option<ThinkingLevel>,
    messages: &[Message],
    provider: ResponsesProvider,
) -> Value {
    let (instructions, input) = build_input(messages);
    let mut request = json!({"model": model, "instructions": instructions, "input": input,
            "tools": describe_response_tools(&connection.tools), "store": false, "stream": true});
    if matches!(provider, ResponsesProvider::Openai) {
        request["include"] = json!(["reasoning.encrypted_content"]);
    }
    if let Some(thinking_level) = thinking_level {
        request["reasoning"] = match provider {
            ResponsesProvider::Openrouter => json!({"effort": thinking_level.as_provider_value()}),
            ResponsesProvider::Openai => {
                json!({"effort": thinking_level.as_provider_value(), "summary": "auto"})
            }
        };
    }
    request
}

pub(super) async fn stream_responses(
    connection: &super::ProviderConnection,
    target: ResponseTarget<'_>,
    model: &str,
    thinking_level: Option<ThinkingLevel>,
    messages: &[Message],
    turn: u64,
    event_sender: &EventSender,
) -> Result<(), ProviderError> {
    let ResponseTarget {
        address,
        token,
        provider,
    } = target;
    let request = build_request(connection, model, thinking_level, messages, provider);
    let path = "/v1/responses";
    let (body, recording) = connection.record_request(path, &request)?;
    let response = connection
        .send(
            connection
                .client
                .post(format!("{address}{path}"))
                .bearer_auth(token)
                .header(reqwest::header::CONTENT_TYPE, "application/json")
                .header("session_id", &connection.session_identifier)
                .body(body),
        )
        .await?;
    if !response.status().is_success() {
        return Err(classify_error_response(response, recording, provider).await?);
    }
    let provider_name = provider.name();
    let mut events = super::ProviderConnection::record_stream(response, recording).eventsource();
    let mut has_thinking = false;
    let mut new_thinking_part = false;
    while let Some(event) = events.next().await {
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
        match event {
            ResponseEvent::OutputTextDelta { delta } => {
                let _ = event_sender.send(Event::MessageDelta {
                    turn,
                    content: delta,
                });
            }
            ResponseEvent::ReasoningSummaryPartAdded => {
                new_thinking_part = has_thinking;
            }
            ResponseEvent::ReasoningSummaryDelta { delta } => {
                if !delta.is_empty() {
                    let content = if new_thinking_part {
                        format!("\n\n{delta}")
                    } else {
                        delta
                    };
                    has_thinking = true;
                    new_thinking_part = false;
                    let _ = event_sender.send(Event::ThinkingDelta { turn, content });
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
            ResponseEvent::Other => {}
        }
    }
    Err(ProviderError::NonRecoverableRequest {
        message: format!("{provider_name} response stream ended before completion"),
        cost: None,
    })
}

fn finish_response(
    response: CompletedResponse,
    turn: u64,
    event_sender: &EventSender,
    provider: ResponsesProvider,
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
        let _ = event_sender.send(Event::ToolCallReceived { turn, call });
    }
    let _ = event_sender.send(Event::ProviderItemsReceived {
        turn,
        items: response.output,
    });
    let usage_available = response.usage.is_some();
    let usage = response.usage.unwrap_or_default();
    let _ = event_sender.send(Event::ResponseEnded {
        turn,
        usage_available,
        cost: match provider {
            ResponsesProvider::Openrouter => usage.cost,
            ResponsesProvider::Openai => None,
        },
        prompt_tokens: usage.input_tokens,
        completion_tokens: usage.output_tokens,
        cached_tokens: usage.input_tokens_details.cached_tokens,
    });
    Ok(())
}
