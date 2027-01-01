mod storage;
mod system_prompts;

pub(crate) use system_prompts::{SystemPrompt, SystemPrompts};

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
        tool_definitions: Vec<serde_json::Value>,
    },
    UserMessage {
        content: Vec<crate::agent::Message>,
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
        result: ToolOutput,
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
    agent::ApplicationError,
    providers::Model,
    tools::{ToolCall, ToolOutput},
};

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Statistics {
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
    pub provider: String,
    pub model: Model,
    pub history: Vec<SessionRecord>,
    active_response: Option<PartialResponse>,
    pub statistics: Statistics,
    response_started: Option<Instant>,
    turn_started: Option<Instant>,
    context_budget: ContextBudget,
    prompt: SystemPrompt,
    system_prompts: SystemPrompts,
    identifier: String,
    start: String,
    storage: Option<SessionStorage>,
    working_directory: std::path::PathBuf,
    application_prompt: bool,
}

struct SessionStorage {
    path: std::path::PathBuf,
    lock_file: std::fs::File,
    saved: bool,
}

pub(crate) struct SessionStart {
    pub(crate) last_response: Option<String>,
}

pub(crate) struct SelectedSession {
    path: std::path::PathBuf,
    lock_file: std::fs::File,
    records: Vec<SessionRecord>,
    provider: String,
    model: String,
}

impl SelectedSession {
    pub(crate) fn get_selection(&self) -> (&str, &str) {
        (&self.provider, &self.model)
    }
}

impl Session {
    pub(crate) async fn build(
        state_directory: Option<&std::path::Path>,
        working_directory: &std::path::Path,
        selected_session: Option<SelectedSession>,
        provider: String,
        model: Model,
        system_prompts: SystemPrompts,
        selected_prompt: Option<String>,
        application_prompt: bool,
    ) -> Result<Self, ApplicationError> {
        let (storage, records) = if let Some(selected) = selected_session {
            (Some(SessionStorage { path: selected.path, lock_file: selected.lock_file, saved: true }), Some(selected.records))
        } else if let Some(state_directory) = state_directory {
            let directory = storage::get_directory(state_directory, working_directory);
            let (path, lock_file) = storage::create_session(&directory).await.map_err(|error| {
                ApplicationError::Configuration(format!("Failed to create session: {error}"))
            })?;
            (Some(SessionStorage { path, lock_file, saved: false }), None)
        } else {
            (None, None)
        };
        let (identifier, start) = Self::build_identity(storage.as_ref());
        let prompt = selected_prompt
            .as_deref()
            .and_then(|name| system_prompts.get(name))
            .unwrap_or_else(|| system_prompts.get_default())
            .clone();
        let mut session = Self {
            provider,
            model,
            history: Vec::new(),
            active_response: None,
            statistics: Statistics::default(),
            response_started: None,
            turn_started: None,
            context_budget: ContextBudget::default(),
            prompt,
            system_prompts,
            identifier,
            start,
            storage,
            working_directory: working_directory.to_owned(),
            application_prompt,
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

    fn build_identity(storage: Option<&SessionStorage>) -> (String, String) {
        let timestamp = time::OffsetDateTime::now_local().unwrap_or_else(|_| time::OffsetDateTime::now_utc());
        let format = time::macros::format_description!("[year repr:last_two]-[month]-[day] [hour]:[minute]");
        let identifier = storage.map_or_else(
            || uuid::Uuid::new_v4().to_string(),
            |storage| storage.path.file_stem().and_then(|name| name.to_str()).expect("session has a valid identifier").to_owned(),
        );
        let start = if storage.is_some() {
            format!("{} {}:{}", &identifier[..8], &identifier[9..11], &identifier[12..14])
        } else {
            timestamp.format(format).expect("session start can be formatted")
        };
        (identifier, start)
    }

    pub(crate) fn get_identifier(&self) -> &str {
        &self.identifier
    }

    pub(crate) fn get_start(&self) -> String {
        self.start.clone()
    }

    pub(crate) fn record_application_error(
        &mut self,
        message: String,
    ) -> Result<(), ApplicationError> {
        self.append_record(SessionRecord::ApplicationError { message })
    }

    fn append_record(&mut self, record: SessionRecord) -> Result<(), ApplicationError> {
        if let Some(storage) = &mut self.storage {
            let result = if storage.saved {
                storage::write_session(&storage.path, &record)
            } else if matches!(record, SessionRecord::UserMessage { .. }) {
                let result = storage::write_initial_session(&storage.path, &self.history, &record);
                if result.is_ok() {
                    storage.saved = true;
                }
                result
            } else {
                Ok(())
            };
            result.map_err(|error| ApplicationError::Output(format!("Failed to save session {}: {error}", storage.path.display())))?;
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
        let (provider, model) = records
            .iter()
            .rev()
            .find_map(|record| match record {
                SessionRecord::UserMessage {
                    provider, model, ..
                } => Some((provider.clone(), model.clone())),
                _ => None,
            })
            .expect("a validated session has a user message");
        Ok(SelectedSession {
            path,
            lock_file,
            records,
            provider,
            model,
        })
    }

    pub(crate) fn record_user_message(
        &mut self,
        content: Vec<crate::agent::Message>,
        mcp_tools: &[serde_json::Value],
    ) -> Result<(), ApplicationError> {
        if !self.history.iter().any(|record| matches!(record, SessionRecord::UserMessage { .. })) {
            let mut definitions = crate::tools::describe_tools(&self.prompt.tools);
            definitions.extend_from_slice(mcp_tools);
            let Some(SessionRecord::SystemMessage {
                tool_definitions, ..
            }) = self.history.first_mut()
            else {
                unreachable!("a session starts with a system message")
            };
            *tool_definitions = definitions;
        }
        self.append_record(SessionRecord::UserMessage {
            content,
            provider: self.provider.clone(),
            model: self.model.name.clone(),
        })
    }

    pub(crate) fn start_model_response(&mut self) {
        self.active_response = Some(PartialResponse {
            content: String::new(),
            thinking: String::new(),
        });
    }

    pub(crate) fn record_tool_result(
        &mut self,
        call_id: String,
        result: ToolOutput,
    ) -> Result<(), ApplicationError> {
        self.append_record(SessionRecord::ToolResult { call_id, result })?;
        self.statistics.tool_calls += 1;
        Ok(())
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

    pub(crate) fn start_turn_measurement(&mut self) {
        self.turn_started = Some(Instant::now());
    }

    pub(crate) fn get_turn_started(&self) -> Option<Instant> {
        self.turn_started
    }

    pub(crate) fn finish_turn_measurement(&mut self) {
        if let Some(started) = self.turn_started.take() {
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

    pub(crate) fn has_active_response(&self) -> bool {
        self.active_response.is_some()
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
            content: if self.application_prompt {
                self.prompt.get_system_message(&self.working_directory)
            } else {
                self.prompt.instructions.clone()
            },
            tools: self.prompt.tools.clone(),
            mcp_servers: self.prompt.mcp_servers.clone(),
            tool_definitions: Vec::new(),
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

    pub(crate) fn resolve_context_budget(&mut self, provider: &str, model: &str, budget: u64) {
        if self.provider == provider && self.model.name == model {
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
        let has_conversation = self.history.iter().any(|record| matches!(record, SessionRecord::UserMessage { .. }));
        if !has_conversation && prompt.is_none() {
            return Ok(None);
        }
        let last_response = has_conversation.then(|| self.get_last_response()).flatten();
        if let Some(storage) = &mut self.storage {
            let directory = storage.path.parent().expect("session directory exists");
            let (path, lock_file) = storage::create_session(directory).await.map_err(|error| {
                ApplicationError::Configuration(format!("Failed to create session: {error}"))
            })?;
            storage.path = path;
            storage.lock_file = lock_file;
            storage.saved = false;
        }
        (self.identifier, self.start) = Self::build_identity(self.storage.as_ref());
        self.statistics = Statistics::default();
        if let Some(prompt) = prompt {
            self.prompt = prompt;
            self.clear_history();
        } else {
            self.history.truncate(1);
            self.active_response = None;
        }
        Ok(Some(SessionStart { last_response }))
    }
}
