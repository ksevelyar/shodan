use std::{path::PathBuf, time::Duration};

use tokio::{
    sync::mpsc,
    task::{AbortHandle, JoinError, JoinHandle, JoinSet},
    time::Instant,
};

use super::{
    ModelSelection, Provider, ProviderError, Providers, ResponseRequest, perform_openai_login,
    request_response,
};
use crate::{
    application::{ApplicationError, ApplicationEvent, ApplicationEventSender, ProviderEvent},
    sessions::Message,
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
    pub model: String,
    pub messages: Vec<Message>,
    pub tools: Vec<serde_json::Value>,
    pub session_identifier: String,
    pub id: u64,
}

pub(crate) enum Command {
    Request(ModelRequest),
    Cancel,
    ContextBudget(ModelSelection),
    SetRecordingDirectory(PathBuf),
    Login {
        state_directory: PathBuf,
        clipboard_command: Option<Vec<String>>,
    },
    LoginInput(String),
}

enum Activity {
    Response {
        task: AbortHandle,
    },
    Login {
        input: mpsc::UnboundedSender<String>,
        task: AbortHandle,
    },
}

pub(crate) struct ProviderWorker {
    commands: mpsc::UnboundedSender<Command>,
    task: JoinHandle<()>,
}

impl ProviderWorker {
    pub(crate) fn start(providers: Providers, events: ApplicationEventSender) -> Self {
        let (commands, receiver) = mpsc::unbounded_channel();
        let task = tokio::spawn(run(providers, receiver, events));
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

async fn run(
    mut providers: Providers,
    mut commands: mpsc::UnboundedReceiver<Command>,
    events: ApplicationEventSender,
) {
    let mut tasks = JoinSet::new();
    let mut activity: Option<Activity> = None;

    loop {
        tokio::select! {
            result = tasks.join_next(), if !tasks.is_empty() => {
                handle_task_result(result);
            }
            command = commands.recv() => {
                let Some(command) = command else { return };
                match command {
                    Command::Request(request) => {
                        handle_request(&providers, &mut tasks, &mut activity, &events, request);
                    }
                    Command::Cancel => handle_cancel(&mut activity),
                    Command::ContextBudget(selection) => {
                        handle_context_budget(&providers, &mut tasks, &events, selection);
                    }
                    Command::SetRecordingDirectory(directory) => {
                        handle_set_recording_directory(&mut providers, directory);
                    }
                    Command::Login {
                        state_directory,
                        clipboard_command,
                    } => {
                        handle_login(
                            &providers,
                            &mut tasks,
                            &mut activity,
                            &events,
                            state_directory,
                            clipboard_command,
                        );
                    }
                    Command::LoginInput(input) => handle_login_input(&mut activity, input),
                }
            }
        }
    }
}

fn handle_task_result(result: Option<Result<(), JoinError>>) {
    match result {
        Some(Err(error)) if error.is_panic() => std::panic::resume_unwind(error.into_panic()),
        _ => {}
    }
}

fn handle_request(
    providers: &Providers,
    tasks: &mut JoinSet<()>,
    activity: &mut Option<Activity>,
    events: &ApplicationEventSender,
    request: ModelRequest,
) {
    abort_activity(activity);
    let Some(provider) = providers.provider(&request.provider).cloned() else {
        let _ = events.send(ApplicationEvent::Provider(ProviderEvent::RequestFailed {
            id: request.id,
            error: ProviderError::NonRecoverableRequest {
                message: format!("Provider {} is not configured", request.provider),
                cost: None,
            },
        }));
        return;
    };
    let thinking_level = provider
        .models
        .iter()
        .find(|model| model.name == request.model)
        .and_then(|model| model.thinking_level);
    let app_events = events.clone();
    let task = tasks.spawn(async move {
        if let Some(event) = stream_response(&provider, &request, thinking_level, &app_events).await
        {
            let _ = app_events.send(ApplicationEvent::Provider(event));
        }
    });
    *activity = Some(Activity::Response { task });
}

fn handle_cancel(activity: &mut Option<Activity>) {
    abort_activity(activity);
}

fn handle_context_budget(
    providers: &Providers,
    tasks: &mut JoinSet<()>,
    events: &ApplicationEventSender,
    selection: ModelSelection,
) {
    let Some(provider) = providers.provider(&selection.provider).cloned() else {
        return;
    };
    let app_events = events.clone();
    tasks.spawn(async move {
        if let Some(budget) = provider.fetch_context_budget(&selection.model).await {
            let _ = app_events.send(ApplicationEvent::Provider(ProviderEvent::ContextResolved {
                selection,
                budget,
            }));
        }
    });
}

fn handle_set_recording_directory(providers: &mut Providers, directory: PathBuf) {
    providers.set_recording_directory(directory);
}

fn handle_login(
    providers: &Providers,
    tasks: &mut JoinSet<()>,
    activity: &mut Option<Activity>,
    events: &ApplicationEventSender,
    state_directory: PathBuf,
    clipboard_command: Option<Vec<String>>,
) {
    abort_activity(activity);
    let Some(provider) = providers.provider("openai").cloned() else {
        let _ = events.send(ApplicationEvent::Provider(ProviderEvent::LoginFailed(
            "OpenAI provider is not configured".to_owned(),
        )));
        return;
    };
    let Some(authentication_address) = provider
        .get_openai_authentication_address()
        .map(str::to_owned)
    else {
        let _ = events.send(ApplicationEvent::Provider(ProviderEvent::LoginFailed(
            "OpenAI login selects the OpenAI provider".to_owned(),
        )));
        return;
    };
    let (input, receiver) = mpsc::unbounded_channel();
    let app_events = events.clone();
    let task = tasks.spawn(async move {
        let event = match perform_openai_login(
            &state_directory,
            receiver,
            &app_events,
            &provider.connection,
            &authentication_address,
            clipboard_command.as_deref(),
        )
        .await
        {
            Ok(()) => ProviderEvent::LoginSucceeded,
            Err(error) => ProviderEvent::LoginFailed(error.to_string()),
        };
        let _ = app_events.send(ApplicationEvent::Provider(event));
    });
    *activity = Some(Activity::Login { input, task });
}

fn handle_login_input(activity: &mut Option<Activity>, input: String) {
    if let Some(Activity::Login { input: sender, .. }) = activity {
        let _ = sender.send(input);
    }
}

fn abort_activity(activity: &mut Option<Activity>) {
    match activity.take() {
        Some(Activity::Response { task } | Activity::Login { task, .. }) => task.abort(),
        None => {}
    }
}

async fn stream_response(
    provider: &Provider,
    request: &ModelRequest,
    thinking_level: Option<crate::settings::ThinkingLevel>,
    events: &ApplicationEventSender,
) -> Option<ProviderEvent> {
    let response_request = ResponseRequest {
        provider: &request.provider,
        model: &request.model,
        thinking_level,
        messages: &request.messages,
        tools: &request.tools,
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
