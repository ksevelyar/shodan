mod llama;
mod openai;
mod responses;

pub(crate) use llama::get_default_definition as default_llama_definition;
pub(crate) use openai::get_default_definition as default_openai_definition;

use std::{
    io::Write,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use futures_util::{Stream, StreamExt};

use crate::events::{Event, EventSender};

#[derive(Debug)]
pub enum ProviderError {
    RecoverableRequest { message: String, cost: Option<f64> },
    NonRecoverableRequest { message: String, cost: Option<f64> },
    Recording(String),
}

impl std::fmt::Display for ProviderError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::RecoverableRequest { message, .. }
            | Self::NonRecoverableRequest { message, .. }
            | Self::Recording(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for ProviderError {}

pub(crate) async fn perform_openai_login(
    state_directory: &Path,
    input: tokio::sync::mpsc::UnboundedReceiver<String>,
    events: &EventSender,
    connection: &ProviderConnection,
    authentication_address: &str,
    clipboard_command: Option<&[String]>,
) -> Result<(), ProviderError> {
    openai::perform_login(
        state_directory,
        input,
        events,
        connection,
        authentication_address,
        clipboard_command,
    )
    .await
    .map_err(|message| ProviderError::NonRecoverableRequest {
        message,
        cost: None,
    })
}

pub(crate) fn default_retry_delays() -> Vec<std::time::Duration> {
    [4, 6, 8, 10, 12]
        .map(std::time::Duration::from_secs)
        .to_vec()
}

pub(crate) async fn stream_response(
    provider: &Provider,
    model: &str,
    thinking_level: Option<crate::models::ThinkingLevel>,
    messages: &[crate::sessions::Message],
    turn: u64,
    event_sender: &EventSender,
    retry_delays: &[std::time::Duration],
) {
    let mut retries = 0;
    loop {
        let result = stream_response_attempt(
            provider,
            model,
            thinking_level,
            messages,
            turn,
            event_sender,
        )
        .await;
        match result {
            Ok(()) => return,
            Err(ProviderError::RecoverableRequest {
                message: explanation,
                cost,
            }) => {
                let Some(&delay) = retry_delays.get(retries) else {
                    let _ = event_sender.send(Event::RetryExhausted {
                        turn,
                        explanation,
                        retries,
                        cost,
                    });
                    return;
                };
                retries += 1;
                let event = Event::RetryScheduled {
                    turn,
                    explanation,
                    delay,
                    retry_number: retries,
                    retry_limit: retry_delays.len(),
                    cost,
                };
                if event_sender.send(event).is_err() {
                    return;
                }
                tokio::time::sleep(delay).await;
            }
            Err(
                error @ (ProviderError::NonRecoverableRequest { .. } | ProviderError::Recording(_)),
            ) => {
                let _ = event_sender.send(Event::ProviderFailed { turn, error });
                return;
            }
        }
    }
}

async fn stream_response_attempt(
    provider: &Provider,
    model: &str,
    thinking_level: Option<crate::models::ThinkingLevel>,
    messages: &[crate::sessions::Message],
    turn: u64,
    event_sender: &EventSender,
) -> Result<(), ProviderError> {
    match &provider.kind {
        ProviderKind::Llama { address } => {
            llama::stream_response(
                &provider.connection,
                address,
                model,
                thinking_level,
                messages,
                turn,
                event_sender,
            )
            .await
        }
        ProviderKind::Openrouter { address } => {
            responses::stream_openrouter_response(
                &provider.connection,
                address,
                model,
                thinking_level,
                messages,
                turn,
                event_sender,
            )
            .await
        }
        ProviderKind::Openai(openai) => {
            openai::stream_response(
                &provider.connection,
                openai,
                model,
                thinking_level,
                messages,
                turn,
                event_sender,
            )
            .await
        }
    }
}

fn build_client(proxy: Option<&reqwest::Url>) -> Result<reqwest::Client, ProviderError> {
    let mut builder = reqwest::Client::builder().no_proxy();
    if let Some(proxy) = proxy {
        let proxy = reqwest::Proxy::all(proxy.clone()).map_err(|error| {
            ProviderError::NonRecoverableRequest {
                message: format!("Failed to initialize provider client: {error}"),
                cost: None,
            }
        })?;
        builder = builder.proxy(proxy);
    }
    builder
        .build()
        .map_err(|error| ProviderError::NonRecoverableRequest {
            message: format!("Failed to initialize provider client: {error}"),
            cost: None,
        })
}

#[derive(Clone)]
pub(crate) enum ProviderSelection {
    Llama {
        address: String,
    },
    Openai {
        address: String,
        authentication_address: String,
    },
    Openrouter {
        address: String,
    },
}

impl ProviderSelection {
    pub fn get_name(&self) -> &'static str {
        match self {
            Self::Llama { .. } => "llama",
            Self::Openai { .. } => "openai",
            Self::Openrouter { .. } => "openrouter",
        }
    }
}

pub(crate) struct ProviderSettings {
    pub state_directory: std::path::PathBuf,
    pub selection: ProviderSelection,
    pub models: Vec<crate::models::Model>,
    pub default_model: String,
    pub model_override: Option<String>,
    pub proxy: Option<reqwest::Url>,
}

#[derive(Clone)]
pub(crate) struct ProviderConnection {
    client: reqwest::Client,
    proxy: Option<reqwest::Url>,
    pub(crate) recording: Option<Arc<Mutex<SessionRecording>>>,
    provider_name: &'static str,
    pub(crate) tools: Vec<serde_json::Value>,
    pub(crate) session_identifier: String,
}

#[derive(Clone)]
pub(crate) struct ModelSelection {
    pub provider: String,
    pub model: String,
}

pub(crate) struct Providers {
    configured: Vec<Provider>,
    pub context_budget: Option<u64>,
    context_budget_generation: u64,
}

impl Providers {
    pub(crate) fn build(
        settings: ProviderSettings,
        other_settings: Vec<ProviderSettings>,
    ) -> Result<Self, crate::application::ApplicationError> {
        let providers = std::iter::once(settings)
            .chain(other_settings)
            .map(build)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| crate::application::ApplicationError::Provider(error.to_string()))?;
        Ok(Self {
            configured: providers,
            context_budget: None,
            context_budget_generation: 0,
        })
    }

    pub(crate) fn provider(&self, selection: &ModelSelection) -> &Provider {
        self.configured
            .iter()
            .find(|provider| provider.get_name() == selection.provider)
            .expect("selected provider is configured")
    }

    pub(crate) fn model(&self, selection: &ModelSelection) -> &crate::models::Model {
        self.provider(selection)
            .models
            .iter()
            .find(|model| model.name == selection.model)
            .expect("selected model is configured")
    }

    pub(crate) fn next_model(&self, selection: &ModelSelection) -> ModelSelection {
        let provider = self.provider(selection);
        let position = provider
            .models
            .iter()
            .position(|model| model.name == selection.model)
            .expect("selected model is configured");
        ModelSelection {
            provider: selection.provider.clone(),
            model: provider.models[(position + 1) % provider.models.len()]
                .name
                .clone(),
        }
    }

    pub(crate) fn selection_for_slot(&self, slot: i64) -> Option<ModelSelection> {
        self.configured.iter().find_map(|provider| {
            provider
                .models
                .iter()
                .find(|model| model.slot == Some(slot))
                .map(|model| ModelSelection {
                    provider: provider.get_name().to_owned(),
                    model: model.name.clone(),
                })
        })
    }

    pub(crate) fn set_recording_directory(&mut self, directory: PathBuf) {
        let recording = Arc::new(Mutex::new(SessionRecording::new(directory)));
        for provider in &mut self.configured {
            provider.connection.recording = Some(recording.clone());
        }
    }

    pub(crate) fn refresh_context_budget(
        &mut self,
        selection: &ModelSelection,
        event_sender: &EventSender,
    ) {
        self.context_budget_generation = self.context_budget_generation.wrapping_add(1);
        self.context_budget = None;
        let generation = self.context_budget_generation;
        let provider = self.provider(selection).clone();
        let model = selection.model.clone();
        let event_sender = event_sender.clone();
        tokio::spawn(async move {
            let budget = fetch_model_context_budget(&provider, &model).await;
            let _ = event_sender.send(Event::ContextBudgetReceived { generation, budget });
        });
    }

    pub(crate) fn update_context_budget(&mut self, generation: u64, budget: Option<u64>) {
        if generation == self.context_budget_generation {
            self.context_budget = budget;
        }
    }
}

pub(crate) fn validate_model_selection(
    settings: &ProviderSettings,
) -> Result<&str, crate::application::ApplicationError> {
    let model = settings
        .model_override
        .as_deref()
        .unwrap_or(&settings.default_model);
    settings
        .models
        .iter()
        .find(|configured_model| configured_model.name == model)
        .map(|model| model.name.as_str())
        .ok_or_else(|| {
            let provider = settings.selection.get_name();
            crate::application::ApplicationError::Configuration(format!(
                "Invalid provider or model selection: model not configured for {provider}: {model}"
            ))
        })
}

#[derive(Clone)]
pub(crate) struct Provider {
    pub models: Vec<crate::models::Model>,
    kind: ProviderKind,
    pub(crate) connection: ProviderConnection,
}

#[derive(Clone)]
enum ProviderKind {
    Llama { address: String },
    Openai(openai::OpenaiProvider),
    Openrouter { address: String },
}

pub(crate) async fn fetch_model_context_budget(provider: &Provider, model: &str) -> Option<u64> {
    match &provider.kind {
        ProviderKind::Openai(_) => Some(openai::CONTEXT_BUDGET),
        ProviderKind::Openrouter { address } => {
            let response = provider
                .connection
                .client
                .get(format!("{address}/v1/models"))
                .send()
                .await
                .ok()?
                .error_for_status()
                .ok()?;
            let metadata: serde_json::Value = response.json().await.ok()?;
            metadata
                .get("data")?
                .as_array()?
                .iter()
                .find(|entry| entry.get("id").and_then(serde_json::Value::as_str) == Some(model))?
                .get("context_length")?
                .as_u64()
                .filter(|budget| *budget > 0)
        }
        ProviderKind::Llama { address } => {
            let mut url = reqwest::Url::parse(&format!("{address}/props")).ok()?;
            url.query_pairs_mut()
                .append_pair("model", model)
                .append_pair("autoload", "false");
            let response = provider
                .connection
                .client
                .get(url)
                .send()
                .await
                .ok()?
                .error_for_status()
                .ok()?;
            let metadata: serde_json::Value = response.json().await.ok()?;
            metadata
                .get("default_generation_settings")?
                .get("n_ctx")?
                .as_u64()
                .filter(|budget| *budget > 0)
        }
    }
}

impl Provider {
    pub(crate) fn get_openai_authentication_address(&self) -> Option<&str> {
        match &self.kind {
            ProviderKind::Openai(provider) => Some(&provider.authentication_address),
            ProviderKind::Llama { .. } | ProviderKind::Openrouter { .. } => None,
        }
    }

    pub(crate) fn get_name(&self) -> &'static str {
        match self.kind {
            ProviderKind::Llama { .. } => "llama",
            ProviderKind::Openai(_) => "openai",
            ProviderKind::Openrouter { .. } => "openrouter",
        }
    }
}

pub(crate) fn build(settings: ProviderSettings) -> Result<Provider, ProviderError> {
    let connection = ProviderConnection {
        client: build_client(settings.proxy.as_ref())?,
        proxy: settings.proxy,
        recording: None,
        provider_name: settings.selection.get_name(),
        tools: Vec::new(),
        session_identifier: String::new(),
    };
    let kind = match settings.selection {
        ProviderSelection::Llama { address } => ProviderKind::Llama { address },
        ProviderSelection::Openrouter { address } => ProviderKind::Openrouter { address },
        ProviderSelection::Openai {
            address,
            authentication_address,
        } => ProviderKind::Openai(openai::OpenaiProvider {
            address,
            authentication_address,
            state_directory: settings.state_directory,
        }),
    };
    Ok(Provider {
        models: settings.models,
        kind,
        connection,
    })
}

struct Recording {
    file: std::fs::File,
    path: std::path::PathBuf,
}

impl Recording {
    fn write_all(&mut self, bytes: &[u8]) -> Result<(), ProviderError> {
        self.file.write_all(bytes).map_err(|error| {
            ProviderError::Recording(format!(
                "Failed to write recording {}: {error}",
                self.path.display()
            ))
        })
    }
}

impl ProviderConnection {
    async fn send(
        &self,
        request: reqwest::RequestBuilder,
    ) -> Result<reqwest::Response, ProviderError> {
        request.send().await.map_err(|error| {
            let message = if self.proxy.is_some() {
                "Request through the configured proxy failed"
            } else {
                "Provider request failed"
            };
            let message = format!("{message}: {error}");
            if error.is_request() {
                ProviderError::RecoverableRequest {
                    message,
                    cost: None,
                }
            } else {
                ProviderError::NonRecoverableRequest {
                    message,
                    cost: None,
                }
            }
        })
    }

    fn record_request(
        &self,
        path: &str,
        request: &serde_json::Value,
    ) -> Result<(Vec<u8>, Option<Recording>), ProviderError> {
        let body =
            serde_json::to_vec(request).map_err(|error| ProviderError::NonRecoverableRequest {
                message: format!("Cannot serialize provider request: {error}"),
                cost: None,
            })?;
        let Some(recording) = &self.recording else {
            return Ok((body, None));
        };
        let mut recording = recording.lock().expect("session recording is available");
        let sequence = recording.next_sequence()?;
        let provider_name = if self.provider_name == "llama" {
            "llama.cpp"
        } else {
            self.provider_name
        };
        let directory = recording
            .directory
            .join(provider_name)
            .join(path.trim_matches('/').replace('/', "-"));
        std::fs::create_dir_all(&directory).map_err(|error| {
            ProviderError::Recording(format!(
                "Failed to create recording directory {}: {error}",
                directory.display()
            ))
        })?;
        let request_path = directory.join(format!("{sequence:04}.request.json"));
        let response_path = directory.join(format!("{sequence:04}.response.txt"));
        let mut request_file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&request_path)
            .map_err(|error| {
                ProviderError::Recording(format!(
                    "Failed to create recording {}: {error}",
                    request_path.display()
                ))
            })?;
        request_file.write_all(&body).map_err(|error| {
            ProviderError::Recording(format!(
                "Failed to write recording {}: {error}",
                request_path.display()
            ))
        })?;
        let file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&response_path)
            .map_err(|error| {
                ProviderError::Recording(format!(
                    "Failed to create recording {}: {error}",
                    response_path.display()
                ))
            })?;
        Ok((
            body,
            Some(Recording {
                file,
                path: response_path,
            }),
        ))
    }

    async fn record_error_response(
        response: reqwest::Response,
        recording: Option<Recording>,
    ) -> Result<(), ProviderError> {
        if recording.is_some() {
            let mut chunks = Self::record_stream(response, recording);
            while let Some(chunk) = chunks.next().await {
                chunk?;
            }
        }
        Ok(())
    }

    fn record_stream(
        response: reqwest::Response,
        mut recording: Option<Recording>,
    ) -> impl Stream<Item = Result<impl AsRef<[u8]> + use<>, ProviderError>> + use<> {
        response.bytes_stream().map(move |chunk| {
            let chunk = chunk.map_err(|error| ProviderError::RecoverableRequest {
                message: format!("Failed to read provider response: {error}"),
                cost: None,
            })?;
            if let Some(recording) = &mut recording {
                recording.write_all(&chunk)?;
            }
            Ok(chunk)
        })
    }
}

pub(crate) struct SessionRecording {
    pub(crate) directory: PathBuf,
    sequence: Option<u64>,
}

impl SessionRecording {
    pub(crate) fn new(directory: PathBuf) -> Self {
        Self {
            directory,
            sequence: None,
        }
    }

    fn next_sequence(&mut self) -> Result<u64, ProviderError> {
        let previous = match self.sequence {
            Some(sequence) => sequence,
            None => find_latest_sequence(&self.directory).map_err(|error| {
                ProviderError::Recording(format!(
                    "Failed to inspect recording directory {}: {error}",
                    self.directory.display()
                ))
            })?,
        };
        let sequence = previous
            .checked_add(1)
            .ok_or_else(|| ProviderError::Recording("Recording sequence exhausted".to_owned()))?;
        self.sequence = Some(sequence);
        Ok(sequence)
    }
}

fn find_latest_sequence(directory: &Path) -> std::io::Result<u64> {
    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(error),
    };
    let mut latest = 0;
    for entry in entries {
        let entry = entry?;
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            latest = latest.max(find_latest_sequence(&entry.path())?);
        } else if file_type.is_file() {
            let name = entry.file_name();
            if let Some(sequence) = name
                .to_str()
                .and_then(|name| name.strip_suffix(".request.json"))
                .and_then(|number| number.parse::<u64>().ok())
            {
                latest = latest.max(sequence);
            }
        }
    }
    Ok(latest)
}
