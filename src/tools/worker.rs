use std::{
    any::Any,
    collections::{BTreeMap, VecDeque},
    panic::AssertUnwindSafe,
    path::PathBuf,
};

use futures_util::FutureExt;
use tokio::{
    sync::mpsc,
    task::{JoinHandle, JoinSet},
};

use super::{Content, ToolCall, ToolOutput, execute_builtin, mcp};
use crate::{
    agent::{ApplicationError, ApplicationEvent, ApplicationEventSender, ToolEvent},
    tools::McpServer,
};

pub(crate) enum Command {
    Configure {
        session_id: String,
        builtin_tools: Vec<String>,
        mcp_servers: Vec<String>,
    },
    Execute {
        turn_id: u64,
        image: bool,
        calls: Vec<ToolCall>,
    },
    Cancel,
}

pub(crate) struct ToolsWorker {
    commands: mpsc::UnboundedSender<Command>,
    task: JoinHandle<()>,
}

impl ToolsWorker {
    pub(crate) fn start(
        proxy: Option<reqwest::Url>,
        working_directory: Option<PathBuf>,
        configured_servers: BTreeMap<String, McpServer>,
        recordings_root: Option<PathBuf>,
        events: ApplicationEventSender,
    ) -> Self {
        let (commands, receiver) = mpsc::unbounded_channel();
        let state = State {
            proxy,
            working_directory,
            configured_servers,
            recordings_root,
            events: events.clone(),
            builtin_tools: Vec::new(),
            servers: mcp::Servers::default(),
            connection: JoinSet::new(),
            connection_session: None,
            turn_id: None,
            image: true,
            calls: VecDeque::new(),
            execution: JoinSet::new(),
            active_call: None,
        };
        let task = tokio::spawn(async move {
            let result = AssertUnwindSafe(run(receiver, state)).catch_unwind().await;
            if let Err(panic) = result {
                let error = ApplicationError::Tool(format!(
                    "Tools worker panicked: {}",
                    describe_panic(&*panic)
                ));
                let _ = events.send(ApplicationEvent::Tool(ToolEvent::Failed(error)));
            }
        });
        Self { commands, task }
    }

    pub(crate) fn send(&self, command: Command) -> Result<(), ApplicationError> {
        self.commands
            .send(command)
            .map_err(|_| ApplicationError::Tool("Tools worker stopped unexpectedly".to_owned()))
    }
}

impl Drop for ToolsWorker {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn describe_panic(panic: &(dyn Any + Send)) -> &str {
    panic
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| panic.downcast_ref::<&str>().copied())
        .unwrap_or("non-string panic payload")
}

struct State {
    proxy: Option<reqwest::Url>,
    working_directory: Option<PathBuf>,
    configured_servers: BTreeMap<String, McpServer>,
    recordings_root: Option<PathBuf>,
    events: ApplicationEventSender,
    builtin_tools: Vec<String>,
    servers: mcp::Servers,
    connection: JoinSet<Result<mcp::Servers, ApplicationError>>,
    connection_session: Option<String>,
    turn_id: Option<u64>,
    image: bool,
    calls: VecDeque<ToolCall>,
    execution: JoinSet<Result<ToolOutput, String>>,
    active_call: Option<String>,
}

async fn run(mut commands: mpsc::UnboundedReceiver<Command>, mut state: State) {
    loop {
        tokio::select! {
            command = commands.recv() => {
                match command {
                    Some(Command::Configure { session_id, builtin_tools, mcp_servers }) => {
                        state.builtin_tools = builtin_tools;
                        state.connect_mcp_servers(session_id, mcp_servers);
                    }
                    Some(Command::Execute { turn_id, image, calls }) => {
                        state.execute_batch(turn_id, image, calls);
                    }
                    Some(Command::Cancel) => state.interrupt_tool_calls(),
                    None => return,
                }
            }
            Some(result) = state.connection.join_next(), if !state.connection.is_empty() => {
                let result = result.unwrap_or_else(|error| {
                    Err(ApplicationError::Tool(format!("MCP connection task failed: {error}")))
                });
                state.complete_mcp_connection(result);
            }
            Some(result) = state.execution.join_next(), if !state.execution.is_empty() => {
                match result {
                    Ok(result) => {
                        state.complete_tool_call(result);
                        state.execute_next_tool_call();
                    }
                    Err(error) => state.fail_tool_call(&error),
                }
            }
        }
    }
}

impl State {
    fn connect_mcp_servers(&mut self, session_id: String, mcp_servers: Vec<String>) {
        self.connection = JoinSet::new();
        self.connection_session = None;
        self.servers = mcp::Servers::default();
        if mcp_servers.is_empty() {
            return;
        }

        let configured_servers = self.configured_servers.clone();
        let working_directory = self.working_directory.clone();
        let builtin_tools = self.builtin_tools.clone();
        let recording_directory = self
            .recordings_root
            .as_ref()
            .map(|root| root.join(&session_id));
        let events = self.events.clone();
        self.connection.spawn(async move {
            let working_directory = working_directory.as_deref().ok_or_else(|| {
                ApplicationError::Configuration(
                    "MCP servers require a working directory".to_owned(),
                )
            })?;
            mcp::Servers::connect(
                &mcp_servers,
                &configured_servers,
                &builtin_tools,
                working_directory,
                recording_directory.as_deref(),
                events,
            )
            .await
        });
        self.connection_session = Some(session_id);
    }

    fn complete_mcp_connection(&mut self, result: Result<mcp::Servers, ApplicationError>) {
        let session_id = self
            .connection_session
            .take()
            .expect("connection has a session");
        match result {
            Ok(connected) => {
                let descriptions = connected.describe_tools();
                self.servers = connected;
                let _ = self
                    .events
                    .send(ApplicationEvent::Tool(ToolEvent::McpConnected {
                        session_id,
                        tools: Ok(descriptions),
                    }));
            }
            Err(error @ ApplicationError::Recording(_)) => {
                let _ = self
                    .events
                    .send(ApplicationEvent::Tool(ToolEvent::Failed(error)));
            }
            Err(error) => {
                let _ = self
                    .events
                    .send(ApplicationEvent::Tool(ToolEvent::McpConnected {
                        session_id,
                        tools: Err(error),
                    }));
            }
        }
    }

    fn execute_batch(&mut self, turn_id: u64, image: bool, calls: Vec<ToolCall>) {
        self.turn_id = Some(turn_id);
        self.image = image;
        self.calls = calls.into();
        self.execute_next_tool_call();
    }

    fn execute_next_tool_call(&mut self) {
        let Some(turn_id) = self.turn_id else {
            return;
        };
        if self.active_call.is_some() {
            return;
        }

        while let Some(call) = self.calls.pop_front() {
            let ToolCall {
                id: call_id,
                name,
                arguments,
            } = call;
            if let Some(tool) = self.servers.select_tool(&name) {
                self.execution
                    .spawn(async move { tool.call(&arguments).await });
            } else if self.builtin_tools.contains(&name) {
                let working_directory = self.working_directory.clone();
                let proxy = self.proxy.clone();
                self.execution.spawn(async move {
                    execute_builtin(
                        &name,
                        &arguments,
                        working_directory.as_deref(),
                        proxy.as_ref(),
                    )
                    .await
                });
            } else {
                let _ = self
                    .events
                    .send(ApplicationEvent::Tool(ToolEvent::ToolResult {
                        id: turn_id,
                        call_id,
                        result: ToolOutput::fail("tool unavailable for selected system prompt"),
                    }));
                continue;
            }
            self.active_call = Some(call_id);
            return;
        }

        let _ = self
            .events
            .send(ApplicationEvent::Tool(ToolEvent::BatchCompleted {
                id: turn_id,
            }));
        self.turn_id = None;
    }

    fn complete_tool_call(&mut self, result: Result<ToolOutput, String>) {
        let call_id = self.active_call.take().expect("tool call is active");
        let mut result = result.unwrap_or_else(ToolOutput::fail);
        if !self.image {
            for item in &mut result.items {
                if matches!(item, Content::Image(_)) {
                    *item = Content::Text(
                        "Image omitted: the selected model does not support image input."
                            .to_owned(),
                    );
                }
            }
        }
        let _ = self
            .events
            .send(ApplicationEvent::Tool(ToolEvent::ToolResult {
                id: self.turn_id.expect("a tool call has an active turn"),
                call_id,
                result,
            }));
    }

    fn fail_tool_call(&mut self, error: &tokio::task::JoinError) {
        self.active_call.take().expect("tool call is active");
        let error = ApplicationError::Tool(format!("Tool execution task failed: {error}"));
        let _ = self
            .events
            .send(ApplicationEvent::Tool(ToolEvent::Failed(error)));
        self.turn_id = None;
        self.calls.clear();
    }

    fn interrupt_tool_calls(&mut self) {
        let Some(turn_id) = self.turn_id.take() else {
            return;
        };
        self.execution = JoinSet::new();
        let interrupted = self
            .active_call
            .take()
            .into_iter()
            .chain(self.calls.drain(..).map(|call| call.id));
        for call_id in interrupted {
            let _ = self
                .events
                .send(ApplicationEvent::Tool(ToolEvent::ToolResult {
                    id: turn_id,
                    call_id,
                    result: ToolOutput::fail(
                        "The tool call was interrupted. Side effects are unknown.",
                    ),
                }));
        }
        let _ = self
            .events
            .send(ApplicationEvent::Tool(ToolEvent::BatchCompleted {
                id: turn_id,
            }));
    }
}
