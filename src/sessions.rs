mod storage;

use storage::{AbortOutcome, PartialResponse, ResponseStatistics, SessionRecord};

use crate::{
    application::ApplicationError,
    providers::ModelSelection,
    settings::{SystemPrompt, SystemPrompts},
    tools::{ResultPart, ToolCall, ToolOutput},
};

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) enum Message {
    System(String),
    User(String),
    ModelResponse {
        content: String,
        thinking: String,
        tool_calls: Vec<ToolCall>,
        provider_items: Vec<serde_json::Value>,
    },
    InterruptedModelResponse {
        content: String,
        thinking: String,
    },
    ToolResult {
        call_id: String,
        result: Result<ToolResult, String>,
    },
    FailedResponse(String),
    ApplicationError(String),
}

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct ToolResult {
    pub successful: bool,
    pub parts: Vec<ResultPart>,
    pub presentation: ToolPresentation,
}

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) enum ToolPresentation {
    Standard,
    AnsiText {
        content: String,
    },
    ReadText {
        path: String,
        offset: usize,
        line_count: usize,
        preceding_content: String,
    },
    ReadImage {
        path: String,
    },
    Write {
        path: String,
        file_content: String,
    },
    Edit {
        path: String,
        original: String,
        updated: String,
    },
}

impl From<ToolOutput> for ToolResult {
    fn from(output: ToolOutput) -> Self {
        let successful = match &output {
            ToolOutput::Bash { successful, .. } | ToolOutput::Parts { successful, .. } => {
                *successful
            }
            _ => true,
        };
        let (parts, presentation) = match output {
            ToolOutput::Text { content } => {
                (vec![ResultPart::Text(content)], ToolPresentation::Standard)
            }
            ToolOutput::Bash { content, ansi, .. } => (
                vec![ResultPart::Text(content)],
                ansi.map_or(ToolPresentation::Standard, |content| {
                    ToolPresentation::AnsiText { content }
                }),
            ),
            ToolOutput::Parts { parts, .. } => (parts, ToolPresentation::Standard),
            ToolOutput::ReadText {
                path,
                content,
                offset,
                line_count,
                preceding_content,
            } => (
                vec![ResultPart::Text(content)],
                ToolPresentation::ReadText {
                    path,
                    offset,
                    line_count,
                    preceding_content,
                },
            ),
            ToolOutput::ReadImage {
                path,
                content,
                image,
            } => (
                vec![ResultPart::Text(content), ResultPart::Image(image)],
                ToolPresentation::ReadImage { path },
            ),
            ToolOutput::Write {
                path,
                content,
                file_content,
            } => (
                vec![ResultPart::Text(content)],
                ToolPresentation::Write { path, file_content },
            ),
            ToolOutput::Edit {
                path,
                content,
                original,
                updated,
            } => (
                vec![ResultPart::Text(content)],
                ToolPresentation::Edit {
                    path,
                    original,
                    updated,
                },
            ),
        };
        Self {
            successful,
            parts,
            presentation,
        }
    }
}

impl ToolResult {
    pub(crate) fn display_text(&self) -> String {
        let content = self
            .parts
            .iter()
            .map(|part| match part {
                ResultPart::Text(text) => text.clone(),
                ResultPart::Image(image) => format!("Image {}x{}", image.width, image.height),
            })
            .collect::<Vec<_>>()
            .join("\n");
        if self.successful {
            content
        } else {
            format!("Error: tool failed: {content}")
        }
    }

    pub(crate) fn first_text(&self) -> &str {
        self.parts
            .iter()
            .find_map(|part| match part {
                ResultPart::Text(text) => Some(text.as_str()),
                ResultPart::Image(_) => None,
            })
            .unwrap_or_default()
    }
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct Statistics {
    pub prompt_tokens: u64,
    pub cached_tokens: u64,
    pub completion_tokens: u64,
    pub response_time: Option<std::time::Duration>,
    #[serde(default)]
    pub total_response_time: std::time::Duration,
    #[serde(default)]
    pub timed_responses: u64,
    pub context_usage: Option<u64>,
    pub cost: Option<f64>,
}

impl Statistics {
    pub(crate) fn record_cost(&mut self, cost: f64) {
        if cost.is_finite() && cost >= 0.0 {
            *self.cost.get_or_insert(0.0) += cost;
        }
    }
}

#[derive(Default)]
enum ContextBudget {
    #[default]
    Unresolved,
    Resolved(u64),
    Unavailable,
}

pub(crate) struct Session {
    pub selection: ModelSelection,
    pub messages: Vec<Message>,
    pub statistics: Statistics,
    context_budget: ContextBudget,
    request_start: usize,
    prompt: SystemPrompt,
    system_prompts: SystemPrompts,
    storage_path: std::path::PathBuf,
    state_directory: std::path::PathBuf,
    working_directory: std::path::PathBuf,
    lock_file: std::fs::File,
    saved: bool,
}

pub(crate) enum SessionStart {
    CurrentPrompt { last_response: Option<String> },
    DifferentPrompt { last_response: Option<String> },
}

pub(crate) struct SelectedSession {
    path: std::path::PathBuf,
    lock_file: std::fs::File,
    records: Vec<SessionRecord>,
    selection: ModelSelection,
}

impl SelectedSession {
    pub(crate) fn get_selection(&self) -> (&str, &str) {
        (&self.selection.provider, &self.selection.model)
    }
}

impl Session {
    pub(crate) async fn build(
        state_directory: &std::path::Path,
        working_directory: &std::path::Path,
        selected_session: Option<SelectedSession>,
        selection: ModelSelection,
        system_prompts: SystemPrompts,
        selected_prompt: Option<String>,
    ) -> Result<Self, ApplicationError> {
        let directory = storage::get_directory(state_directory, working_directory);
        let saved = selected_session.is_some();
        let (session_path, lock_file, records) = if let Some(selected) = selected_session {
            (selected.path, selected.lock_file, Some(selected.records))
        } else {
            let (path, lock_file) = storage::create_session(&directory).await.map_err(|error| {
                ApplicationError::Configuration(format!("Failed to create session: {error}"))
            })?;
            (path, lock_file, None)
        };
        let prompt = selected_prompt
            .as_deref()
            .and_then(|name| system_prompts.get(name))
            .unwrap_or_else(|| system_prompts.get_default())
            .clone();
        let mut session = Self {
            selection,
            messages: Vec::new(),
            statistics: Statistics::default(),
            context_budget: ContextBudget::default(),
            request_start: 0,
            prompt,
            system_prompts,
            storage_path: session_path,
            state_directory: state_directory.to_owned(),
            working_directory: working_directory.to_owned(),
            lock_file,
            saved,
        };
        if let Some(records) = records {
            for record in records {
                session.replay(record);
            }
        } else {
            session.clear_messages();
        }
        Ok(session)
    }

    pub(crate) fn get_identifier(&self) -> &str {
        self.storage_path
            .file_stem()
            .and_then(|identifier| identifier.to_str())
            .expect("session has a valid identifier")
    }

    pub(crate) fn get_start(&self) -> String {
        let identifier = self.get_identifier();
        format!(
            "{} {}:{}",
            &identifier[..8],
            &identifier[9..11],
            &identifier[12..14]
        )
    }

    pub(crate) fn get_recording_directory(&self) -> std::path::PathBuf {
        self.state_directory
            .join("recordings")
            .join(self.get_identifier())
    }

    fn save(&self, record: &SessionRecord) -> Result<(), ApplicationError> {
        storage::write_session(&self.storage_path, record).map_err(|error| {
            ApplicationError::Output(format!(
                "Failed to save session {}: {error}",
                self.storage_path.display()
            ))
        })
    }

    pub(crate) fn record_application_error(
        &mut self,
        message: String,
    ) -> Result<(), ApplicationError> {
        let record = SessionRecord::ApplicationError { message };
        if self.saved {
            self.save(&record)?;
        }
        self.replay(record);
        Ok(())
    }

    pub(crate) fn select_saved_session(
        state_directory: &std::path::Path,
        working_directory: &std::path::Path,
        number: usize,
    ) -> Result<SelectedSession, ApplicationError> {
        let directory = storage::get_directory(state_directory, working_directory);
        let path = storage::select_session(&directory, number).map_err(|error| {
            ApplicationError::Configuration(format!("Failed to select session: {error}"))
        })?;
        let lock_file = storage::lock_session(&path).map_err(|error| {
            ApplicationError::Configuration(format!("Failed to lock session: {error}"))
        })?;
        let records = storage::read_session(&path).map_err(|error| {
            ApplicationError::Configuration(format!(
                "Failed to read session {}: {error}",
                path.display()
            ))
        })?;
        let selection = records
            .iter()
            .rev()
            .find_map(|record| match record {
                SessionRecord::UserMessage {
                    provider, model, ..
                } => Some(ModelSelection {
                    provider: provider.clone(),
                    model: model.clone(),
                }),
                _ => None,
            })
            .expect("a validated session has a user message");
        Ok(SelectedSession {
            path,
            lock_file,
            records,
            selection,
        })
    }

    pub(crate) fn prepare_user_request(
        &mut self,
        content: String,
    ) -> Result<Vec<Message>, ApplicationError> {
        if !self.saved {
            let Some(Message::System(content)) = self.messages.first() else {
                unreachable!("a new session has a system message");
            };
            self.save(&SessionRecord::SystemMessage {
                system_prompt_name: self.get_prompt().name.clone(),
                content: content.clone(),
                tools: self.get_prompt().tools.clone(),
                mcp_servers: self.get_prompt().mcp_servers.clone(),
            })?;
            for message in &self.messages[1..] {
                if let Message::ApplicationError(message) = message {
                    self.save(&SessionRecord::ApplicationError {
                        message: message.clone(),
                    })?;
                }
            }
            self.saved = true;
        }
        let record = SessionRecord::UserMessage {
            content,
            provider: self.selection.provider.clone(),
            model: self.selection.model.clone(),
        };
        self.save(&record)?;
        self.replay(record);
        Ok(self.prepare_model_request())
    }

    pub(crate) fn prepare_model_request(&mut self) -> Vec<Message> {
        let messages = self.messages.clone();
        self.append_model_message();
        messages
    }

    pub(crate) fn record_tool_result(
        &mut self,
        call_id: String,
        result: Result<ToolOutput, String>,
    ) -> Result<(), ApplicationError> {
        let record = SessionRecord::ToolResult {
            call_id,
            result: result.map(Into::into),
        };
        self.save(&record)?;
        self.replay(record);
        Ok(())
    }

    pub(crate) fn append_response_text(&mut self, content: &str) {
        if let Some(Message::ModelResponse {
            content: response, ..
        }) = self.messages.last_mut()
        {
            response.push_str(content);
        }
    }

    pub(crate) fn append_response_thinking(&mut self, content: &str) {
        if let Some(Message::ModelResponse { thinking, .. }) = self.messages.last_mut() {
            thinking.push_str(content);
        }
    }

    pub(crate) fn add_tool_request(&mut self, call: ToolCall) {
        if let Some(Message::ModelResponse { tool_calls, .. }) = self.messages.last_mut() {
            tool_calls.push(call);
        }
    }

    pub(crate) fn set_provider_items(&mut self, items: Vec<serde_json::Value>) {
        if let Some(Message::ModelResponse { provider_items, .. }) = self.messages.last_mut() {
            *provider_items = items;
        }
    }

    fn append_model_message(&mut self) {
        self.messages.push(Message::ModelResponse {
            content: String::new(),
            thinking: String::new(),
            tool_calls: Vec::new(),
            provider_items: Vec::new(),
        });
    }

    fn take_partial_response(&mut self) -> (String, String) {
        if self.messages.len() > self.request_start
            && matches!(self.messages.last(), Some(Message::ModelResponse { .. }))
        {
            let Some(Message::ModelResponse {
                thinking, content, ..
            }) = self.messages.pop()
            else {
                unreachable!("the active response is a model message");
            };
            return (thinking, content);
        }
        (String::new(), String::new())
    }

    fn take_failed_response(&mut self) -> Option<PartialResponse> {
        let (thinking, content) = self.take_partial_response();
        if thinking.is_empty() && content.is_empty() {
            None
        } else {
            Some(PartialResponse {
                content,
                thinking: thinking.trim_end_matches('\n').to_owned(),
            })
        }
    }

    fn append_partial_response(&mut self, partial_response: Option<PartialResponse>) {
        if let Some(partial_response) = partial_response {
            self.messages.push(Message::InterruptedModelResponse {
                content: partial_response.content,
                thinking: partial_response.thinking,
            });
        }
    }

    pub(crate) fn fail_response(
        &mut self,
        error: Option<String>,
        cost: Option<f64>,
    ) -> Result<(), ApplicationError> {
        let partial_response = self.take_failed_response();
        let record = SessionRecord::Failure {
            partial_response,
            error,
            cost: cost.filter(|value| value.is_finite() && *value >= 0.0),
        };
        self.save(&record)?;
        self.replay(record);
        Ok(())
    }

    pub(crate) fn record_retry(
        &mut self,
        explanation: &str,
        delay: std::time::Duration,
        retry_number: usize,
        retry_limit: usize,
        cost: Option<f64>,
    ) -> Result<(), ApplicationError> {
        let record = SessionRecord::Retry {
            partial_response: self.take_failed_response(),
            error: format!(
                "Request failed: {explanation} Retrying in {} seconds (retry {retry_number} of {retry_limit}).",
                delay.as_secs()
            ),
            cost: cost.filter(|value| value.is_finite() && *value >= 0.0),
        };
        self.save(&record)?;
        self.replay(record);
        self.append_model_message();
        Ok(())
    }

    pub(crate) fn finish_exhausted_request(
        &mut self,
        explanation: &str,
        retries: usize,
        cost: Option<f64>,
    ) -> Result<String, ApplicationError> {
        let message = format!("Request failed after {retries} retries: {explanation}");
        self.fail_response(Some(message.clone()), cost)?;
        Ok(message)
    }

    pub(crate) fn complete_response(
        &mut self,
        prompt_tokens: u64,
        completion_tokens: u64,
        cached_tokens: u64,
        usage_available: bool,
        response_time: Option<std::time::Duration>,
        cost: Option<f64>,
    ) -> Result<Option<Vec<ToolCall>>, ApplicationError> {
        if !matches!(self.messages.last(), Some(Message::ModelResponse { .. })) {
            return Ok(None);
        }
        let Some(Message::ModelResponse {
            content,
            thinking,
            tool_calls,
            provider_items,
        }) = self.messages.pop()
        else {
            return Ok(None);
        };
        let calls = tool_calls.clone();
        let record = SessionRecord::Response {
            content,
            thinking,
            tool_calls,
            provider_items,
            statistics: ResponseStatistics {
                prompt_tokens,
                completion_tokens,
                cached_tokens,
                usage_available,
                response_time,
                cost: cost.filter(|value| value.is_finite() && *value >= 0.0),
            },
        };
        self.save(&record)?;
        self.replay(record);
        Ok(Some(calls))
    }

    fn replay(&mut self, record: SessionRecord) {
        match record {
            SessionRecord::SystemMessage {
                system_prompt_name,
                content,
                tools,
                mcp_servers,
            } => {
                self.prompt = self
                    .system_prompts
                    .get(&system_prompt_name)
                    .unwrap_or_else(|| self.system_prompts.get_blank())
                    .clone();
                self.prompt.tools = tools;
                self.prompt.mcp_servers = mcp_servers;
                self.messages.push(Message::System(content));
            }
            SessionRecord::UserMessage { content, .. } => {
                self.messages.push(Message::User(content));
                self.request_start = self.messages.len();
            }
            SessionRecord::Response {
                content,
                thinking,
                tool_calls,
                provider_items,
                statistics,
            } => {
                let current_request = self.messages.split_off(self.request_start);
                self.messages
                    .extend(current_request.into_iter().filter(|message| {
                        !matches!(message, Message::InterruptedModelResponse { .. })
                    }));
                let has_tools = !tool_calls.is_empty();
                self.record_response_statistics(&statistics, has_tools);
                self.messages.push(Message::ModelResponse {
                    content,
                    thinking,
                    tool_calls,
                    provider_items,
                });
                if has_tools {
                    self.request_start = self.messages.len();
                }
            }
            SessionRecord::Retry {
                partial_response,
                error,
                cost,
            } => {
                self.append_partial_response(partial_response);
                self.messages.push(Message::ApplicationError(error));
                if let Some(cost) = cost {
                    self.statistics.record_cost(cost);
                }
            }
            SessionRecord::Failure {
                partial_response,
                error,
                cost,
            } => {
                self.append_partial_response(partial_response);
                if let Some(error) = error {
                    self.messages.push(Message::ApplicationError(error));
                }
                if let Some(cost) = cost {
                    self.statistics.record_cost(cost);
                }
            }
            SessionRecord::ToolResult { call_id, result } => {
                self.messages.push(Message::ToolResult { call_id, result });
                self.request_start = self.messages.len();
            }
            SessionRecord::Abort { outcome } => match outcome {
                AbortOutcome::Response { partial_response } => {
                    self.append_partial_response(Some(partial_response));
                    self.messages
                        .push(Message::ApplicationError("Request was aborted".to_owned()));
                }
                AbortOutcome::Tools {
                    interrupted_call_ids,
                } => {
                    self.messages
                        .extend(interrupted_call_ids.into_iter().map(|call_id| {
                            Message::ToolResult {
                                call_id,
                                result: Err(
                                    "The tool call was interrupted. Side effects are unknown."
                                        .to_owned(),
                                ),
                            }
                        }));
                }
            },
            SessionRecord::ApplicationError { message } => {
                self.messages.push(Message::ApplicationError(message));
            }
        }
    }

    fn record_response_statistics(&mut self, statistics: &ResponseStatistics, has_tools: bool) {
        self.statistics.prompt_tokens += statistics.prompt_tokens;
        self.statistics.cached_tokens += statistics.cached_tokens;
        self.statistics.completion_tokens += statistics.completion_tokens;
        self.statistics.context_usage = statistics.usage_available.then(|| {
            statistics
                .prompt_tokens
                .saturating_add(statistics.completion_tokens)
        });
        if let Some(cost) = statistics.cost {
            self.statistics.record_cost(cost);
        }
        if !has_tools {
            self.statistics.response_time = statistics.response_time;
            if let Some(response_time) = statistics.response_time {
                self.statistics.timed_responses = self.statistics.timed_responses.saturating_add(1);
                self.statistics.total_response_time = self
                    .statistics
                    .total_response_time
                    .saturating_add(response_time);
            }
        }
    }

    pub(crate) fn mark_response_aborted(&mut self) -> Result<(), ApplicationError> {
        if self.messages.len() == self.request_start {
            let interrupted_calls = self
                .messages
                .iter()
                .rposition(|message| matches!(message, Message::ModelResponse { .. }))
                .map_or_else(Vec::new, |position| {
                    let Message::ModelResponse { tool_calls, .. } = &self.messages[position] else {
                        unreachable!("the position identifies a model response");
                    };
                    tool_calls
                        .iter()
                        .filter(|call| {
                            !self.messages[position + 1..].iter().any(|message| {
                                matches!(message, Message::ToolResult { call_id, .. } if call_id == &call.id)
                            })
                        })
                        .map(|call| call.id.clone())
                        .collect::<Vec<_>>()
                });
            if !interrupted_calls.is_empty() {
                let record = SessionRecord::Abort {
                    outcome: AbortOutcome::Tools {
                        interrupted_call_ids: interrupted_calls,
                    },
                };
                self.save(&record)?;
                self.replay(record);
                return Ok(());
            }
        }
        let (partial_thinking, partial_response) = self.take_partial_response();
        let record = SessionRecord::Abort {
            outcome: AbortOutcome::Response {
                partial_response: PartialResponse {
                    content: partial_response,
                    thinking: partial_thinking.trim_end_matches('\n').to_owned(),
                },
            },
        };
        self.save(&record)?;
        self.replay(record);
        Ok(())
    }

    pub(crate) fn clear_messages(&mut self) {
        self.messages = vec![Message::System(
            self.get_prompt()
                .get_system_message(&self.working_directory),
        )];
        self.request_start = 0;
    }

    pub(crate) fn get_prompt(&self) -> &SystemPrompt {
        &self.prompt
    }

    pub(crate) fn get_context_budget(&self) -> Option<u64> {
        match self.context_budget {
            ContextBudget::Resolved(budget) => Some(budget),
            ContextBudget::Unresolved | ContextBudget::Unavailable => None,
        }
    }

    pub(crate) fn reset_context_budget(&mut self) {
        self.context_budget = ContextBudget::Unresolved;
    }

    pub(crate) fn resolve_context_budget(&mut self, selection: &ModelSelection, budget: u64) {
        if &self.selection == selection {
            self.context_budget = ContextBudget::Resolved(budget);
        }
    }

    pub(crate) fn take_context_budget_retry(&mut self) -> bool {
        match self.context_budget {
            ContextBudget::Unresolved => {
                self.context_budget = ContextBudget::Unavailable;
                true
            }
            ContextBudget::Resolved(_) | ContextBudget::Unavailable => false,
        }
    }

    fn get_last_response(&self) -> Option<String> {
        self.messages
            .iter()
            .rev()
            .find_map(|message| match message {
                Message::ModelResponse {
                    content,
                    tool_calls,
                    ..
                } if tool_calls.is_empty() && !content.is_empty() => Some(content.clone()),
                _ => None,
            })
    }

    pub(crate) async fn start_session(
        &mut self,
        prompt_name: Option<&str>,
    ) -> Result<Option<SessionStart>, ApplicationError> {
        let prompt = if let Some(name) = prompt_name {
            let prompt = self.system_prompts.get(name).ok_or_else(|| {
                ApplicationError::Configuration(format!("Unknown system prompt: {name}"))
            })?;
            (prompt.name != self.prompt.name).then(|| prompt.clone())
        } else {
            None
        };
        if !self.saved && prompt.is_none() {
            return Ok(None);
        }
        let last_response = if self.saved {
            let directory = self
                .storage_path
                .parent()
                .expect("session directory exists");
            let (storage_path, lock_file) =
                storage::create_session(directory).await.map_err(|error| {
                    ApplicationError::Configuration(format!("Failed to create session: {error}"))
                })?;
            let response = self.get_last_response();
            self.storage_path = storage_path;
            self.lock_file = lock_file;
            self.saved = false;
            self.statistics = Statistics::default();
            response
        } else {
            None
        };
        if let Some(prompt) = prompt {
            self.prompt = prompt;
            self.clear_messages();
            Ok(Some(SessionStart::DifferentPrompt { last_response }))
        } else {
            self.messages.truncate(1);
            self.request_start = 0;
            Ok(Some(SessionStart::CurrentPrompt { last_response }))
        }
    }
}
