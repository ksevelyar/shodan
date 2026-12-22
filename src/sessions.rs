mod storage;

use serde::{Deserialize, Serialize};
use tokio::time::Instant;

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SessionRecord {
    SystemMessage {
        system_prompt_name: String,
        content: String,
        tools: Vec<String>,
        mcp_servers: Vec<String>,
    },
    UserMessage {
        content: String,
        provider: String,
        model: String,
    },
    Response {
        content: String,
        thinking: String,
        tool_calls: Vec<ToolCall>,
        provider_output: Vec<serde_json::Value>,
        statistics: ResponseStatistics,
    },
    Retry {
        partial_response: Option<PartialResponse>,
        error: String,
        cost: Option<f64>,
    },
    Failure {
        partial_response: Option<PartialResponse>,
        error: Option<String>,
        cost: Option<f64>,
    },
    ToolResult {
        call_id: String,
        result: Result<ToolResult, String>,
    },
    Abort {
        outcome: AbortOutcome,
    },
    ApplicationError {
        message: String,
    },
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct PartialResponse {
    pub content: String,
    pub thinking: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct ResponseStatistics {
    pub input_tokens: u64,
    pub cached_tokens: u64,
    pub output_tokens: u64,
    pub usage_available: bool,
    pub response_duration: Option<std::time::Duration>,
    pub cost: Option<f64>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum AbortOutcome {
    Response { partial_response: PartialResponse },
}

use crate::{
    application::ApplicationError,
    providers::ModelSelection,
    settings::{SystemPrompt, SystemPrompts},
    tools::{ResultPart, ToolCall, ToolOutput},
};

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) enum Message {
    System(String),
    User {
        content: String,
        provider: String,
        model: String,
    },
    ModelResponse {
        content: String,
        thinking: String,
        tool_calls: Vec<ToolCall>,
        provider_output: Vec<serde_json::Value>,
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
    pub total_input_tokens: u64,
    pub total_cached_tokens: u64,
    pub total_output_tokens: u64,
    pub total_cost: Option<f64>,
    pub response_duration: Option<std::time::Duration>,
    pub total_response_duration: std::time::Duration,
    pub duration: std::time::Duration,
    pub context_tokens: Option<u64>,
    pub peak_context_tokens: Option<u64>,
    pub tool_calls: u64,
}

impl Statistics {
    pub(crate) fn record_cost(&mut self, cost: f64) {
        if cost.is_finite() && cost >= 0.0 {
            *self.total_cost.get_or_insert(0.0) += cost;
        }
    }

    pub(crate) fn record_request_duration(&mut self, duration: std::time::Duration) {
        self.total_response_duration = self.total_response_duration.saturating_add(duration);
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
    pub history: Vec<SessionRecord>,
    active_response: Option<PartialResponse>,
    pub statistics: Statistics,
    response_started: Option<Instant>,
    prompt_started: Option<Instant>,
    context_budget: ContextBudget,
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
            history: Vec::new(),
            active_response: None,
            statistics: Statistics::default(),
            response_started: None,
            prompt_started: None,
            context_budget: ContextBudget::default(),
            prompt,
            system_prompts,
            storage_path: session_path,
            state_directory: state_directory.to_owned(),
            working_directory: working_directory.to_owned(),
            lock_file,
            saved,
        };
        if let Some(records) = records {
            for record in &records {
                session.apply_record(record);
            }
            session.history = records;
        } else {
            session.clear_history();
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
        self.append_record(SessionRecord::ApplicationError { message })
    }

    fn append_record(&mut self, record: SessionRecord) -> Result<(), ApplicationError> {
        if self.saved {
            self.save(&record)?;
        } else if matches!(record, SessionRecord::UserMessage { .. }) {
            storage::write_initial_session(&self.storage_path, &self.history, &record).map_err(
                |error| {
                    ApplicationError::Output(format!(
                        "Failed to save session {}: {error}",
                        self.storage_path.display()
                    ))
                },
            )?;
            self.saved = true;
        }
        self.apply_record(&record);
        self.history.push(record);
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
        self.append_record(SessionRecord::UserMessage {
            content,
            provider: self.selection.provider.clone(),
            model: self.selection.model.clone(),
        })?;
        Ok(self.prepare_model_request())
    }

    pub(crate) fn prepare_model_request(&mut self) -> Vec<Message> {
        let messages = self
            .history
            .iter()
            .filter_map(|record| match record {
                SessionRecord::SystemMessage { content, .. } => {
                    Some(Message::System(content.clone()))
                }
                SessionRecord::UserMessage {
                    content,
                    provider,
                    model,
                } => Some(Message::User {
                    content: content.clone(),
                    provider: provider.clone(),
                    model: model.clone(),
                }),
                SessionRecord::Response {
                    content,
                    thinking,
                    tool_calls,
                    provider_output,
                    ..
                } => Some(Message::ModelResponse {
                    content: content.clone(),
                    thinking: thinking.clone(),
                    tool_calls: tool_calls.clone(),
                    provider_output: provider_output.clone(),
                }),
                SessionRecord::ToolResult { call_id, result } => Some(Message::ToolResult {
                    call_id: call_id.clone(),
                    result: result.clone(),
                }),
                _ => None,
            })
            .collect();
        self.active_response = Some(PartialResponse {
            content: String::new(),
            thinking: String::new(),
        });
        messages
    }

    pub(crate) fn record_tool_result(
        &mut self,
        call_id: String,
        result: Result<ToolResult, String>,
    ) -> Result<(), ApplicationError> {
        self.append_record(SessionRecord::ToolResult { call_id, result })
    }

    pub(crate) fn append_response_text(&mut self, content: &str) {
        if let Some(response) = &mut self.active_response {
            response.content.push_str(content);
        }
    }

    pub(crate) fn append_response_thinking(&mut self, content: &str) {
        if let Some(response) = &mut self.active_response {
            response.thinking.push_str(content);
        }
    }

    fn partial_response(&self) -> Option<PartialResponse> {
        self.active_response.as_ref().and_then(|response| {
            if response.content.is_empty() && response.thinking.is_empty() {
                return None;
            }
            Some(PartialResponse {
                content: response.content.clone(),
                thinking: response.thinking.trim_end_matches('\n').to_owned(),
            })
        })
    }

    pub(crate) fn fail_response(
        &mut self,
        error: Option<String>,
        cost: Option<f64>,
    ) -> Result<(), ApplicationError> {
        if let Some(response_duration) = self.finish_response_measurement() {
            self.statistics.record_request_duration(response_duration);
        }
        self.append_record(SessionRecord::Failure {
            partial_response: self.partial_response(),
            error,
            cost: cost.filter(|value| value.is_finite() && *value >= 0.0),
        })?;
        self.active_response = None;
        Ok(())
    }

    pub(crate) fn record_retry(
        &mut self,
        error: String,
        cost: Option<f64>,
    ) -> Result<(), ApplicationError> {
        self.append_record(SessionRecord::Retry {
            partial_response: self.partial_response(),
            error,
            cost: cost.filter(|value| value.is_finite() && *value >= 0.0),
        })?;
        self.active_response = Some(PartialResponse {
            content: String::new(),
            thinking: String::new(),
        });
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
        calls: Vec<ToolCall>,
        provider_output: Vec<serde_json::Value>,
        mut statistics: ResponseStatistics,
    ) -> Result<Option<Vec<ToolCall>>, ApplicationError> {
        let Some(response) = self.active_response.take() else {
            return Ok(None);
        };
        statistics.response_duration = self.finish_response_measurement();
        self.append_record(SessionRecord::Response {
            content: response.content,
            thinking: response.thinking,
            tool_calls: calls.clone(),
            provider_output,
            statistics,
        })?;
        Ok(Some(calls))
    }

    fn apply_record(&mut self, record: &SessionRecord) {
        match record {
            SessionRecord::SystemMessage {
                system_prompt_name,
                tools,
                mcp_servers,
                ..
            } => {
                self.prompt = self
                    .system_prompts
                    .get(system_prompt_name)
                    .unwrap_or_else(|| self.system_prompts.get_blank())
                    .clone();
                self.prompt.tools.clone_from(tools);
                self.prompt.mcp_servers.clone_from(mcp_servers);
            }
            SessionRecord::Response { statistics, .. } => {
                self.record_response_statistics(statistics);
            }
            SessionRecord::Retry {
                cost: Some(cost), ..
            }
            | SessionRecord::Failure {
                cost: Some(cost), ..
            } => self.statistics.record_cost(*cost),
            _ => {}
        }
    }

    fn record_response_statistics(&mut self, statistics: &ResponseStatistics) {
        self.statistics.total_input_tokens += statistics.input_tokens;
        self.statistics.total_cached_tokens += statistics.cached_tokens;
        self.statistics.total_output_tokens += statistics.output_tokens;
        if statistics.usage_available {
            let context_tokens = statistics
                .input_tokens
                .saturating_add(statistics.output_tokens);
            self.statistics.context_tokens = Some(context_tokens);
            self.statistics.peak_context_tokens = Some(
                self.statistics
                    .peak_context_tokens
                    .map_or(context_tokens, |peak| peak.max(context_tokens)),
            );
        } else {
            self.statistics.context_tokens = None;
        }
        if let Some(cost) = statistics.cost {
            self.statistics.record_cost(cost);
        }
        if let Some(response_duration) = statistics.response_duration {
            self.statistics.response_duration = Some(response_duration);
            self.statistics.record_request_duration(response_duration);
        }
    }

    pub(crate) fn start_prompt_measurement(&mut self) {
        self.prompt_started = Some(Instant::now());
    }

    pub(crate) fn finish_prompt_measurement(&mut self) {
        if let Some(started) = self.prompt_started.take() {
            self.statistics.duration = started.elapsed();
        }
    }

    pub(crate) fn start_response_measurement(&mut self) {
        self.response_started = Some(Instant::now());
    }

    fn finish_response_measurement(&mut self) -> Option<std::time::Duration> {
        self.response_started
            .take()
            .map(|started| started.elapsed())
    }

    pub(crate) fn record_tool_call(&mut self) {
        self.statistics.tool_calls += 1;
    }

    pub(crate) fn mark_response_aborted(&mut self) -> Result<(), ApplicationError> {
        if let Some(response_duration) = self.finish_response_measurement() {
            self.statistics.record_request_duration(response_duration);
        }
        let partial_response = self.partial_response().unwrap_or(PartialResponse {
            content: String::new(),
            thinking: String::new(),
        });
        self.append_record(SessionRecord::Abort {
            outcome: AbortOutcome::Response { partial_response },
        })?;
        self.active_response = None;
        Ok(())
    }

    fn clear_history(&mut self) {
        self.history = vec![SessionRecord::SystemMessage {
            system_prompt_name: self.prompt.name.clone(),
            content: self.prompt.get_system_message(&self.working_directory),
            tools: self.prompt.tools.clone(),
            mcp_servers: self.prompt.mcp_servers.clone(),
        }];
        self.active_response = None;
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

    pub(crate) fn get_last_response(&self) -> Option<String> {
        self.history.iter().rev().find_map(|record| match record {
            SessionRecord::Response {
                content,
                tool_calls,
                ..
            } if tool_calls.is_empty() && !content.is_empty() => Some(content.clone()),
            _ => None,
        })
    }

    pub(crate) fn get_final_response(&self) -> Option<&str> {
        match self.history.last() {
            Some(SessionRecord::Response { content, .. }) => Some(content),
            _ => None,
        }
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
            self.clear_history();
            Ok(Some(SessionStart::DifferentPrompt { last_response }))
        } else {
            self.history.truncate(1);
            self.active_response = None;
            Ok(Some(SessionStart::CurrentPrompt { last_response }))
        }
    }
}
