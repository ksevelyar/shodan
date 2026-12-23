use std::{
    collections::BTreeMap,
    io::{self, Write},
    path::PathBuf,
    process::Stdio,
    sync::Arc,
    time::Duration,
};

use crate::{
    application::ApplicationError,
    tools::{self, ResultPart, ToolOutput},
};
use rmcp::{
    ServiceExt,
    model::{CallToolRequestParams, ContentBlock, Tool},
    service::{RoleClient, RunningService, RxJsonRpcMessage, TxJsonRpcMessage},
    transport::{TokioChildProcess, Transport},
};
use serde_json::{Value, json};
use tokio::process::Command;

struct ConnectionTransport {
    transport: TokioChildProcess,
    recording: Option<Recording>,
}

impl Transport<RoleClient> for ConnectionTransport {
    type Error = io::Error;

    fn send(
        &mut self,
        message: TxJsonRpcMessage<RoleClient>,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send + 'static {
        let result = self.recording.as_mut().map_or(Ok(()), |recording| {
            recording.write("client_to_server", &message)
        });
        let send = self.transport.send(message);
        async move {
            result?;
            send.await
        }
    }

    async fn receive(&mut self) -> Option<RxJsonRpcMessage<RoleClient>> {
        let message = self.transport.receive().await?;
        if let Some(recording) = &mut self.recording {
            recording.write("server_to_client", &message).ok()?;
        }
        Some(message)
    }

    async fn close(&mut self) -> Result<(), Self::Error> {
        self.transport.close().await
    }
}

#[derive(Default)]
pub struct Servers {
    connections: BTreeMap<String, Arc<Connection>>,
    tools: BTreeMap<String, RegisteredTool>,
}

struct RegisteredTool {
    server_name: String,
    original_name: String,
    definition: Value,
    connection: Arc<Connection>,
}

pub(crate) struct SelectedTool {
    original_name: String,
    connection: Arc<Connection>,
}

impl Servers {
    pub(crate) async fn connect(
        names: &[String],
        configured_servers: &BTreeMap<String, crate::settings::McpServer>,
        builtin_tools: &[String],
        working_directory: &std::path::Path,
        recording_directory: Option<&std::path::Path>,
        event_sender: crate::application::ApplicationEventSender,
    ) -> Result<Self, ApplicationError> {
        let mut servers = Self::default();
        for name in names {
            let server = configured_servers.get(name).ok_or_else(|| {
                ApplicationError::Configuration(format!(
                    "Saved MCP server is not configured: {name}"
                ))
            })?;
            let connection = Connection::connect(
                &server.command,
                name,
                working_directory,
                recording_directory,
                event_sender.clone(),
            )
            .await
            .map_err(|error| match error {
                ApplicationError::Recording(_) => error,
                ApplicationError::Tool(message) => ApplicationError::Tool(format!(
                    "MCP server {name} connection failed: {message}"
                )),
                _ => {
                    ApplicationError::Tool(format!("MCP server {name} connection failed: {error}"))
                }
            })?;
            servers.connections.insert(name.clone(), connection);
        }
        servers
            .register_tools(builtin_tools)
            .map_err(ApplicationError::Tool)?;
        Ok(servers)
    }

    fn register_tools(&mut self, builtin_tools: &[String]) -> Result<(), String> {
        let mut registered_tools: BTreeMap<String, RegisteredTool> = BTreeMap::new();
        for (server_name, connection) in &self.connections {
            for tool in &connection.tools {
                let original_name = tool.name.to_string();
                let qualified_name = format!("{server_name}_{original_name}");
                if builtin_tools.contains(&qualified_name) {
                    return Err(format!(
                        "MCP server {server_name} tool {qualified_name} conflicts with a built-in tool"
                    ));
                }
                if let Some(existing) = registered_tools.get(&qualified_name) {
                    return Err(format!(
                        "MCP tool {qualified_name} from {server_name} conflicts with server {}",
                        existing.server_name
                    ));
                }
                let definition = json!({
                    "type": "function",
                    "function": {
                        "name": qualified_name,
                        "description": tool.description.as_deref().unwrap_or_default(),
                        "parameters": tool.input_schema.as_ref()
                    }
                });
                registered_tools.insert(
                    qualified_name,
                    RegisteredTool {
                        server_name: server_name.clone(),
                        original_name,
                        definition,
                        connection: connection.clone(),
                    },
                );
            }
        }
        self.tools = registered_tools;
        Ok(())
    }

    pub(crate) fn describe_tools(&self) -> Vec<Value> {
        self.tools
            .values()
            .map(|tool| tool.definition.clone())
            .collect()
    }

    pub(crate) fn select_tool(&self, name: &str) -> Option<SelectedTool> {
        self.tools.get(name).map(|tool| SelectedTool {
            original_name: tool.original_name.clone(),
            connection: tool.connection.clone(),
        })
    }
}

impl SelectedTool {
    pub(crate) async fn call(&self, arguments: &str) -> Result<ToolOutput, String> {
        self.connection.call(&self.original_name, arguments).await
    }
}

struct Connection {
    service: RunningService<RoleClient, ()>,
    tools: Vec<Tool>,
}

impl Connection {
    pub(crate) async fn connect(
        command: &[String],
        server_name: &str,
        working_directory: &std::path::Path,
        recording_directory: Option<&std::path::Path>,
        event_sender: crate::application::ApplicationEventSender,
    ) -> Result<Arc<Self>, ApplicationError> {
        let recording = recording_directory
            .map(|directory| Recording::create(directory, server_name, event_sender))
            .transpose()?;
        let (executable, arguments) = command
            .split_first()
            .ok_or_else(|| ApplicationError::Tool("MCP server command is empty".to_owned()))?;
        let mut process = Command::new(executable);
        process.args(arguments).current_dir(working_directory);
        let (transport, _) = TokioChildProcess::builder(process)
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| ApplicationError::Tool(error.to_string()))?;
        let transport = ConnectionTransport {
            transport,
            recording,
        };
        let service = tokio::time::timeout(Duration::from_secs(10), ().serve(transport))
            .await
            .map_err(|_| ApplicationError::Tool("MCP initialization timed out".to_owned()))?
            .map_err(|error| ApplicationError::Tool(error.to_string()))?;
        let tools = tokio::time::timeout(Duration::from_secs(10), service.list_all_tools())
            .await
            .map_err(|_| ApplicationError::Tool("MCP tool discovery timed out".to_owned()))?
            .map_err(|error| ApplicationError::Tool(error.to_string()))?;
        Ok(Arc::new(Self { service, tools }))
    }

    pub(crate) async fn call(&self, name: &str, arguments: &str) -> Result<ToolOutput, String> {
        let result: Result<ToolOutput, String> = async {
            let tool = self
                .tools
                .iter()
                .find(|tool| tool.name == name)
                .ok_or_else(|| format!("Unknown MCP tool: {name}"))?;
            let arguments = serde_json::from_str(arguments)
                .map_err(|error| format!("Invalid MCP arguments: {error}"))?;
            let result = self
                .service
                .call_tool(
                    CallToolRequestParams::new(tool.name.to_string()).with_arguments(arguments),
                )
                .await
                .map_err(|error| format!("MCP tool call failed: {error}"))?;
            let mut successful = !result.is_error.unwrap_or(false);
            let mut parts = Vec::new();
            for block in result.content {
                let part = match block {
                    ContentBlock::Text(text) => Ok(ResultPart::Text(text.text)),
                    ContentBlock::Image(image) => {
                        tools::process_encoded_image(image.data, image.mime_type)
                            .await
                            .map(ResultPart::Image)
                            .map_err(|error| format!("Invalid MCP image: {error}"))
                    }
                    _ => Err("MCP tool returned unsupported content".to_owned()),
                };
                match part {
                    Ok(part) => parts.push(part),
                    Err(error) => {
                        successful = false;
                        parts.push(ResultPart::Text(error));
                    }
                }
            }
            if parts.iter().all(|part| matches!(part, ResultPart::Text(_))) {
                let content = parts
                    .into_iter()
                    .filter_map(|part| match part {
                        ResultPart::Text(text) => Some(text),
                        ResultPart::Image(_) => None,
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                if successful {
                    Ok(ToolOutput::Text { content })
                } else {
                    Ok(ToolOutput::Parts {
                        parts: vec![ResultPart::Text(content)],
                        successful,
                    })
                }
            } else {
                Ok(ToolOutput::Parts { parts, successful })
            }
        }
        .await;
        result.map_err(|error| format!("Error: {error}"))
    }
}

struct Recording {
    file: std::fs::File,
    path: PathBuf,
    event_sender: crate::application::ApplicationEventSender,
}

impl Recording {
    fn create(
        session_directory: &std::path::Path,
        server_name: &str,
        event_sender: crate::application::ApplicationEventSender,
    ) -> Result<Self, ApplicationError> {
        let directory = session_directory.join("mcp").join(server_name);
        std::fs::create_dir_all(&directory).map_err(|error| {
            ApplicationError::Recording(format!(
                "Failed to create recording directory {}: {error}",
                directory.display()
            ))
        })?;
        let path = directory.join(format!("{}.jsonl", uuid::Uuid::new_v4()));
        let file = std::fs::File::create(&path).map_err(|error| {
            ApplicationError::Recording(format!(
                "Failed to create recording {}: {error}",
                path.display()
            ))
        })?;
        Ok(Self {
            file,
            path,
            event_sender,
        })
    }

    fn write(&mut self, direction: &str, message: &impl serde::Serialize) -> io::Result<()> {
        #[derive(serde::Serialize)]
        struct Entry<'a, Message> {
            direction: &'a str,
            message: &'a Message,
        }

        let result = (|| {
            serde_json::to_writer(&mut self.file, &Entry { direction, message })?;
            self.file.write_all(b"\n")?;
            self.file.flush()
        })();
        if let Err(error) = &result {
            let message = format!("Failed to write recording {}: {error}", self.path.display());
            let _ = self
                .event_sender
                .send(crate::application::ApplicationEvent::Tool(
                    crate::application::ToolEvent::Failed(ApplicationError::Recording(message)),
                ));
        }
        result
    }
}
