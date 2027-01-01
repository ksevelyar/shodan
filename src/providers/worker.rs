use std::{path::PathBuf, time::Duration};

use tokio::{
    sync::mpsc,
    task::{AbortHandle, JoinHandle, JoinSet},
    time::Instant,
};

use super::{Provider, ProviderError, Providers, ResponseRequest, request_response};
use crate::{
    agent::{ApplicationError, ApplicationEvent, ApplicationEventSender, ProviderEvent},
    sessions::SessionRecord,
};

const RETRY_DELAYS: [Duration; 5] = [
    Duration::from_secs(4),
    Duration::from_secs(6),
    Duration::from_secs(8),
    Duration::from_secs(10),
    Duration::from_secs(12),
];

pub(crate) struct ModelRequest {
    pub provider: String,
    pub model: crate::providers::Model,
    pub history: Vec<SessionRecord>,
    pub session_identifier: String,
    pub id: u64,
}

pub(crate) enum Command {
    Request(ModelRequest),
    Cancel,
    ContextBudget { provider: String, model: String },
}

pub(crate) struct ProviderWorker {
    commands: mpsc::UnboundedSender<Command>,
    task: JoinHandle<()>,
}

impl ProviderWorker {
    pub(crate) fn start(
        providers: Providers,
        recordings_root: Option<PathBuf>,
        events: ApplicationEventSender,
    ) -> Self {
        let (commands, receiver) = mpsc::unbounded_channel();
        let state = State {
            providers,
            recordings_root,
            recording_session: None,
            tasks: JoinSet::new(),
            activity: None,
            events,
        };
        let task = tokio::spawn(run(receiver, state));
        Self { commands, task }
    }

    pub(crate) fn send(&self, command: Command) -> Result<(), ApplicationError> {
        self.commands.send(command).map_err(|_| {
            ApplicationError::Provider("Provider worker stopped unexpectedly".to_owned())
        })
    }
}

impl Drop for ProviderWorker {
    fn drop(&mut self) {
        self.task.abort();
    }
}

struct State {
    providers: Providers,
    recordings_root: Option<PathBuf>,
    recording_session: Option<String>,
    tasks: JoinSet<()>,
    activity: Option<AbortHandle>,
    events: ApplicationEventSender,
}

async fn run(mut commands: mpsc::UnboundedReceiver<Command>, mut state: State) {
    loop {
        tokio::select! {
            () = state.complete_next_task(), if !state.tasks.is_empty() => {}
            command = commands.recv() => {
                let Some(command) = command else { return };
                match command {
                    Command::Request(request) => state.handle_request(request),
                    Command::Cancel => state.abort_activity(),
                    Command::ContextBudget { provider, model } => state.handle_context_budget(provider, model),
                }
            }
        }
    }
}

impl State {
    async fn complete_next_task(&mut self) {
        if let Some(Err(error)) = self.tasks.join_next().await
            && error.is_panic()
        {
            std::panic::resume_unwind(error.into_panic());
        }
    }

    fn handle_request(&mut self, request: ModelRequest) {
        self.abort_activity();
        if let Some(root) = &self.recordings_root
            && self.recording_session.as_deref() != Some(&request.session_identifier)
        {
            self.providers
                .set_recording_directory(root.join(&request.session_identifier));
            self.recording_session = Some(request.session_identifier.clone());
        }
        let Some(provider) = self.providers.provider(&request.provider).cloned() else {
            let _ = self
                .events
                .send(ApplicationEvent::Provider(ProviderEvent::RequestFailed {
                    id: request.id,
                    error: ProviderError::NonRecoverableRequest {
                        message: format!("Provider {} is not configured", request.provider),
                        cost: None,
                    },
                }));
            return;
        };

        let app_events = self.events.clone();
        let task = self.tasks.spawn(async move {
            if let Some(event) = stream_response(&provider, &request, &app_events).await {
                let _ = app_events.send(ApplicationEvent::Provider(event));
            }
        });
        self.activity = Some(task);
    }

    fn handle_context_budget(&mut self, provider_name: String, model: String) {
        let Some(provider) = self.providers.provider(&provider_name).cloned() else {
            return;
        };
        let app_events = self.events.clone();
        self.tasks.spawn(async move {
            if let Some(budget) = provider.fetch_context_budget(&model).await {
                let _ =
                    app_events.send(ApplicationEvent::Provider(ProviderEvent::ContextResolved {
                        provider: provider_name,
                        model,
                        budget,
                    }));
            }
        });
    }

    fn abort_activity(&mut self) {
        if let Some(task) = self.activity.take() {
            task.abort();
        }
    }
}

async fn stream_response(
    provider: &Provider,
    request: &ModelRequest,
    events: &ApplicationEventSender,
) -> Option<ProviderEvent> {
    let response_request = ResponseRequest {
        provider: &request.provider,
        model: &request.model.name,
        thinking_level: request.model.thinking_level,
        history: &request.history,
        session_identifier: &request.session_identifier,
        id: request.id,
    };
    let mut retries = 0;
    loop {
        match request_response(provider, &response_request, events).await {
            Ok(response) => return Some(response),
            Err(ProviderError::RecoverableRequest { message, cost }) => {
                let Some(&delay) = RETRY_DELAYS.get(retries) else {
                    return Some(ProviderEvent::RetriesExhausted {
                        id: request.id,
                        explanation: message,
                        retries,
                        cost,
                    });
                };
                retries += 1;
                let deadline = Instant::now() + delay;
                let event = ProviderEvent::RetryScheduled {
                    id: request.id,
                    explanation: message,
                    delay,
                    retry_number: retries,
                    retry_limit: RETRY_DELAYS.len(),
                    cost,
                };
                if events.send(ApplicationEvent::Provider(event)).is_err() {
                    return None;
                }
                tokio::time::sleep_until(deadline).await;
            }
            Err(error) => {
                return Some(ProviderEvent::RequestFailed {
                    id: request.id,
                    error,
                });
            }
        }
    }
}
