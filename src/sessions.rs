mod storage;

use crate::{
    application::ApplicationError,
    models::Model,
    providers::{self, Provider, ProviderSettings},
    settings::load_system_prompt,
    tools::{ResultPart, ToolCall, ToolOutput},
};

const CONTEXT_NAMES: [&str; 4] = ["read", "edit", "review", "blank"];

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) enum Message {
    System(String),
    User(String),
    Model {
        content: String,
        thinking: String,
        tool_calls: Vec<ToolCall>,
        provider_items: Vec<serde_json::Value>,
        aborted: bool,
    },
    ToolResult {
        call_id: String,
        result: Result<ToolResult, String>,
    },
    FailedResponse(String),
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
}

pub(crate) struct Session {
    pub provider: Provider,
    other_providers: Vec<Provider>,
    pub messages: Vec<Message>,
    pub statistics: Statistics,
    pub turn: u64,
    pub turn_start: usize,
    selected_model_position: usize,
    context_position: usize,
    home_directory: std::path::PathBuf,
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
    ) -> Result<Self, ApplicationError> {
        let selected_model_position = Self::select_model_position(&settings)?;
        let record = settings.record;
        let home_directory = settings.home_directory.clone();
        let provider = providers::build(settings)?;
        let other_providers = other_provider_settings
            .into_iter()
            .map(providers::build)
            .collect::<Result<Vec<_>, _>>()?;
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
            turn: 0,
            turn_start: 0,
            selected_model_position,
            context_position: 0,
            home_directory,
            storage_path: session_path,
            lock_file,
            saved,
        };
        if record {
            session.reset_recording();
        }
        if let Some(snapshot) = snapshot {
            session.context_position = CONTEXT_NAMES
                .iter()
                .position(|context| *context == snapshot.context)
                .ok_or_else(|| {
                    ApplicationError::Configuration(format!(
                        "Unknown session context: {}",
                        snapshot.context
                    ))
                })?;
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

    pub(crate) fn get_recording_directory(&self) -> std::path::PathBuf {
        std::path::Path::new("recordings").join(
            self.storage_path
                .file_stem()
                .expect("session has an identifier"),
        )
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
            context: self.get_context_name().to_owned(),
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

    pub(crate) fn clear_messages(&mut self) {
        self.messages = vec![Message::System(load_system_prompt(
            &self.home_directory,
            self.get_context_name(),
        ))];
        self.turn_start = 0;
    }

    pub(crate) fn get_context_name(&self) -> &'static str {
        CONTEXT_NAMES[self.context_position]
    }

    pub(crate) async fn cycle_context(
        &mut self,
        new_session: bool,
    ) -> Result<(), ApplicationError> {
        let new_storage = if new_session {
            let directory = self
                .storage_path
                .parent()
                .expect("session directory exists");
            Some(storage::create_session(directory).await.map_err(|error| {
                ApplicationError::Configuration(format!("Failed to create session: {error}"))
            })?)
        } else {
            None
        };
        self.context_position = (self.context_position + 1) % CONTEXT_NAMES.len();
        if !new_session {
            let prompt = load_system_prompt(&self.home_directory, self.get_context_name());
            if let Some(message) = self.messages.first_mut() {
                *message = Message::System(prompt);
            }
            return Ok(());
        }
        let last_response = self
            .messages
            .iter()
            .rev()
            .find_map(|message| match message {
                Message::Model {
                    content,
                    aborted: false,
                    tool_calls,
                    ..
                } if tool_calls.is_empty() && !content.is_empty() => Some(content.clone()),
                _ => None,
            });
        let (storage_path, lock_file) = new_storage.expect("new session has storage");
        self.storage_path = storage_path;
        self.lock_file = lock_file;
        self.saved = false;
        if self.provider.connection.recording.is_some() {
            self.reset_recording();
        }
        self.statistics = Statistics::default();
        self.clear_messages();
        if let Some(content) = last_response {
            self.messages.push(Message::Model {
                content,
                thinking: String::new(),
                tool_calls: Vec::new(),
                provider_items: Vec::new(),
                aborted: false,
            });
        }
        Ok(())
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
