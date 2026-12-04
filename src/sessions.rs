mod storage;

use crate::{
    application::ApplicationError,
    models::Model,
    providers::{self, Provider, ProviderSettings},
    system_prompts::{SystemPrompt, SystemPrompts},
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
            ToolOutput::Parts { successful, .. } => *successful,
            _ => true,
        };
        let (parts, presentation) = match output {
            ToolOutput::Text { content } => {
                (vec![ResultPart::Text(content)], ToolPresentation::Standard)
            }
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

pub(crate) struct Session {
    pub provider: Provider,
    other_providers: Vec<Provider>,
    pub messages: Vec<Message>,
    pub statistics: Statistics,
    pub context_budget: Option<u64>,
    context_budget_generation: u64,
    pub turn: u64,
    request_start: usize,
    selected_model_position: usize,
    prompt_position: usize,
    system_prompts: SystemPrompts,
    storage_path: std::path::PathBuf,
    lock_file: std::fs::File,
    saved: bool,
}

pub(crate) struct SelectedSession {
    path: std::path::PathBuf,
    lock_file: std::fs::File,
    snapshot: storage::SessionSnapshot,
}

impl SelectedSession {
    pub(crate) fn get_selection(&self) -> (&str, &str) {
        (&self.snapshot.provider, &self.snapshot.model)
    }
}

impl Session {
    pub(crate) async fn build(
        settings: ProviderSettings,
        selected_session: Option<SelectedSession>,
        other_provider_settings: Vec<ProviderSettings>,
        system_prompts: SystemPrompts,
        selected_prompt: Option<String>,
    ) -> Result<Self, ApplicationError> {
        let selected_model_position = Self::select_model_position(&settings)?;
        let record = settings.record;
        let home_directory = settings.home_directory.clone();
        let provider = providers::build(settings)
            .map_err(|error| ApplicationError::Provider(error.to_string()))?;
        let other_providers = other_provider_settings
            .into_iter()
            .map(providers::build)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| ApplicationError::Provider(error.to_string()))?;
        let directory = storage::get_directory(&home_directory).map_err(|error| {
            ApplicationError::Configuration(format!("Failed to locate sessions: {error}"))
        })?;
        let saved = selected_session.is_some();
        let (session_path, lock_file, snapshot) = if let Some(selected) = selected_session {
            (selected.path, selected.lock_file, Some(selected.snapshot))
        } else {
            let (path, lock_file) = storage::create_session(&directory).await.map_err(|error| {
                ApplicationError::Configuration(format!("Failed to create session: {error}"))
            })?;
            (path, lock_file, None)
        };
        let mut session = Self {
            provider,
            other_providers,
            messages: Vec::new(),
            statistics: Statistics::default(),
            context_budget: None,
            context_budget_generation: 0,
            turn: 0,
            request_start: 0,
            selected_model_position,
            prompt_position: selected_prompt
                .as_deref()
                .and_then(|name| system_prompts.get_position(name))
                .unwrap_or(0),
            system_prompts,
            storage_path: session_path,
            lock_file,
            saved,
        };
        if record {
            session.reset_recording();
        }
        if let Some(snapshot) = snapshot {
            session.prompt_position = session
                .system_prompts
                .get_position(&snapshot.system_prompt)
                .unwrap_or_else(|| session.system_prompts.get_blank_position());
            if session.provider.get_name() != snapshot.provider {
                return Err(ApplicationError::Configuration(format!(
                    "Session requires provider {}",
                    snapshot.provider
                )));
            }
            session.selected_model_position = session
                .provider
                .models
                .iter()
                .position(|model| model.name == snapshot.model)
                .ok_or_else(|| {
                    ApplicationError::Configuration(format!(
                        "Session model is not configured: {}",
                        snapshot.model
                    ))
                })?;
            session.messages = snapshot.messages;
            session.statistics = snapshot.statistics;
        } else {
            session.clear_messages();
        }
        Ok(session)
    }

    pub(crate) fn refresh_context_budget(&mut self, event_sender: &crate::events::EventSender) {
        self.context_budget_generation = self.context_budget_generation.wrapping_add(1);
        self.context_budget = None;
        let generation = self.context_budget_generation;
        let provider = self.provider.clone();
        let model = self.get_selected_model().name.clone();
        let event_sender = event_sender.clone();
        tokio::spawn(async move {
            let budget = providers::fetch_model_context_budget(&provider, &model).await;
            let _ = event_sender
                .send(crate::events::Event::ContextBudgetReceived { generation, budget });
        });
    }

    pub(crate) fn update_context_budget(&mut self, generation: u64, budget: Option<u64>) {
        if generation == self.context_budget_generation {
            self.context_budget = budget;
        }
    }

    pub(crate) fn get_identifier(&self) -> &str {
        self.storage_path
            .file_stem()
            .and_then(|identifier| identifier.to_str())
            .expect("session has a valid identifier")
    }

    pub(crate) fn get_recording_directory(&self) -> std::path::PathBuf {
        std::path::Path::new("recordings").join(self.get_identifier())
    }

    fn reset_recording(&mut self) {
        let recording = std::sync::Arc::new(std::sync::Mutex::new(
            providers::SessionRecording::new(self.get_recording_directory()),
        ));
        self.provider.connection.recording = Some(recording.clone());
        for provider in &mut self.other_providers {
            provider.connection.recording = Some(recording.clone());
        }
    }

    pub(crate) fn save(&mut self, create: bool) -> Result<(), ApplicationError> {
        if !self.saved && !create {
            return Ok(());
        }
        let snapshot = storage::SessionSnapshot {
            system_prompt: self.get_prompt().name.clone(),
            model: self.get_selected_model().name.clone(),
            provider: self.provider.get_name().to_owned(),
            messages: self.messages.clone(),
            statistics: self.statistics.clone(),
        };
        storage::write_session(&self.storage_path, &snapshot).map_err(|error| {
            ApplicationError::Output(format!(
                "Failed to save session {}: {error}",
                self.storage_path.display()
            ))
        })?;
        self.saved = true;
        Ok(())
    }

    pub(crate) fn select_saved_session(
        home_directory: &std::path::Path,
        number: usize,
    ) -> Result<SelectedSession, ApplicationError> {
        let directory = storage::get_directory(home_directory).map_err(|error| {
            ApplicationError::Configuration(format!("Failed to locate sessions: {error}"))
        })?;
        let path = storage::select_session(&directory, number).map_err(|error| {
            ApplicationError::Configuration(format!("Failed to select session: {error}"))
        })?;
        let lock_file = storage::lock_session(&path).map_err(|error| {
            ApplicationError::Configuration(format!("Failed to lock session: {error}"))
        })?;
        let snapshot = storage::read_session(&path).map_err(|error| {
            ApplicationError::Configuration(format!(
                "Failed to read session {}: {error}",
                path.display()
            ))
        })?;
        Ok(SelectedSession {
            path,
            lock_file,
            snapshot,
        })
    }

    pub(crate) fn select_model_position(
        settings: &ProviderSettings,
    ) -> Result<usize, ApplicationError> {
        let model = settings
            .model_override
            .as_deref()
            .unwrap_or(&settings.default_model);
        settings
            .models
            .iter()
            .position(|configured_model| configured_model.name == model)
            .ok_or_else(|| {
                let provider = settings.selection.get_name();
                ApplicationError::Configuration(format!(
                    "Invalid provider or model selection: model not configured for {provider}: {model}"
                ))
            })
    }

    pub(crate) fn prepare_user_request(
        &mut self,
        content: String,
    ) -> Result<Vec<Message>, ApplicationError> {
        self.turn = self.turn.wrapping_add(1);
        self.messages.push(Message::User(content));
        self.save(true)?;
        self.request_start = self.messages.len();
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
        self.messages.push(Message::ToolResult {
            call_id,
            result: result.map(Into::into),
        });
        self.request_start = self.messages.len();
        self.save(false)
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

    pub(crate) fn mark_response_failed(&mut self) {
        let (thinking, content) = self.take_partial_response();
        if !thinking.is_empty() || !content.is_empty() {
            self.messages.push(Message::InterruptedModelResponse {
                content,
                thinking: thinking.trim_end_matches('\n').to_owned(),
            });
        }
    }

    pub(crate) fn schedule_retry(
        &mut self,
        explanation: &str,
        delay: std::time::Duration,
        retry_number: usize,
        retry_limit: usize,
    ) -> Result<(), ApplicationError> {
        self.mark_response_failed();
        self.messages.push(Message::ApplicationError(format!(
            "Request failed: {explanation} Retrying in {} seconds (retry {retry_number} of {retry_limit}).",
            delay.as_secs()
        )));
        self.save(false)?;
        self.append_model_message();
        Ok(())
    }

    pub(crate) fn finish_exhausted_request(
        &mut self,
        explanation: &str,
        retries: usize,
    ) -> Result<String, ApplicationError> {
        self.mark_response_failed();
        let message = format!("Request failed after {retries} retries: {explanation}");
        self.messages
            .push(Message::ApplicationError(message.clone()));
        self.save(false)?;
        Ok(message)
    }

    pub(crate) fn complete_response(
        &mut self,
        prompt_tokens: u64,
        completion_tokens: u64,
        cached_tokens: u64,
        response_time: Option<std::time::Duration>,
    ) -> Option<Vec<ToolCall>> {
        let current_request = self.messages.split_off(self.request_start);
        self.messages.extend(
            current_request
                .into_iter()
                .filter(|message| !matches!(message, Message::InterruptedModelResponse { .. })),
        );
        self.statistics.context_usage = Some(prompt_tokens.saturating_add(completion_tokens));
        self.statistics.prompt_tokens += prompt_tokens;
        self.statistics.cached_tokens += cached_tokens;
        self.statistics.completion_tokens += completion_tokens;
        let Some(Message::ModelResponse { tool_calls, .. }) = self.messages.last() else {
            return None;
        };
        let tool_calls = tool_calls.clone();
        if tool_calls.is_empty() {
            self.statistics.response_time = response_time;
        } else {
            self.request_start = self.messages.len();
        }
        Some(tool_calls)
    }

    pub(crate) fn mark_response_aborted(&mut self) {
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
                self.messages
                    .extend(
                        interrupted_calls
                            .into_iter()
                            .map(|call_id| Message::ToolResult {
                                call_id,
                                result: Err(
                                    "The tool call was interrupted. Side effects are unknown."
                                        .to_owned(),
                                ),
                            }),
                    );
                return;
            }
        }
        let (partial_thinking, partial_response) = self.take_partial_response();
        self.messages.push(Message::InterruptedModelResponse {
            content: partial_response,
            thinking: partial_thinking.trim_end_matches('\n').to_owned(),
        });
        self.messages
            .push(Message::ApplicationError("Request was aborted".to_owned()));
    }

    pub(crate) fn clear_messages(&mut self) {
        self.messages = vec![Message::System(self.get_prompt().get_system_message())];
        self.request_start = 0;
    }

    pub(crate) fn get_prompt(&self) -> &SystemPrompt {
        self.system_prompts.get(self.prompt_position)
    }

    pub(crate) async fn cycle_prompt(&mut self) -> Result<Option<String>, ApplicationError> {
        let directory = self
            .storage_path
            .parent()
            .expect("session directory exists");
        let (storage_path, lock_file) =
            storage::create_session(directory).await.map_err(|error| {
                ApplicationError::Configuration(format!("Failed to create session: {error}"))
            })?;
        let last_response = self
            .messages
            .iter()
            .rev()
            .find_map(|message| match message {
                Message::ModelResponse {
                    content,
                    tool_calls,
                    ..
                } if tool_calls.is_empty() && !content.is_empty() => Some(content.clone()),
                _ => None,
            });
        self.prompt_position = self.system_prompts.get_next_position(self.prompt_position);
        self.storage_path = storage_path;
        self.lock_file = lock_file;
        self.saved = false;
        if self.provider.connection.recording.is_some() {
            self.reset_recording();
        }
        self.statistics = Statistics::default();
        self.clear_messages();
        Ok(last_response)
    }

    pub(crate) fn get_selected_model(&self) -> &Model {
        &self.provider.models[self.selected_model_position]
    }

    pub(crate) fn current_selection(&self) -> (String, usize) {
        (
            self.provider.get_name().to_owned(),
            self.selected_model_position,
        )
    }

    pub(crate) fn next_selection(&self, selection: &(String, usize)) -> (String, usize) {
        let provider = std::iter::once(&self.provider)
            .chain(&self.other_providers)
            .find(|provider| provider.get_name() == selection.0)
            .expect("selected provider exists");
        (
            selection.0.clone(),
            (selection.1 + 1) % provider.models.len(),
        )
    }

    pub(crate) fn selection_for_slot(&self, slot: i64) -> Option<(String, usize)> {
        std::iter::once(&self.provider)
            .chain(&self.other_providers)
            .find_map(|provider| {
                provider
                    .models
                    .iter()
                    .position(|model| model.slot == Some(slot))
                    .map(|position| (provider.get_name().to_owned(), position))
            })
    }

    pub(crate) fn select_model(&mut self, selection: &(String, usize)) {
        if self.provider.get_name() != selection.0 {
            let position = self
                .other_providers
                .iter()
                .position(|provider| provider.get_name() == selection.0)
                .expect("selected provider exists");
            std::mem::swap(&mut self.provider, &mut self.other_providers[position]);
        }
        self.selected_model_position = selection.1;
    }
}
