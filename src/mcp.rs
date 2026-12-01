use std::{
    process::Stdio,
    sync::{Arc, Mutex},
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

mod recording;
use recording::{Recording, RecordingTransport, SharedRecording, failure as recording_failure};

enum ConnectionTransport {
    Recorded(RecordingTransport),
    Standard(TokioChildProcess),
}

impl Transport<RoleClient> for ConnectionTransport {
    type Error = std::io::Error;
    fn send(
        &mut self,
        message: TxJsonRpcMessage<RoleClient>,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send + 'static {
        let future: std::pin::Pin<Box<dyn Future<Output = Result<(), Self::Error>> + Send>> =
            match self {
                Self::Recorded(transport) => Box::pin(transport.send(message)),
                Self::Standard(transport) => Box::pin(transport.send(message)),
            };
        future
    }
    async fn receive(&mut self) -> Option<RxJsonRpcMessage<RoleClient>> {
        match self {
            Self::Recorded(transport) => transport.receive().await,
            Self::Standard(transport) => transport.receive().await,
        }
    }
    async fn close(&mut self) -> Result<(), Self::Error> {
        match self {
            Self::Recorded(transport) => transport.close().await,
            Self::Standard(transport) => transport.close().await,
        }
    }
}

pub(crate) struct Connection {
    service: RunningService<RoleClient, ()>,
    tools: Vec<Tool>,
    recording: SharedRecording,
}

impl Connection {
    pub(crate) async fn connect(
        command: &[String],
        recording_directory: Option<&std::path::Path>,
        event_sender: crate::events::EventSender,
    ) -> Result<Arc<Self>, ApplicationError> {
        let recording = Arc::new(Mutex::new(if let Some(directory) = recording_directory {
            Some(Recording::create(directory, event_sender)?)
        } else {
            None
        }));
        let (executable, arguments) = command
            .split_first()
            .ok_or_else(|| ApplicationError::Tool("MCP server command is empty".to_owned()))?;
        let mut process = Command::new(executable);
        process.args(arguments);
        let (transport, _) = TokioChildProcess::builder(process)
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| ApplicationError::Tool(error.to_string()))?;
        let transport = if recording_directory.is_some() {
            ConnectionTransport::Recorded(RecordingTransport::new(transport, recording.clone()))
        } else {
            ConnectionTransport::Standard(transport)
        };
        let result = tokio::time::timeout(Duration::from_secs(10), ().serve(transport)).await;
        if let Some(error) = recording_failure(&recording) {
            return Err(error);
        }
        let service = result
            .map_err(|_| ApplicationError::Tool("MCP initialization timed out".to_owned()))?
            .map_err(|error| ApplicationError::Tool(error.to_string()))?;
        let result = tokio::time::timeout(Duration::from_secs(10), service.list_all_tools()).await;
        if let Some(error) = recording_failure(&recording) {
            return Err(error);
        }
        let tools = result
            .map_err(|_| ApplicationError::Tool("MCP tool discovery timed out".to_owned()))?
            .map_err(|error| ApplicationError::Tool(error.to_string()))?;
        Ok(Arc::new(Self {
            service,
            tools,
            recording,
        }))
    }

    pub(crate) fn change_recording_session(
        &self,
        directory: &std::path::Path,
    ) -> Result<(), ApplicationError> {
        if let Some(recording) = self
            .recording
            .lock()
            .expect("recording lock is available")
            .as_mut()
        {
            recording.change_session(directory)?;
        }
        Ok(())
    }

    pub(crate) fn recording_failure(&self) -> Option<ApplicationError> {
        recording_failure(&self.recording)
    }

    pub(crate) fn definitions(&self, prefix: &str) -> Vec<Value> {
        self.tools
            .iter()
            .map(|tool| {
                json!({
                    "type": "function",
                    "function": {
                        "name": format!("{prefix}{}", tool.name),
                        "description": tool.description.as_deref().unwrap_or_default(),
                        "parameters": tool.input_schema.as_ref()
                    }
                })
            })
            .collect()
    }

    pub(crate) fn contains(&self, name: &str) -> bool {
        self.tools.iter().any(|tool| tool.name == name)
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
