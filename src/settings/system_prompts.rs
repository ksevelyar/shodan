use std::{collections::BTreeMap, fs, path::Path};

use serde::Deserialize;

use super::{Hotkey, McpServer};
use crate::{application::ApplicationError, tools};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Metadata {
    #[serde(default)]
    default: bool,
    hotkey: Option<Hotkey>,
    tools: Vec<String>,
    mcp_servers: Vec<String>,
}

#[derive(Clone)]
pub(crate) struct SystemPrompt {
    pub name: String,
    pub instructions: String,
    pub tools: Vec<String>,
    pub mcp_servers: Vec<String>,
    default: bool,
    hotkey: Option<Hotkey>,
}

pub(crate) struct SystemPrompts {
    prompts: Vec<SystemPrompt>,
}

impl SystemPrompts {
    pub(crate) fn load(
        state_directory: &Path,
        servers: &BTreeMap<String, McpServer>,
    ) -> Result<Self, ApplicationError> {
        let directory = state_directory.join("system-prompts");
        let entries = match fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self {
                    prompts: vec![Self::build_blank()],
                });
            }
            Err(error) => {
                return Err(ApplicationError::Configuration(format!(
                    "Cannot read {}: {error}",
                    directory.display()
                )));
            }
        };
        let mut prompts = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|error| {
                ApplicationError::Configuration(format!(
                    "Cannot read {}: {error}",
                    directory.display()
                ))
            })?;
            let path = entry.path();
            if path.extension().is_none_or(|extension| extension != "md") {
                continue;
            }
            let name = path
                .file_stem()
                .and_then(|name| name.to_str())
                .ok_or_else(|| {
                    ApplicationError::Configuration(format!(
                        "Invalid prompt filename: {}",
                        path.display()
                    ))
                })?
                .to_owned();
            let invalid = |message: String| {
                ApplicationError::Configuration(format!(
                    "Invalid system prompt {}: {message}",
                    path.display()
                ))
            };
            if name == "blank" {
                return Err(invalid("blank is reserved".to_owned()));
            }
            let contents = fs::read_to_string(&path).map_err(|error| invalid(error.to_string()))?;
            let contents = contents
                .strip_prefix("---\n")
                .ok_or_else(|| invalid("missing metadata block".to_owned()))?;
            let (metadata, instructions) = contents
                .split_once("\n---\n")
                .ok_or_else(|| invalid("missing metadata closing delimiter".to_owned()))?;
            let metadata: Metadata =
                yaml_serde::from_str(metadata).map_err(|error| invalid(error.to_string()))?;
            let mut selected_tools = std::collections::BTreeSet::new();
            for name in &metadata.tools {
                if !tools::is_builtin(name) {
                    return Err(invalid(format!("unknown built-in tool: {name}")));
                }
                if !selected_tools.insert(name) {
                    return Err(invalid(format!("duplicate built-in tool: {name}")));
                }
            }
            let mut selected_servers = std::collections::BTreeSet::new();
            for name in &metadata.mcp_servers {
                if !servers.contains_key(name) {
                    return Err(invalid(format!("unknown MCP server: {name}")));
                }
                if !selected_servers.insert(name) {
                    return Err(invalid(format!("duplicate MCP server: {name}")));
                }
            }
            prompts.push(SystemPrompt {
                name,
                instructions: instructions.to_owned(),
                tools: metadata.tools,
                mcp_servers: metadata.mcp_servers,
                default: metadata.default,
                hotkey: metadata.hotkey,
            });
        }
        Self::validate(&mut prompts)?;
        prompts.push(Self::build_blank());
        Ok(Self { prompts })
    }

    fn validate(prompts: &mut [SystemPrompt]) -> Result<(), ApplicationError> {
        prompts.sort_by(|left, right| left.name.cmp(&right.name));
        let mut defaults = prompts.iter().filter(|prompt| prompt.default);
        if let (Some(first), Some(second)) = (defaults.next(), defaults.next()) {
            return Err(ApplicationError::Configuration(format!(
                "System prompts {} and {} are both default",
                first.name, second.name
            )));
        }
        Ok(())
    }

    fn build_blank() -> SystemPrompt {
        SystemPrompt {
            name: "blank".to_owned(),
            instructions: String::new(),
            tools: Vec::new(),
            mcp_servers: Vec::new(),
            default: false,
            hotkey: None,
        }
    }

    pub(crate) fn override_selections(
        &mut self,
        tools: Option<&[String]>,
        servers: Option<&[String]>,
    ) {
        for prompt in &mut self.prompts {
            if let Some(tools) = tools {
                prompt.tools = tools.to_vec();
            }
            if let Some(servers) = servers {
                prompt.mcp_servers = servers.to_vec();
            }
        }
    }

    pub(crate) fn get(&self, name: &str) -> Option<&SystemPrompt> {
        self.prompts.iter().find(|prompt| prompt.name == name)
    }

    pub(crate) fn get_blank(&self) -> &SystemPrompt {
        self.prompts
            .last()
            .expect("the blank prompt is always present")
    }

    pub(crate) fn get_default(&self) -> &SystemPrompt {
        self.prompts
            .iter()
            .find(|prompt| prompt.default)
            .unwrap_or_else(|| self.get_blank())
    }

    pub(crate) fn get_hotkeys(&self) -> impl Iterator<Item = (Hotkey, &str)> {
        self.prompts
            .iter()
            .filter_map(|prompt| prompt.hotkey.map(|hotkey| (hotkey, prompt.name.as_str())))
    }
}

impl SystemPrompt {
    pub(crate) fn get_system_message(&self) -> String {
        let working_directory_message = format!(
            "Current working directory: {}",
            std::env::current_dir()
                .expect("the current working directory is accessible")
                .display()
        );
        if self.name == "blank" {
            return working_directory_message;
        }
        let workspace_agents = fs::read_to_string("../AGENTS.md").unwrap_or_default();
        let project_agents = fs::read_to_string("AGENTS.md").unwrap_or_default();
        let mut parts = Vec::new();
        let instructions = self.instructions.trim_matches('\n');
        if !instructions.is_empty() {
            parts.push(instructions.to_owned());
        }
        for (heading, instructions) in [
            ("## Project AGENTS.MD", project_agents.as_str()),
            ("## Workspace AGENTS.MD", workspace_agents.as_str()),
        ] {
            let instructions = instructions.trim_matches('\n');
            if !instructions.is_empty() {
                parts.push(format!("{heading}\n\n{instructions}"));
            }
        }
        parts.push(working_directory_message);
        parts.join("\n\n")
    }
}
