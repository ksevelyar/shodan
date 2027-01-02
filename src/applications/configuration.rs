mod system_prompts;

pub(crate) use super::tui::hotkeys::{
    ApplicationAction, CONFIGURED_HOTKEY_DESCRIPTION, Command, Hotkey, Hotkeys, InterfaceAction,
};

use std::{
    collections::BTreeMap,
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
};

use self::system_prompts::SystemPrompt;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    agent::ApplicationError,
    applications::Arguments,
    providers::{
        self, Model, ProviderSelection as ProviderChoice, ProviderSettings, ThinkingLevel,
    },
    sessions::Session,
    tools::McpServer,
};

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfiguredModel {
    name: String,
    thinking_level: Option<ThinkingLevel>,
    hotkey: Option<Hotkey>,
    #[serde(default = "enable_images_by_default")]
    image: bool,
}

fn enable_images_by_default() -> bool {
    true
}

impl From<ConfiguredModel> for Model {
    fn from(model: ConfiguredModel) -> Self {
        Self {
            name: model.name,
            thinking_level: model.thinking_level,
            image: model.image,
        }
    }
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
struct LocalProviderConfiguration {
    address: String,
    default_model: String,
    models: Vec<ConfiguredModel>,
}

#[derive(Deserialize)]
struct OpenaiConfiguration {
    address: Option<String>,
    authentication_address: Option<String>,
    default_model: String,
    models: Vec<ConfiguredModel>,
}

#[derive(Deserialize)]
struct ProvidersConfiguration {
    llama: Option<LocalProviderConfiguration>,
    radiance: Option<LocalProviderConfiguration>,
    strata: Option<LocalProviderConfiguration>,
    openai: Option<OpenaiConfiguration>,
    openrouter: Option<OpenrouterConfiguration>,
}

#[derive(Deserialize)]
struct OpenrouterConfiguration {
    address: Option<String>,
    api_key: Option<String>,
    default_model: String,
    models: Vec<ConfiguredModel>,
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

#[derive(Clone)]
pub enum Mode {
    Tui,
    SinglePrompt { prompt: String, benchmark: bool },
}

pub struct LoadedSettings {
    pub(crate) builder: crate::agent::AgentBuilder,
    pub mode: Mode,
    pub(crate) login: bool,
    pub(crate) clipboard_command: Option<Vec<String>>,
    pub(crate) editor: Option<String>,
    pub(crate) hotkeys: Hotkeys,
    pub(crate) resumed_session: bool,
    pub(crate) prompt_tools: Option<Vec<String>>,
    pub(crate) prompt_servers: Option<Vec<String>>,
}

struct ProviderSelection {
    kind: ProviderChoice,
    models: Vec<Model>,
    default_model: String,
}

impl ProviderSelection {
    fn resolve_model(&self, override_model: Option<&str>) -> Result<Model, ApplicationError> {
        let model = override_model.unwrap_or(&self.default_model);
        let provider = self.kind.get_name();
        self.models
            .iter()
            .find(|configured| configured.name == model)
            .cloned()
            .ok_or_else(|| ApplicationError::Configuration(format!(
                "Invalid provider or model selection: model not configured for {provider}: {model}"
            )))
    }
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
    prompts: &[SystemPrompt],
) -> Result<Hotkeys, ApplicationError> {
    let mut hotkeys = Hotkeys::default();
    for (provider, models) in [
        (
            "llama",
            settings
                .providers
                .llama
                .as_ref()
                .map(|provider| &provider.models),
        ),
        (
            "radiance",
            settings
                .providers
                .radiance
                .as_ref()
                .map(|provider| &provider.models),
        ),
        (
            "strata",
            settings
                .providers
                .strata
                .as_ref()
                .map(|provider| &provider.models),
        ),
        (
            "openai",
            settings
                .providers
                .openai
                .as_ref()
                .map(|provider| &provider.models),
        ),
        (
            "openrouter",
            settings
                .providers
                .openrouter
                .as_ref()
                .map(|provider| &provider.models),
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
    for prompt in prompts {
        if let Some(hotkey) = prompt.hotkey {
            hotkeys.insert(
                hotkey,
                ApplicationAction::SelectPrompt {
                    name: prompt.name.clone(),
                },
            )?;
        }
    }
    Ok(hotkeys)
}

fn validate_prompt(name: Option<&str>, prompts: &[SystemPrompt]) -> Result<(), ApplicationError> {
    if let Some(name) = name
        && prompts.iter().all(|prompt| prompt.name != name)
    {
        return Err(ApplicationError::Configuration(format!(
            "Unknown system prompt: {name}"
        )));
    }
    Ok(())
}

fn build_other_providers(
    settings: &Settings,
    selected_provider: &str,
    state_directory: &Path,
) -> Result<Vec<ProviderSettings>, ApplicationError> {
    let mut other_providers = Vec::new();
    for provider_name in ["llama", "radiance", "strata", "openai", "openrouter"] {
        if provider_name == selected_provider {
            continue;
        }
        let configured = match provider_name {
            "llama" => settings.providers.llama.is_some(),
            "radiance" => settings.providers.radiance.is_some(),
            "strata" => settings.providers.strata.is_some(),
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
                state_directory: Some(state_directory.to_path_buf()),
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
    Ok(other_providers)
}

#[doc = "# Errors\nReturns an error if the application settings cannot be loaded."]
pub fn load_application_settings(arguments: Arguments) -> Result<LoadedSettings, ApplicationError> {
    let state_directory = resolve_state_directory(&arguments)?;
    let working_directory = resolve_working_directory(&arguments)?;
    let settings = load_settings(&state_directory).map_err(|error| {
        ApplicationError::Configuration(format!("Failed to load configuration: {error}"))
    })?;
    validate_tool_selections(&arguments, &settings)?;
    let mut system_prompts = system_prompts::load(&state_directory, &settings.mcp)?;
    system_prompts::override_selections(
        &mut system_prompts,
        arguments.tools.as_deref(),
        arguments.mcp.as_deref(),
    );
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
    let mode = arguments
        .prompt
        .map_or(Mode::Tui, |prompt| Mode::SinglePrompt {
            prompt,
            benchmark: arguments.benchmark,
        });
    let other_providers =
        build_other_providers(&settings, selection.kind.get_name(), &state_directory)?;
    let initial_model = selection.resolve_model(
        saved_selection
            .map(|(_, model)| model)
            .or(arguments.model.as_deref()),
    )?;
    let resumed_session = selected_session.is_some();
    let proxy = settings
        .proxy
        .as_ref()
        .and_then(|proxy| proxy.get_for_provider(selection.kind.get_name()))
        .cloned();
    let prompt_name = selected_session
        .as_ref()
        .map(crate::sessions::SelectedSession::get_prompt_name)
        .or(arguments.system_prompt.as_deref());
    let prompt = prompt_name
        .and_then(|name| system_prompts.iter().find(|prompt| prompt.name == name))
        .unwrap_or_else(|| {
            if selected_session.is_some() {
                system_prompts::get_blank(&system_prompts)
            } else {
                system_prompts::get_default(&system_prompts)
            }
        });
    let mut builder = crate::agent::AgentBuilder::new(selection.kind, initial_model)
        .with_persistent_sessions(&state_directory)
        .with_provider_state_directory(&state_directory)
        .with_working_directory(&working_directory)
        .with_prompt(prompt.resolve(&working_directory))
        .with_provider_models(selection.models)
        .with_other_providers(other_providers)
        .with_recording(arguments.record)
        .with_selected_session(selected_session)
        .with_mcp_servers(settings.mcp);
    if let Some(proxy) = proxy {
        builder = builder.with_provider_proxy(proxy);
    }
    if let Some(proxy) = settings.proxy.and_then(ProxySettings::get_for_fetch) {
        builder = builder.with_webpage_proxy(proxy);
    }
    Ok(LoadedSettings {
        mode,
        login: arguments.login,
        clipboard_command: settings.clipboard_command,
        editor: settings.editor,
        hotkeys,
        resumed_session,
        prompt_tools: arguments.tools,
        prompt_servers: arguments.mcp,
        builder,
    })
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
        let (kind, models, default_model) = match provider {
            "llama" | "radiance" | "strata" => {
                let configuration = match provider {
                    "llama" => &self.providers.llama,
                    "radiance" => &self.providers.radiance,
                    _ => &self.providers.strata,
                }
                .as_ref()
                .ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::InvalidInput,
                        format!("provider not configured: {provider}"),
                    )
                })?;
                let address = configuration.address.clone();
                let kind = match provider {
                    "llama" => ProviderChoice::Llama { address },
                    "radiance" => ProviderChoice::Radiance { address },
                    _ => ProviderChoice::Strata { address },
                };
                (kind, &configuration.models, &configuration.default_model)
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
                    &configuration.default_model,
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
                    &configuration.default_model,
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
            models: models.iter().cloned().map(Model::from).collect(),
            default_model: default_model.clone(),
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
    for provider in ["llama", "radiance", "strata", "openai", "openrouter"] {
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

pub(crate) fn load_prompt(
    state_directory: &Path,
    working_directory: &Path,
    servers: &BTreeMap<String, McpServer>,
    tools: Option<&[String]>,
    selected_servers: Option<&[String]>,
    name: &str,
) -> Result<crate::agent::Prompt, ApplicationError> {
    let mut prompt = system_prompts::load_selected(state_directory, servers, name)?;
    if let Some(tools) = tools {
        prompt.tools = tools.to_vec();
    }
    if let Some(servers) = selected_servers {
        prompt.mcp_servers = servers.to_vec();
    }
    Ok(prompt.resolve(working_directory))
}
