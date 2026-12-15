mod llama;
mod openai;
mod openrouter;
mod responses;

pub(crate) use llama::get_default_definition as default_llama_definition;
pub(crate) use openai::get_default_definition as default_openai_definition;

use std::{
    io::Write,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use futures_util::{Stream, StreamExt};

use crate::application::{ApplicationEvent, ApplicationEventSender};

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

pub(crate) struct Login {
    input: tokio::sync::mpsc::UnboundedSender<String>,
    task: tokio::task::JoinHandle<()>,
}

impl Login {
    pub(crate) fn submit_input(&self, input: String) {
        let _ = self.input.send(input);
    }
}

impl Drop for Login {
    fn drop(&mut self) {
        self.task.abort();
    }
}

pub(crate) fn start_openai_login(
    provider: &Provider,
    state_directory: &Path,
    event_sender: &ApplicationEventSender,
    clipboard_command: Option<&[String]>,
) -> Login {
    let (sender, input) = tokio::sync::mpsc::unbounded_channel();
    let state_directory = state_directory.to_owned();
    let event_sender = event_sender.clone();
    let connection = provider.connection.clone();
    let authentication_address = provider
        .get_openai_authentication_address()
        .expect("OpenAI login selects the OpenAI provider")
        .to_owned();
    let clipboard_command = clipboard_command.map(<[String]>::to_vec);
    let task = tokio::spawn(async move {
        let result = perform_openai_login(
            &state_directory,
            input,
            &event_sender,
            &connection,
            &authentication_address,
            clipboard_command.as_deref(),
        )
        .await;
        let event = match result {
            Ok(()) => ApplicationEvent::ProviderLoginSucceeded,
            Err(error) => ApplicationEvent::ProviderLoginFailed(error.to_string()),
        };
        let _ = event_sender.send(event);
    });
    Login {
        input: sender,
        task,
    }
}

async fn perform_openai_login(
    state_directory: &Path,
    input: tokio::sync::mpsc::UnboundedReceiver<String>,
    events: &ApplicationEventSender,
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

pub(crate) struct ResponseRequest<'a> {
    pub model: &'a str,
    pub thinking_level: Option<crate::settings::ThinkingLevel>,
    pub messages: &'a [crate::sessions::Message],
    pub tools: &'a [serde_json::Value],
    pub session_identifier: &'a str,
    pub turn: u64,
}

pub(crate) async fn stream_response(
    provider: &Provider,
    request: &ResponseRequest<'_>,
    event_sender: &ApplicationEventSender,
    retry_delays: &[std::time::Duration],
) {
    let turn = request.turn;
    let mut retries = 0;
    loop {
        let result = request_response(provider, request, event_sender).await;
        match result {
            Ok(()) => return,
            Err(ProviderError::RecoverableRequest {
                message: explanation,
                cost,
            }) => {
                let Some(&delay) = retry_delays.get(retries) else {
                    let _ = event_sender.send(ApplicationEvent::ModelRetriesExhausted {
                        turn,
                        explanation,
                        retries,
                        cost,
                    });
                    return;
                };
                retries += 1;
                let deadline = tokio::time::Instant::now() + delay;
                let event = ApplicationEvent::ModelRetryScheduled {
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
                tokio::time::sleep_until(deadline).await;
            }
            Err(
                error @ (ProviderError::NonRecoverableRequest { .. } | ProviderError::Recording(_)),
            ) => {
                let _ = event_sender.send(ApplicationEvent::ModelRequestFailed { turn, error });
                return;
            }
        }
    }
}

async fn request_response(
    provider: &Provider,
    request: &ResponseRequest<'_>,
    event_sender: &ApplicationEventSender,
) -> Result<(), ProviderError> {
    let http_request = provider.prepare_request(request).await?;
    let http_response = provider.connection.send_request(http_request).await?;
    provider
        .stream_events(http_response, request.turn, event_sender)
        .await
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
        api_key: Option<String>,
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
    pub models: Vec<crate::settings::Model>,
    pub proxy: Option<reqwest::Url>,
}

#[derive(Clone)]
pub(crate) struct ProviderConnection {
    client: reqwest::Client,
    proxy: Option<reqwest::Url>,
    pub(crate) recording: Option<Arc<Mutex<SessionRecording>>>,
    provider_name: &'static str,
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

    pub(crate) fn model(&self, selection: &ModelSelection) -> &crate::settings::Model {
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

    pub(crate) fn set_recording_directory(&mut self, directory: PathBuf) {
        let recording = Arc::new(Mutex::new(SessionRecording::new(directory)));
        for provider in &mut self.configured {
            provider.connection.recording = Some(recording.clone());
        }
    }

    pub(crate) fn refresh_context_budget(
        &mut self,
        selection: &ModelSelection,
        event_sender: &ApplicationEventSender,
    ) {
        self.context_budget_generation = self.context_budget_generation.wrapping_add(1);
        self.context_budget = None;
        let generation = self.context_budget_generation;
        let provider = self.provider(selection).clone();
        let model = selection.model.clone();
        let event_sender = event_sender.clone();
        tokio::spawn(async move {
            if let Some(budget) = fetch_model_context_budget(&provider, &model).await {
                let _ = event_sender
                    .send(ApplicationEvent::ModelContextResolved { generation, budget });
            }
        });
    }

    pub(crate) fn update_context_budget(&mut self, generation: u64, budget: u64) {
        if generation == self.context_budget_generation {
            self.context_budget = Some(budget);
        }
    }
}

#[derive(Clone)]
pub(crate) struct Provider {
    pub models: Vec<crate::settings::Model>,
    kind: ProviderKind,
    pub(crate) connection: ProviderConnection,
}

#[derive(Clone)]
enum ProviderKind {
    Llama(llama::LlamaProvider),
    Openai(openai::OpenaiProvider),
    Openrouter(openrouter::OpenrouterProvider),
}

pub(crate) async fn fetch_model_context_budget(provider: &Provider, model: &str) -> Option<u64> {
    match &provider.kind {
        ProviderKind::Openai(_) => Some(openai::CONTEXT_BUDGET),
        ProviderKind::Openrouter(openrouter) => {
            openrouter
                .fetch_context_budget(&provider.connection, model)
                .await
        }
        ProviderKind::Llama(llama) => {
            llama
                .fetch_context_budget(&provider.connection, model)
                .await
        }
    }
}

impl Provider {
    async fn prepare_request(
        &self,
        request: &ResponseRequest<'_>,
    ) -> Result<HttpRequest, ProviderError> {
        match &self.kind {
            ProviderKind::Llama(provider) => {
                Ok(provider.prepare_request(&self.connection, request))
            }
            ProviderKind::Openai(provider) => {
                openai::prepare_request(&self.connection, provider, request).await
            }
            ProviderKind::Openrouter(provider) => {
                provider.prepare_request(&self.connection, request)
            }
        }
    }

    async fn stream_events(
        &self,
        response: HttpResponse,
        turn: u64,
        event_sender: &ApplicationEventSender,
    ) -> Result<(), ProviderError> {
        match &self.kind {
            ProviderKind::Llama(provider) => {
                responses::stream_events(response, provider, turn, event_sender).await
            }
            ProviderKind::Openai(provider) => {
                responses::stream_events(response, provider, turn, event_sender).await
            }
            ProviderKind::Openrouter(provider) => {
                responses::stream_events(response, provider, turn, event_sender).await
            }
        }
    }

    pub(crate) fn get_openai_authentication_address(&self) -> Option<&str> {
        match &self.kind {
            ProviderKind::Openai(provider) => Some(&provider.authentication_address),
            ProviderKind::Llama(_) | ProviderKind::Openrouter(_) => None,
        }
    }

    pub(crate) fn get_name(&self) -> &'static str {
        match self.kind {
            ProviderKind::Llama(_) => "llama",
            ProviderKind::Openai(_) => "openai",
            ProviderKind::Openrouter(_) => "openrouter",
        }
    }
}

pub(crate) fn build(settings: ProviderSettings) -> Result<Provider, ProviderError> {
    let connection = ProviderConnection {
        client: build_client(settings.proxy.as_ref())?,
        proxy: settings.proxy,
        recording: None,
        provider_name: settings.selection.get_name(),
    };
    let kind = match settings.selection {
        ProviderSelection::Llama { address } => {
            ProviderKind::Llama(llama::LlamaProvider { address })
        }
        ProviderSelection::Openrouter { address, api_key } => {
            ProviderKind::Openrouter(openrouter::OpenrouterProvider { address, api_key })
        }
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

struct HttpRequest {
    builder: reqwest::RequestBuilder,
    path: &'static str,
    body: serde_json::Value,
}

struct HttpResponse {
    response: reqwest::Response,
    recording: Option<Recording>,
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
    async fn send_request(&self, request: HttpRequest) -> Result<HttpResponse, ProviderError> {
        let (body, recording) = self.record_request(request.path, &request.body)?;
        let response = self.send(request.builder.body(body)).await?;
        Ok(HttpResponse {
            response,
            recording,
        })
    }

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
        let directory = recording
            .directory
            .join(self.provider_name)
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
