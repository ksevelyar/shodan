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
mod worker;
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

pub(crate) use bash::DEFAULT_TIMEOUT_SECONDS;
pub(crate) use worker::{Command, ToolsWorker};

use serde::Deserialize;
use serde_json::Value;

#[derive(Clone, Deserialize)]
pub(crate) struct McpServer {
    pub command: Vec<String>,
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
    timeout: Option<u64>,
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
pub enum Content {
    Text(String),
    Image(Image),
}

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Presentation {
    Plain,
    Ansi(String),
    Read {
        offset: usize,
        line_count: usize,
        preceding_content: String,
    },
    Diff {
        original: String,
        updated: String,
    },
}

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ToolOutput {
    pub(crate) items: Vec<Content>,
    pub(crate) successful: bool,
    pub(crate) presentation: Presentation,
}

impl ToolOutput {
    fn create_text(content: impl Into<String>) -> Self {
        Self {
            items: vec![Content::Text(content.into())],
            successful: true,
            presentation: Presentation::Plain,
        }
    }

    fn fail(explanation: impl Into<String>) -> Self {
        Self {
            items: vec![Content::Text(explanation.into())],
            successful: false,
            presentation: Presentation::Plain,
        }
    }

    pub(crate) fn display_text(&self) -> String {
        let content = self
            .items
            .iter()
            .map(|item| match item {
                Content::Text(text) => text.clone(),
                Content::Image(image) => format!("Image {}x{}", image.width, image.height),
            })
            .collect::<Vec<_>>()
            .join("\n");
        if self.successful {
            content
        } else {
            format!("Error: {content}")
        }
    }
}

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

async fn execute_builtin(
    name: &str,
    arguments: &str,
    working_directory: Option<&Path>,
    proxy: Option<&reqwest::Url>,
) -> Result<ToolOutput, String> {
    async {
        if name == "fetch" {
            return Ok(ToolOutput::create_text(
                fetch::fetch(parse_arguments(arguments)?, proxy).await?,
            ));
        }
        let working_directory =
            working_directory.ok_or_else(|| format!("{name} requires a working directory"))?;
        match name {
            "bash" => {
                let arguments: CommandArguments = parse_arguments(arguments)?;
                let timeout = arguments.timeout.unwrap_or(bash::DEFAULT_TIMEOUT_SECONDS);
                if !(1..=bash::MAXIMUM_TIMEOUT_SECONDS).contains(&timeout) {
                    return Err("bash timeout must be between 1 and 3600 seconds".to_owned());
                }
                let (content, successful) =
                    bash::run_command(&arguments.command, working_directory, timeout)
                        .await
                        .map_err(|error| format!("Failed to run bash command: {error}"))?;
                let (plain, ansi) = if content.contains('\u{1b}') {
                    (bash::strip_ansi_styles(&content), Some(content))
                } else {
                    (content, None)
                };
                Ok(ToolOutput {
                    items: vec![Content::Text(plain)],
                    successful,
                    presentation: ansi.map_or(Presentation::Plain, Presentation::Ansi),
                })
            }
            "grep" => Ok(ToolOutput::create_text(
                grep::search(parse_arguments(arguments)?, working_directory.to_path_buf()).await?,
            )),
            "find" => Ok(ToolOutput::create_text(
                find::find(parse_arguments(arguments)?, working_directory.to_path_buf()).await?,
            )),
            "write" => {
                let path =
                    write::write_file(parse_arguments(arguments)?, working_directory.to_path_buf())
                        .await?;
                Ok(ToolOutput::create_text(format!(
                    "Successfully wrote {path}"
                )))
            }
            "edit" => {
                let (path, original, updated) =
                    edit::edit_file(parse_arguments(arguments)?, working_directory.to_path_buf())
                        .await?;
                let diff = similar::TextDiff::from_lines(&original, &updated)
                    .unified_diff()
                    .header(&path, &path)
                    .to_string();
                Ok(ToolOutput {
                    items: vec![Content::Text(format!(
                        "Successfully edited {path}.\n{diff}"
                    ))],
                    successful: true,
                    presentation: Presentation::Diff { original, updated },
                })
            }
            "read" => execute_read(parse_arguments(arguments)?, working_directory).await,
            "ls" => {
                let arguments: DirectoryArguments = parse_arguments(arguments)?;
                let path = resolve_path(
                    working_directory,
                    Path::new(arguments.path.as_deref().unwrap_or(".")),
                )?;
                let content =
                    ls::list_directory(&path)
                        .await
                        .map_err(|error| match &arguments.path {
                            Some(requested) => {
                                format!("Failed to list directory {requested}: {error}")
                            }
                            None => format!("Failed to list directory: {error}"),
                        })?;
                Ok(ToolOutput::create_text(content))
            }
            _ => Err(format!("unknown tool: {name}")),
        }
    }
    .await
}

async fn execute_read(
    arguments: FileArguments,
    working_directory: &Path,
) -> Result<ToolOutput, String> {
    let path = resolve_path(working_directory, Path::new(&arguments.path))?;
    let image = read::read_image(&path)
        .await
        .map_err(|error| format!("Failed to read file {}: {error}", arguments.path))?;
    if let Some((description, image)) = image {
        return Ok(ToolOutput {
            items: vec![Content::Text(description), Content::Image(image)],
            successful: true,
            presentation: Presentation::Plain,
        });
    }
    let (content, preceding_content, line_count) = read::read_file_with_context(
        &path,
        arguments.offset,
        arguments.limit,
        arguments.byte_offset,
    )
    .await
    .map_err(|error| format!("Failed to read file {}: {error}", arguments.path))?;
    Ok(ToolOutput {
        items: vec![Content::Text(content)],
        successful: true,
        presentation: Presentation::Read {
            offset: arguments.offset.unwrap_or(1),
            line_count,
            preceding_content,
        },
    })
}

pub(crate) fn get_builtin_names() -> &'static [&'static str] {
    &[
        "edit", "bash", "ls", "read", "grep", "find", "write", "fetch",
    ]
}

pub(crate) fn is_builtin(name: &str) -> bool {
    get_builtin_names().contains(&name)
}

pub(crate) fn describe_tools(selected: &[String]) -> Vec<Value> {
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
