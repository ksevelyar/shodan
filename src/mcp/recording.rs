use std::{
    io::{self, Write},
    path::PathBuf,
    sync::{Arc, Mutex},
};

use rmcp::{
    service::{RoleClient, RxJsonRpcMessage, TxJsonRpcMessage},
    transport::{TokioChildProcess, Transport},
};

use crate::{
    application::ApplicationError,
    events::{Event, EventSender},
};

pub(super) struct Recording {
    file: std::fs::File,
    path: PathBuf,
    failure: Option<String>,
    event_sender: EventSender,
}

pub(super) type SharedRecording = Arc<Mutex<Option<Recording>>>;

impl Recording {
    pub(super) fn create(
        session_directory: &std::path::Path,
        event_sender: EventSender,
    ) -> Result<Self, ApplicationError> {
        let directory = session_directory.join("mcp/blender");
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
            failure: None,
            event_sender,
        })
    }

    pub(super) fn change_session(
        &mut self,
        directory: &std::path::Path,
    ) -> Result<(), ApplicationError> {
        *self = Self::create(directory, self.event_sender.clone())?;
        Ok(())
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
            self.failure = Some(message.clone());
            let _ = self.event_sender.send(Event::McpRecordingFailed(message));
        }
        result
    }
}

pub(super) fn failure(recording: &SharedRecording) -> Option<ApplicationError> {
    recording
        .lock()
        .expect("recording lock is available")
        .as_ref()
        .and_then(|recording| recording.failure.clone())
        .map(ApplicationError::Recording)
}

pub(super) struct RecordingTransport {
    transport: TokioChildProcess,
    recording: SharedRecording,
}

impl RecordingTransport {
    pub(super) fn new(transport: TokioChildProcess, recording: SharedRecording) -> Self {
        Self {
            transport,
            recording,
        }
    }

    fn record(&self, direction: &str, message: &impl serde::Serialize) -> io::Result<()> {
        self.recording
            .lock()
            .expect("recording lock is available")
            .as_mut()
            .expect("recording is enabled")
            .write(direction, message)
    }
}

impl Transport<RoleClient> for RecordingTransport {
    type Error = io::Error;

    fn send(
        &mut self,
        message: TxJsonRpcMessage<RoleClient>,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send + 'static {
        let result = self.record("client_to_server", &message);
        let send = self.transport.send(message);
        async move {
            result?;
            send.await
        }
    }

    async fn receive(&mut self) -> Option<RxJsonRpcMessage<RoleClient>> {
        let message = self.transport.receive().await?;
        self.record("server_to_client", &message).ok()?;
        Some(message)
    }

    async fn close(&mut self) -> Result<(), Self::Error> {
        self.transport.close().await
    }
}
