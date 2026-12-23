mod bash;
mod edit;
mod fetch;
mod find;
mod grep;
mod image;
mod ls;
mod mcp;
mod read;
mod search;
mod write;

use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use crate::application::ApplicationError;

pub use mcp::Servers as McpServers;
pub(crate) use mcp::Status as McpStatus;

use serde::Deserialize;
use serde_json::Value;

#[doc = "# Errors\nReturns an error if the command cannot be spawned."]
pub async fn run_bash_command(command: &str) -> Result<String, ApplicationError> {
    bash::run_command(command, None)
        .await
        .map(|(output, _)| output)
        .map_err(|error| ApplicationError::Tool(format!("Failed to run bash command: {error}")))
}

#[doc = "# Errors\nReturns an error if the directory cannot be listed."]
pub async fn list_directory(path: &Path) -> Result<String, ApplicationError> {
    ls::list_directory(path).await.map_err(|error| {
        ApplicationError::Tool(format!(
            "Failed to list directory {}: {error}",
            path.display()
        ))
    })
}

#[doc = "# Errors\nReturns an error if the file cannot be read or the line range is invalid."]
pub async fn read_file(
    path: &Path,
    offset: Option<usize>,
    limit: Option<usize>,
) -> Result<String, ApplicationError> {
    read::read_file(path, offset, limit).await.map_err(|error| {
        ApplicationError::Tool(format!("Failed to read file {}: {error}", path.display()))
    })
}

static MUTATION_LOCK: Mutex<()> = Mutex::new(());

struct Cancellation(Arc<AtomicBool>);

impl Drop for Cancellation {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

struct TemporaryFile(PathBuf);

impl Drop for TemporaryFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

async fn run_file_mutation<Output: Send + 'static>(
    operation: impl FnOnce(&AtomicBool) -> Result<Output, String> + Send + 'static,
) -> Result<Output, String> {
    let cancelled = Arc::new(AtomicBool::new(false));
    let _cancellation = Cancellation(cancelled.clone());
    tokio::task::spawn_blocking(move || {
        let _guard = MUTATION_LOCK.lock().map_err(|error| error.to_string())?;
        if cancelled.load(Ordering::Relaxed) {
            return Err("Mutation aborted".to_owned());
        }
        operation(&cancelled)
    })
    .await
    .map_err(|error| error.to_string())?
}

fn replace_file_atomically(
    path: &Path,
    content: &str,
    metadata: Option<&fs::Metadata>,
    cancelled: &AtomicBool,
) -> io::Result<()> {
    let directory = path
        .parent()
        .ok_or_else(|| io::Error::other("file has no parent directory"))?;
    let temporary_file = TemporaryFile(directory.join(format!(".shodan-{}", uuid::Uuid::new_v4())));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary_file.0)?;
    if let Some(metadata) = metadata {
        file.set_permissions(metadata.permissions())?;
    }
    file.write_all(content.as_bytes())?;
    file.sync_all()?;
    if cancelled.load(Ordering::Relaxed) {
        return Err(io::Error::other("Mutation aborted"));
    }
    fs::rename(&temporary_file.0, path)?;
    Ok(())
}

#[derive(Deserialize)]
struct CommandArguments {
    command: String,
}

#[derive(Deserialize)]
struct DirectoryArguments {
    path: Option<String>,
}

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ToolCall {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) arguments: String,
}

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Image {
    pub(crate) url: String,
    pub(crate) width: u32,
    pub(crate) height: u32,
}

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum ResultPart {
    Text(String),
    Image(Image),
}

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum ToolOutput {
    Text {
        content: String,
    },
    Bash {
        content: String,
        ansi: Option<String>,
        successful: bool,
    },
    Parts {
        parts: Vec<ResultPart>,
        successful: bool,
    },
    ReadText {
        path: String,
        content: String,
        offset: usize,
        line_count: usize,
        preceding_content: String,
    },
    ReadImage {
        path: String,
        content: String,
        image: Image,
    },
    Write {
        path: String,
        content: String,
        file_content: String,
    },
    Edit {
        path: String,
        content: String,
        original: String,
        updated: String,
    },
}

impl ToolOutput {
    pub(crate) fn is_successful(&self) -> bool {
        match self {
            Self::Bash { successful, .. } | Self::Parts { successful, .. } => *successful,
            _ => true,
        }
    }

    pub(crate) fn display_text(&self) -> String {
        let content = match self {
            Self::Text { content }
            | Self::Bash { content, .. }
            | Self::ReadText { content, .. }
            | Self::Write { content, .. }
            | Self::Edit { content, .. } => content.clone(),
            Self::ReadImage { content, image, .. } => {
                format!("{content}\nImage {}x{}", image.width, image.height)
            }
            Self::Parts { parts, .. } => parts
                .iter()
                .map(|part| match part {
                    ResultPart::Text(text) => text.clone(),
                    ResultPart::Image(image) => format!("Image {}x{}", image.width, image.height),
                })
                .collect::<Vec<_>>()
                .join("\n"),
        };
        if self.is_successful() {
            content
        } else {
            format!("Error: tool failed: {content}")
        }
    }
}

const MAXIMUM_LOCAL_IMAGE_BYTES: usize = 32 * 1024 * 1024;
const MAXIMUM_MCP_IMAGE_BYTES: usize = 8 * 1024 * 1024;

pub(crate) async fn process_encoded_image(
    data: String,
    media_type: String,
) -> Result<Image, String> {
    use base64::Engine;

    const MAXIMUM_ENCODED_IMAGE_BYTES: usize = MAXIMUM_MCP_IMAGE_BYTES.div_ceil(3) * 4;
    if data.len() > MAXIMUM_ENCODED_IMAGE_BYTES {
        return Err("image exceeds the 8 MiB MCP input limit".to_owned());
    }
    tokio::task::spawn_blocking(move || {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(data)
            .map_err(|error| format!("invalid base64 image data: {error}"))?;
        if bytes.len() > MAXIMUM_MCP_IMAGE_BYTES {
            return Err("image exceeds the 8 MiB MCP input limit".to_owned());
        }
        let format = ::image::ImageFormat::from_mime_type(&media_type)
            .ok_or_else(|| format!("unsupported image media type: {media_type}"))?;
        let actual_format = ::image::guess_format(&bytes).map_err(|error| error.to_string())?;
        if format != actual_format {
            return Err("image data does not match its media type".to_owned());
        }
        image::process_image(bytes, format)
            .map(|processed| processed.image)
            .map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| error.to_string())?
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FileArguments {
    path: String,
    offset: Option<usize>,
    limit: Option<usize>,
    byte_offset: Option<usize>,
}

pub(crate) struct Tools {
    proxy: Option<reqwest::Url>,
    working_directory: PathBuf,
    mcp: mcp::Mcp,
}

impl Tools {
    pub(crate) fn new(
        proxy: Option<reqwest::Url>,
        working_directory: PathBuf,
        servers: std::collections::BTreeMap<String, crate::settings::McpServer>,
    ) -> Self {
        Self {
            proxy,
            mcp: mcp::Mcp::new(servers, working_directory.clone()),
            working_directory,
        }
    }

    pub(crate) fn connect_mcp(
        &mut self,
        servers: &[String],
        builtin: &[String],
        recording_directory: Option<PathBuf>,
        sender: &crate::application::ApplicationEventSender,
    ) {
        self.mcp
            .connect(servers, builtin, recording_directory, sender);
    }

    pub(crate) fn finish_mcp_connection(
        &mut self,
        attempt: uuid::Uuid,
        result: Result<McpServers, ApplicationError>,
        directory: Option<&Path>,
        sender: &crate::application::ApplicationEventSender,
    ) -> Result<Option<ApplicationError>, ApplicationError> {
        self.mcp
            .finish_connection(attempt, result, directory, sender)
    }

    pub(crate) fn set_recording_directory(
        &self,
        directory: &Path,
        sender: &crate::application::ApplicationEventSender,
    ) -> Result<(), ApplicationError> {
        self.mcp.set_recording_directory(directory, sender)
    }

    pub(crate) fn get_mcp_status(&self) -> McpStatus {
        self.mcp.get_status()
    }

    pub(crate) fn count_mcp_tools(&self) -> usize {
        self.mcp.get_servers().map_or(0, McpServers::count_tools)
    }

    pub(crate) fn describe(&self, selected: &[String]) -> Vec<Value> {
        let mut descriptions = describe_tools(selected);
        descriptions.extend(
            self.mcp
                .get_servers()
                .expect("an active response has connected MCP servers")
                .describe_tools(),
        );
        descriptions
    }

    pub(crate) fn execute(
        &self,
        call: ToolCall,
        selected: &[String],
    ) -> impl Future<Output = Result<Result<ToolOutput, String>, ApplicationError>> + Send + 'static
    {
        let mcp_tool = self
            .mcp
            .get_servers()
            .expect("an active response has connected MCP servers")
            .select_tool(&call.name);
        let allowed = selected.contains(&call.name);
        let proxy = self.proxy.clone();
        let working_directory = self.working_directory.clone();
        let name = call.name;
        let arguments = call.arguments;
        async move {
            match mcp_tool {
                Some(tool) => tool.call(&arguments).await,
                None if allowed => {
                    Ok(
                        execute_builtin(&name, &arguments, &working_directory, proxy.as_ref())
                            .await,
                    )
                }
                None => Ok(Err(
                    "Error: tool unavailable for selected system prompt".to_owned()
                )),
            }
        }
    }
}

async fn execute_builtin(
    name: &str,
    arguments: &str,
    working_directory: &Path,
    proxy: Option<&reqwest::Url>,
) -> Result<ToolOutput, String> {
    let result = async {
        match name {
            "bash" => {
                let arguments: CommandArguments = parse_arguments(arguments)?;
                let (content, successful) =
                    bash::run_command(&arguments.command, Some(working_directory))
                        .await
                        .map_err(|error| format!("Failed to run bash command: {error}"))?;
                let (plain, ansi) = if content.contains('\u{1b}') {
                    (bash::strip_ansi_styles(&content), Some(content))
                } else {
                    (content, None)
                };
                Ok(ToolOutput::Bash {
                    content: plain,
                    successful,
                    ansi,
                })
            }
            "fetch" => Ok(ToolOutput::Text {
                content: fetch::fetch(parse_arguments(arguments)?, proxy).await?,
            }),
            "grep" => Ok(ToolOutput::Text {
                content: grep::search(parse_arguments(arguments)?, working_directory.to_path_buf())
                    .await?,
            }),
            "find" => Ok(ToolOutput::Text {
                content: find::find(parse_arguments(arguments)?, working_directory.to_path_buf())
                    .await?,
            }),
            "write" => {
                let (path, file_content) =
                    write::write_file(parse_arguments(arguments)?, working_directory.to_path_buf())
                        .await?;
                Ok(ToolOutput::Write {
                    content: format!("Successfully wrote {path}"),
                    path,
                    file_content,
                })
            }
            "edit" => {
                let (path, original, updated) =
                    edit::edit_file(parse_arguments(arguments)?, working_directory.to_path_buf())
                        .await?;
                let diff = similar::TextDiff::from_lines(&original, &updated)
                    .unified_diff()
                    .header(&path, &path)
                    .to_string();
                Ok(ToolOutput::Edit {
                    content: format!("Successfully edited {path}.\n{diff}"),
                    path,
                    original,
                    updated,
                })
            }
            "read" => execute_read(parse_arguments(arguments)?, working_directory).await,
            "ls" => {
                let arguments: DirectoryArguments = parse_arguments(arguments)?;
                let path = resolve_path(
                    working_directory,
                    Path::new(arguments.path.as_deref().unwrap_or(".")),
                )?;
                let content = list_directory(&path)
                    .await
                    .map_err(|error| error.to_string())?;
                Ok(ToolOutput::Text { content })
            }
            _ => Err(format!("unknown tool: {name}")),
        }
    }
    .await;
    result.map_err(|error: String| format!("Error: {error}"))
}

async fn execute_read(
    arguments: FileArguments,
    working_directory: &Path,
) -> Result<ToolOutput, String> {
    let path = resolve_path(working_directory, Path::new(&arguments.path))?;
    let image = read::read_image(&path)
        .await
        .map_err(|error| format!("tool: Failed to read file {}: {error}", arguments.path))?;
    if let Some((content, image)) = image {
        Ok(ToolOutput::ReadImage {
            path: arguments.path,
            content,
            image,
        })
    } else {
        let (content, preceding_content, line_count) = read::read_file_with_context(
            &path,
            arguments.offset,
            arguments.limit,
            arguments.byte_offset,
        )
        .await
        .map_err(|error| format!("tool: Failed to read file {}: {error}", arguments.path))?;
        Ok(ToolOutput::ReadText {
            path: arguments.path,
            content,
            offset: arguments.offset.unwrap_or(1),
            line_count,
            preceding_content,
        })
    }
}

pub(crate) fn get_builtin_names() -> &'static [&'static str] {
    &[
        "edit", "bash", "ls", "read", "grep", "find", "write", "fetch",
    ]
}

pub(crate) fn is_builtin(name: &str) -> bool {
    get_builtin_names().contains(&name)
}

fn describe_tools(selected: &[String]) -> Vec<Value> {
    let mut tools = vec![
        edit::describe(),
        bash::describe(),
        ls::describe(),
        read::describe(),
        grep::describe(),
        find::describe(),
        fetch::describe(),
        write::describe(),
    ];
    tools.retain(|tool| {
        selected
            .iter()
            .any(|name| tool["function"]["name"] == *name)
    });
    tools.sort_by(|left, right| {
        left["function"]["name"]
            .as_str()
            .cmp(&right["function"]["name"].as_str())
    });
    tools
}

fn resolve_path(working_directory: &Path, path: &Path) -> Result<PathBuf, String> {
    Ok(working_directory.join(expand_home(path)?))
}

fn expand_home(path: &Path) -> Result<PathBuf, String> {
    match path.strip_prefix("~") {
        Ok(remainder) => std::env::var_os("HOME")
            .filter(|home| !home.is_empty())
            .map(|home| PathBuf::from(home).join(remainder))
            .ok_or_else(|| "HOME is not set".to_owned()),
        Err(_) => Ok(path.to_owned()),
    }
}

fn parse_arguments<Arguments: serde::de::DeserializeOwned>(
    arguments: &str,
) -> Result<Arguments, String> {
    serde_json::from_str(arguments).map_err(|error| error.to_string())
}
