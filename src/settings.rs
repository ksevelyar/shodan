mod hotkeys;
mod system_prompts;

pub(crate) use hotkeys::{
    ApplicationAction, CONFIGURED_HOTKEY_DESCRIPTION, Command, Hotkey, Hotkeys, InterfaceAction,
};
pub(crate) use system_prompts::{SystemPrompt, SystemPrompts};

use std::{
    collections::BTreeMap,
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
};

use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    application::ApplicationError,
    providers::{self, ModelSelection, ProviderSelection as ProviderChoice, ProviderSettings},
    sessions::Session,
};

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThinkingLevel {
    Minimal,
    Low,
    Medium,
    High,
    Xhigh,
    Max,
}

impl ThinkingLevel {
    pub fn as_provider_value(self) -> &'static str {
        match self {
            Self::Minimal => "minimal",
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Xhigh => "xhigh",
            Self::Max => "max",
        }
    }
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Model {
    pub name: String,
    pub thinking_level: Option<ThinkingLevel>,
    pub hotkey: Option<Hotkey>,
}

#[derive(Clone, Deserialize)]
pub(crate) struct ProxySettings {
    #[serde(deserialize_with = "deserialize_proxy_url")]
    url: reqwest::Url,
    providers: Vec<String>,
    #[serde(default = "enable_fetch_proxy_by_default")]
    fetch: bool,
}

fn enable_fetch_proxy_by_default() -> bool {
    true
}

fn deserialize_proxy_url<'de, Deserializer>(
    deserializer: Deserializer,
) -> Result<reqwest::Url, Deserializer::Error>
where
    Deserializer: serde::Deserializer<'de>,
{
    let url = String::deserialize(deserializer)?;
    reqwest::Url::parse(&url)
        .map_err(|error| serde::de::Error::custom(format!("invalid proxy.url: {error}")))
}

impl ProxySettings {
    pub fn validate(&self) -> io::Result<()> {
        if !matches!(self.url.scheme(), "socks5" | "socks5h")
            || self.url.host_str().is_none()
            || self.url.port().is_none()
        {
            return Err(io::Error::other(
                "proxy.url must be a SOCKS5 URL with a host and port",
            ));
        }
        if self.providers.iter().any(String::is_empty) {
            return Err(io::Error::other(
                "proxy.providers must contain provider names",
            ));
        }
        Ok(())
    }

    fn get_for_fetch(self) -> Option<reqwest::Url> {
        self.fetch.then_some(self.url)
    }

    pub fn get_for_provider(&self, provider: &str) -> Option<&reqwest::Url> {
        self.providers
            .iter()
            .any(|name| name == provider)
            .then_some(&self.url)
    }
}

#[derive(Deserialize)]
struct ModelConfiguration {
    default_model: String,
    models: Vec<Model>,
}

#[derive(Deserialize)]
struct LlamaConfiguration {
    address: String,
    #[serde(flatten)]
    models: ModelConfiguration,
}

#[derive(Deserialize)]
struct OpenaiConfiguration {
    address: Option<String>,
    authentication_address: Option<String>,
    #[serde(flatten)]
    models: ModelConfiguration,
}

#[derive(Deserialize)]
struct ProvidersConfiguration {
    llama: Option<LlamaConfiguration>,
    openai: Option<OpenaiConfiguration>,
    openrouter: Option<OpenrouterConfiguration>,
}

#[derive(Deserialize)]
struct OpenrouterConfiguration {
    address: Option<String>,
    api_key: Option<String>,
    #[serde(flatten)]
    models: ModelConfiguration,
}

#[derive(Clone, Deserialize)]
pub(crate) struct McpServer {
    pub command: Vec<String>,
}

#[derive(Deserialize)]
pub(crate) struct Settings {
    default_provider: String,
    providers: ProvidersConfiguration,
    pub proxy: Option<ProxySettings>,
    clipboard_command: Option<Vec<String>>,
    editor: Option<String>,
    #[serde(default)]
    mcp: BTreeMap<String, McpServer>,
}

pub(crate) enum Mode {
    Interactive,
    OpenaiLogin,
    SinglePrompt(String),
}

pub struct ApplicationSettings {
    pub(crate) state_directory: PathBuf,
    pub(crate) working_directory: PathBuf,
    pub(crate) provider: ProviderSettings,
    pub(crate) other_providers: Vec<ProviderSettings>,
    pub(crate) initial_selection: ModelSelection,
    pub(crate) record: bool,
    pub(crate) mode: Mode,
    pub(crate) clipboard_command: Option<Vec<String>>,
    pub(crate) editor: Option<String>,
    pub(crate) selected_session: Option<crate::sessions::SelectedSession>,
    pub(crate) system_prompts: SystemPrompts,
    pub(crate) hotkeys: Hotkeys,
    pub(crate) selected_prompt: Option<String>,
    pub(crate) mcp_servers: BTreeMap<String, McpServer>,
    pub(crate) webpage_proxy: Option<reqwest::Url>,
    pub(crate) retry_delays: Vec<std::time::Duration>,
}

struct ProviderSelection {
    kind: ProviderChoice,
    models: Vec<Model>,
    default_model: String,
}

impl ProviderSelection {
    fn resolve_model(
        &self,
        override_model: Option<&str>,
    ) -> Result<ModelSelection, ApplicationError> {
        let model = override_model.unwrap_or(&self.default_model);
        let provider = self.kind.get_name();
        if !self
            .models
            .iter()
            .any(|configured| configured.name == model)
        {
            return Err(ApplicationError::Configuration(format!(
                "Invalid provider or model selection: model not configured for {provider}: {model}"
            )));
        }
        Ok(ModelSelection {
            provider: provider.to_owned(),
            model: model.to_owned(),
        })
    }
}

pub enum CommandLine {
    Help,
    Version,
    Run(Box<Arguments>),
}

#[derive(Default)]
pub struct Arguments {
    state: Option<PathBuf>,
    working_directory: Option<PathBuf>,
    provider: Option<String>,
    model: Option<String>,
    record: bool,
    login: bool,
    prompt: Option<String>,
    session_number: Option<usize>,
    system_prompt: Option<String>,
    tools: Option<Vec<String>>,
    mcp: Option<Vec<String>>,
}

fn resolve_state_directory(arguments: &Arguments) -> Result<PathBuf, ApplicationError> {
    match &arguments.state {
        Some(directory) => Ok(directory.clone()),
        None => std::env::var_os("HOME")
            .map(PathBuf::from)
            .map(|home| home.join(".shodan"))
            .ok_or_else(|| {
                ApplicationError::Configuration("home directory is unavailable".to_owned())
            }),
    }
}

fn resolve_working_directory(arguments: &Arguments) -> Result<PathBuf, ApplicationError> {
    let directory = match &arguments.working_directory {
        Some(directory) => std::fs::canonicalize(directory),
        None => std::env::current_dir(),
    }
    .map_err(|error| {
        ApplicationError::Configuration(format!("Failed to resolve working directory: {error}"))
    })?;
    if !directory.is_dir() {
        return Err(ApplicationError::Configuration(format!(
            "Working directory is not a directory: {}",
            directory.display()
        )));
    }
    Ok(directory)
}

fn parse_working_directory(arguments: &mut impl Iterator<Item = String>) -> io::Result<PathBuf> {
    let value = arguments
        .next()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "--working-directory requires a nonempty path",
            )
        })?;
    Ok(PathBuf::from(value))
}

fn validate_arguments(arguments: &Arguments) -> Result<(), ApplicationError> {
    if arguments.session_number.is_some() {
        let conflict = if arguments.system_prompt.is_some() {
            Some(("--system-prompt", "the system prompt"))
        } else if arguments.tools.is_some() {
            Some(("--tools", "tools"))
        } else if arguments.mcp.is_some() {
            Some(("--mcp", "MCP servers"))
        } else {
            None
        };
        if let Some((option, selection)) = conflict {
            return Err(ApplicationError::Arguments(format!(
                "{option} cannot be combined with --session because changing {selection} would cause a cache miss. Resume the session, ask the model to summarize it, and start a new session."
            )));
        }
    }
    if arguments.login && arguments.session_number.is_some() {
        return Err(ApplicationError::Arguments(
            "login cannot be combined with --session".to_owned(),
        ));
    }
    if arguments.login && arguments.prompt.is_some() {
        return Err(ApplicationError::Arguments(
            "login cannot be combined with --prompt".to_owned(),
        ));
    }
    Ok(())
}

fn validate_tool_selections(
    arguments: &Arguments,
    settings: &Settings,
) -> Result<(), ApplicationError> {
    if let Some(tools) = &arguments.tools {
        let mut selected = std::collections::BTreeSet::new();
        for name in tools {
            if !crate::tools::is_builtin(name) {
                return Err(ApplicationError::Arguments(format!(
                    "Unknown built-in tool: {name}"
                )));
            }
            if !selected.insert(name) {
                return Err(ApplicationError::Arguments(format!(
                    "Duplicate built-in tool: {name}"
                )));
            }
        }
    }
    if let Some(servers) = &arguments.mcp {
        let mut selected = std::collections::BTreeSet::new();
        for name in servers {
            if !settings.mcp.contains_key(name) {
                return Err(ApplicationError::Arguments(format!(
                    "Unknown MCP server: {name}"
                )));
            }
            if !selected.insert(name) {
                return Err(ApplicationError::Arguments(format!(
                    "Duplicate MCP server: {name}"
                )));
            }
        }
    }
    Ok(())
}

fn build_hotkeys(
    settings: &Settings,
    system_prompts: &SystemPrompts,
) -> Result<Hotkeys, ApplicationError> {
    let mut hotkeys = Hotkeys::default();
    for (provider, models) in [
        (
            "llama",
            settings
                .providers
                .llama
                .as_ref()
                .map(|provider| &provider.models.models),
        ),
        (
            "openai",
            settings
                .providers
                .openai
                .as_ref()
                .map(|provider| &provider.models.models),
        ),
        (
            "openrouter",
            settings
                .providers
                .openrouter
                .as_ref()
                .map(|provider| &provider.models.models),
        ),
    ] {
        if let Some(models) = models {
            for model in models {
                if let Some(hotkey) = model.hotkey {
                    hotkeys.insert(
                        hotkey,
                        ApplicationAction::SelectModel {
                            provider: provider.to_owned(),
                            model: model.name.clone(),
                        },
                    )?;
                }
            }
        }
    }
    for (hotkey, name) in system_prompts.get_hotkeys() {
        hotkeys.insert(
            hotkey,
            ApplicationAction::SelectPrompt {
                name: name.to_owned(),
            },
        )?;
    }
    Ok(hotkeys)
}

fn validate_prompt(name: Option<&str>, prompts: &SystemPrompts) -> Result<(), ApplicationError> {
    if let Some(name) = name
        && prompts.get(name).is_none()
    {
        return Err(ApplicationError::Configuration(format!(
            "Unknown system prompt: {name}"
        )));
    }
    Ok(())
}

pub(crate) fn load_application_settings(
    arguments: Arguments,
) -> Result<ApplicationSettings, ApplicationError> {
    validate_arguments(&arguments)?;
    let state_directory = resolve_state_directory(&arguments)?;
    let working_directory = resolve_working_directory(&arguments)?;
    let settings = load_settings(&state_directory).map_err(|error| {
        ApplicationError::Configuration(format!("Failed to load configuration: {error}"))
    })?;
    validate_tool_selections(&arguments, &settings)?;
    let mut system_prompts = SystemPrompts::load(&state_directory, &settings.mcp)?;
    system_prompts.override_selections(arguments.tools.as_deref(), arguments.mcp.as_deref());
    let hotkeys = build_hotkeys(&settings, &system_prompts)?;
    validate_prompt(arguments.system_prompt.as_deref(), &system_prompts)?;
    let selected_session = arguments
        .session_number
        .map(|number| Session::select_saved_session(&state_directory, &working_directory, number))
        .transpose()?;
    let saved_selection = selected_session
        .as_ref()
        .map(crate::sessions::SelectedSession::get_selection);
    let provider = if arguments.login {
        Some("openai")
    } else if let Some((provider, _)) = saved_selection {
        Some(provider)
    } else {
        arguments.provider.as_deref()
    };
    let selection = settings
        .select_provider(provider, arguments.login)
        .map_err(|error| {
            ApplicationError::Configuration(format!("Invalid provider or model selection: {error}"))
        })?;
    let mode = if arguments.login {
        Mode::OpenaiLogin
    } else if let Some(prompt) = arguments.prompt {
        Mode::SinglePrompt(prompt)
    } else {
        Mode::Interactive
    };
    let mut other_providers = Vec::new();
    for provider_name in ["llama", "openai", "openrouter"] {
        if provider_name == selection.kind.get_name() {
            continue;
        }
        let configured = match provider_name {
            "llama" => settings.providers.llama.is_some(),
            "openai" => settings.providers.openai.is_some(),
            "openrouter" => settings.providers.openrouter.is_some(),
            _ => false,
        };
        if configured {
            let other = settings
                .select_provider(Some(provider_name), false)
                .map_err(|error| {
                    ApplicationError::Configuration(format!("Invalid provider selection: {error}"))
                })?;
            other_providers.push(ProviderSettings {
                state_directory: state_directory.clone(),
                proxy: settings
                    .proxy
                    .as_ref()
                    .and_then(|proxy| proxy.get_for_provider(provider_name))
                    .cloned(),
                selection: other.kind,
                models: other.models,
            });
        }
    }
    let initial_selection = selection.resolve_model(
        saved_selection
            .map(|(_, model)| model)
            .or(arguments.model.as_deref()),
    )?;
    Ok(ApplicationSettings {
        working_directory,
        state_directory: state_directory.clone(),
        provider: ProviderSettings {
            state_directory,
            models: selection.models,
            proxy: settings
                .proxy
                .as_ref()
                .and_then(|proxy| proxy.get_for_provider(selection.kind.get_name()))
                .cloned(),
            selection: selection.kind,
        },
        other_providers,
        initial_selection,
        record: arguments.record,
        mode,
        clipboard_command: settings.clipboard_command,
        editor: settings.editor,
        selected_session,
        system_prompts,
        hotkeys,
        selected_prompt: arguments.system_prompt,
        mcp_servers: settings.mcp,
        webpage_proxy: settings.proxy.and_then(ProxySettings::get_for_fetch),
        retry_delays: providers::default_retry_delays(),
    })
}

#[doc = "# Errors\nReturns an error if arguments are invalid."]
pub fn parse_command_line(
    arguments: impl IntoIterator<Item = String>,
) -> Result<CommandLine, ApplicationError> {
    parse_arguments(arguments)
        .map_err(|error| ApplicationError::Arguments(format!("Invalid arguments: {error}")))
}

fn parse_arguments(arguments: impl IntoIterator<Item = String>) -> io::Result<CommandLine> {
    let mut parsed = Arguments::default();
    let mut arguments = arguments.into_iter();
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "-h" | "--help" => return Ok(CommandLine::Help),
            "-v" | "--version" => return Ok(CommandLine::Version),
            "login" => {
                let provider = arguments.next().ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidInput, "login requires a provider")
                })?;
                if provider != "openai" {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        format!("unknown login provider: {provider}"),
                    ));
                }
                parsed.login = true;
            }
            "--state" => {
                let value = arguments.next().ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidInput, "--state requires a path")
                })?;
                if value.is_empty() {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "--state requires a nonempty path",
                    ));
                }
                parsed.state = Some(PathBuf::from(value));
            }
            "--working-directory" => {
                parsed.working_directory = Some(parse_working_directory(&mut arguments)?);
            }
            "--provider" => {
                parsed.provider = Some(arguments.next().ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidInput, "--provider requires a value")
                })?);
            }
            "--model" => {
                parsed.model = Some(arguments.next().ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidInput, "--model requires a value")
                })?);
            }
            "--prompt" => {
                parsed.prompt = Some(arguments.next().ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidInput, "--prompt requires a value")
                })?);
            }
            "--system-prompt" => {
                parsed.system_prompt = Some(arguments.next().ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "--system-prompt requires a value",
                    )
                })?);
            }
            "--tools" | "--mcp" => {
                let value = arguments.next().ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::InvalidInput,
                        format!("{argument} requires a value"),
                    )
                })?;
                let names = if value.is_empty() {
                    Vec::new()
                } else {
                    value.split(',').map(str::to_owned).collect()
                };
                if argument == "--tools" {
                    parsed.tools = Some(names);
                } else {
                    parsed.mcp = Some(names);
                }
            }
            "--session" => {
                let value = arguments.next().ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidInput, "--session requires a number")
                })?;
                parsed.session_number = Some(value.parse().map_err(|_| {
                    io::Error::new(
                        io::ErrorKind::InvalidInput,
                        format!("invalid session number: {value}"),
                    )
                })?);
            }
            "--record" => parsed.record = true,
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("unknown argument: {argument}"),
                ));
            }
        }
    }
    Ok(CommandLine::Run(Box::new(parsed)))
}

impl Settings {
    fn select_provider(
        &self,
        provider: Option<&str>,
        login: bool,
    ) -> io::Result<ProviderSelection> {
        let default_openai = if login && self.providers.openai.is_none() {
            Some(
                serde_json::from_value::<OpenaiConfiguration>(
                    providers::default_openai_definition(),
                )
                .map_err(io::Error::other)?,
            )
        } else {
            None
        };
        let provider = provider.unwrap_or(&self.default_provider);
        let (kind, configuration) = match provider {
            "llama" => {
                let configuration = self.providers.llama.as_ref().ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::InvalidInput,
                        format!("provider not configured: {provider}"),
                    )
                })?;
                (
                    ProviderChoice::Llama {
                        address: configuration.address.clone(),
                    },
                    &configuration.models,
                )
            }
            "openai" => {
                let configuration = self
                    .providers
                    .openai
                    .as_ref()
                    .or(default_openai.as_ref())
                    .ok_or_else(|| {
                        io::Error::new(
                            io::ErrorKind::InvalidInput,
                            format!("provider not configured: {provider}"),
                        )
                    })?;
                (
                    ProviderChoice::Openai {
                        address: configuration
                            .address
                            .clone()
                            .unwrap_or_else(|| "https://api.openai.com".to_owned()),
                        authentication_address: configuration
                            .authentication_address
                            .clone()
                            .unwrap_or_else(|| "https://auth.openai.com".to_owned()),
                    },
                    &configuration.models,
                )
            }
            "openrouter" => {
                let configuration = self.providers.openrouter.as_ref().ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::InvalidInput,
                        format!("provider not configured: {provider}"),
                    )
                })?;
                (
                    ProviderChoice::Openrouter {
                        api_key: configuration.api_key.clone(),
                        address: configuration
                            .address
                            .clone()
                            .unwrap_or_else(|| "https://openrouter.ai/api".to_owned()),
                    },
                    &configuration.models,
                )
            }
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("provider not configured or supported: {provider}"),
                ));
            }
        };
        Ok(ProviderSelection {
            kind,
            models: configuration.models.clone(),
            default_model: configuration.default_model.clone(),
        })
    }
}

const HANDOFF_FILE: &str = "handoff.md";
const DEFAULT_HANDOFF: &str = "Write a concise handoff for a new session. Include the current goal, progress, relevant context, and next steps. Exclude information already in AGENTS.md and discarded ideas.\n";

pub(crate) fn read_handoff(state_directory: &Path) -> io::Result<String> {
    fs::read_to_string(state_directory.join(HANDOFF_FILE))
}

fn create_configuration(state_directory: &Path) -> io::Result<()> {
    let directory = state_directory.to_path_buf();
    fs::create_dir_all(&directory)?;
    match OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(directory.join(HANDOFF_FILE))
    {
        Ok(mut file) => file.write_all(DEFAULT_HANDOFF.as_bytes())?,
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }
    let path = directory.join("settings.json");
    let configuration = json!({
        "default_provider": "llama",
        "proxy": {"url": "socks5h://127.0.0.1:2081", "providers": ["openai", "openrouter"], "fetch": true},
        "providers": {"llama": providers::default_llama_definition()}
    });
    match OpenOptions::new().write(true).create_new(true).open(path) {
        Ok(mut file) => {
            serde_json::to_writer_pretty(&mut file, &configuration)?;
            writeln!(file)?;
        }
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }
    Ok(())
}

fn read_configuration(path: &Path) -> io::Result<Value> {
    let contents = fs::read(path)?;
    let configuration: Value = serde_json::from_slice(&contents)
        .map_err(|error| invalid_configuration(path, &error.to_string()))?;
    if !configuration.is_object() {
        return Err(invalid_configuration(path, "expected a JSON object"));
    }
    Ok(configuration)
}

fn invalid_configuration(path: &Path, detail: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("Invalid configuration {}: {detail}", path.display()),
    )
}

fn validate_model_hotkeys(path: &Path, configuration: &Value) -> io::Result<()> {
    for provider in ["llama", "openai", "openrouter"] {
        let Some(models) = configuration["providers"][provider]["models"].as_array() else {
            continue;
        };
        for model in models {
            let Some(hotkey) = model.get("hotkey").filter(|value| !value.is_null()) else {
                continue;
            };
            let name = model
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("<unnamed>");
            serde_json::from_value::<Hotkey>(hotkey.clone()).map_err(|error| {
                invalid_configuration(path, &format!("model {provider}/{name}: {error}"))
            })?;
        }
    }
    Ok(())
}

pub(crate) fn load_settings(state_directory: &Path) -> io::Result<Settings> {
    create_configuration(state_directory)?;
    let path = state_directory.join("settings.json");
    let configuration = read_configuration(&path)?;
    validate_model_hotkeys(&path, &configuration)?;
    let settings: Settings = serde_json::from_value(configuration)
        .map_err(|error| invalid_configuration(&path, &error.to_string()))?;
    if let Some(proxy) = &settings.proxy {
        proxy
            .validate()
            .map_err(|error| invalid_configuration(&path, &error.to_string()))?;
    }
    Ok(settings)
}

pub(crate) fn add_provider(directory: &Path, provider: &str, definition: Value) -> io::Result<()> {
    let path = directory.join("settings.json");
    let mut configuration = read_configuration(&path)?;
    let providers = configuration
        .get_mut("providers")
        .and_then(Value::as_object_mut)
        .ok_or_else(|| invalid_configuration(&path, "providers must be an object"))?;
    if !providers.contains_key(provider) {
        providers.insert(provider.to_owned(), definition);
        let mut file = fs::File::create(path)?;
        serde_json::to_writer_pretty(&mut file, &configuration)?;
        writeln!(file)?;
    }
    Ok(())
}
