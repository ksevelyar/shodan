use std::{collections::BTreeMap, fs, path::Path};

use serde::Deserialize;

use super::{Hotkey, McpServer};
use crate::{
    agent::ApplicationError,
    sessions::{SystemPrompt, SystemPrompts},
    tools,
};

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
) -> Result<(SystemPrompts, Vec<(Hotkey, String)>), ApplicationError> {
    let directory = state_directory.join("system-prompts");
    let entries = match fs::read_dir(&directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok((
                SystemPrompts {
                    prompts: vec![SystemPrompts::build_blank()],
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
        if let Some(hotkey) = metadata.hotkey {
            hotkeys.push((hotkey, name.clone()));
        }
        prompts.push(SystemPrompt {
            name,
            instructions: instructions.to_owned(),
            tools: metadata.tools,
            mcp_servers: metadata.mcp_servers,
            default: metadata.default,
        });
    }
    validate(&mut prompts)?;
    prompts.push(SystemPrompts::build_blank());
    Ok((SystemPrompts { prompts }, hotkeys))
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
