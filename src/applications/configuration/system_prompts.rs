use std::{collections::BTreeMap, fs, path::Path};

use serde::Deserialize;

use super::{Hotkey, McpServer};
use crate::{agent::ApplicationError, tools};

#[derive(Clone)]
pub(crate) struct PromptDefinition {
    pub name: String,
    pub instructions: String,
    pub tools: Vec<String>,
    pub mcp_servers: Vec<String>,
    pub(crate) default: bool,
}

pub(crate) struct PromptDefinitions {
    pub(crate) prompts: Vec<PromptDefinition>,
}

impl PromptDefinitions {
    pub(crate) fn build_blank() -> PromptDefinition {
        PromptDefinition {
            name: "blank".to_owned(),
            instructions: String::new(),
            tools: Vec::new(),
            mcp_servers: Vec::new(),
            default: false,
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

    pub(crate) fn get(&self, name: &str) -> Option<&PromptDefinition> {
        self.prompts.iter().find(|prompt| prompt.name == name)
    }

    pub(crate) fn get_blank(&self) -> &PromptDefinition {
        self.prompts
            .last()
            .expect("the blank prompt is always present")
    }

    pub(crate) fn get_default(&self) -> &PromptDefinition {
        self.prompts
            .iter()
            .find(|prompt| prompt.default)
            .unwrap_or_else(|| self.get_blank())
    }
}

impl PromptDefinition {
    fn build_instructions(&self, working_directory: &std::path::Path) -> String {
        let working_directory_message =
            format!("Current working directory: {}", working_directory.display());
        if self.name == "blank" {
            return working_directory_message;
        }
        let workspace_agents =
            fs::read_to_string(working_directory.join("../AGENTS.md")).unwrap_or_default();
        let project_agents =
            fs::read_to_string(working_directory.join("AGENTS.md")).unwrap_or_default();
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
                parts.push(format!("{heading}\n{instructions}"));
            }
        }
        parts.push(working_directory_message);
        parts.join("\n\n")
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Metadata {
    #[serde(default)]
    default: bool,
    hotkey: Option<Hotkey>,
    tools: Vec<String>,
    mcp_servers: Vec<String>,
}

pub(crate) fn load(
    state_directory: &Path,
    servers: &BTreeMap<String, McpServer>,
) -> Result<(PromptDefinitions, Vec<(Hotkey, String)>), ApplicationError> {
    let directory = state_directory.join("system-prompts");
    let entries = match fs::read_dir(&directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok((
                PromptDefinitions {
                    prompts: vec![PromptDefinitions::build_blank()],
                },
                Vec::new(),
            ));
        }
        Err(error) => {
            return Err(ApplicationError::Configuration(format!(
                "Cannot read {}: {error}",
                directory.display()
            )));
        }
    };
    let mut prompts = Vec::new();
    let mut hotkeys = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| {
            ApplicationError::Configuration(format!("Cannot read {}: {error}", directory.display()))
        })?;
        let path = entry.path();
        if path.extension().is_none_or(|extension| extension != "md") {
            continue;
        }
        let (prompt, hotkey) = read_prompt(&path, servers)?;
        if let Some(hotkey) = hotkey {
            hotkeys.push((hotkey, prompt.name.clone()));
        }
        prompts.push(prompt);
    }
    validate(&mut prompts)?;
    prompts.push(PromptDefinitions::build_blank());
    Ok((PromptDefinitions { prompts }, hotkeys))
}

fn read_prompt(
    path: &Path,
    servers: &BTreeMap<String, McpServer>,
) -> Result<(PromptDefinition, Option<Hotkey>), ApplicationError> {
    let name = path
        .file_stem()
        .and_then(|name| name.to_str())
        .ok_or_else(|| {
            ApplicationError::Configuration(format!("Invalid prompt filename: {}", path.display()))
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
    let contents = fs::read_to_string(path).map_err(|error| invalid(error.to_string()))?;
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
    Ok((
        PromptDefinition {
            name,
            instructions: instructions.to_owned(),
            tools: metadata.tools,
            mcp_servers: metadata.mcp_servers,
            default: metadata.default,
        },
        metadata.hotkey,
    ))
}

pub(crate) fn load_selected(
    state_directory: &Path,
    servers: &BTreeMap<String, McpServer>,
    name: &str,
) -> Result<PromptDefinition, ApplicationError> {
    if name == "blank" {
        return Ok(PromptDefinitions::build_blank());
    }
    if !matches!(
        Path::new(name).components().collect::<Vec<_>>().as_slice(),
        [std::path::Component::Normal(_)]
    ) {
        return Err(ApplicationError::Configuration(format!(
            "Unknown system prompt: {name}"
        )));
    }
    let path = state_directory
        .join("system-prompts")
        .join(format!("{name}.md"));
    read_prompt(&path, servers).map(|(prompt, _)| prompt)
}

fn validate(prompts: &mut [PromptDefinition]) -> Result<(), ApplicationError> {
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

impl PromptDefinition {
    pub(crate) fn resolve(&self, working_directory: &Path) -> crate::agent::Prompt {
        crate::agent::Prompt {
            name: self.name.clone(),
            instructions: Some(self.build_instructions(working_directory)),
            tools: self.tools.clone(),
            mcp_servers: self.mcp_servers.clone(),
        }
    }
}
