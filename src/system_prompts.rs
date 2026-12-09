use std::{collections::BTreeMap, fs, path::Path};

use serde::Deserialize;

use crate::{application::ApplicationError, settings::McpServer, tools};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Metadata {
    order: usize,
    tools: Vec<String>,
    mcp_servers: Vec<String>,
}

#[derive(Clone)]
pub(crate) struct SystemPrompt {
    pub name: String,
    pub instructions: String,
    pub tools: Vec<String>,
    pub mcp_servers: Vec<String>,
    order: usize,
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
                order: metadata.order,
            });
        }
        prompts.sort_by_key(|prompt| prompt.order);
        if let Some(pair) = prompts
            .windows(2)
            .find(|pair| pair[0].order == pair[1].order)
        {
            return Err(ApplicationError::Configuration(format!(
                "System prompts {} and {} have duplicate order {}",
                pair[0].name, pair[1].name, pair[0].order
            )));
        }
        prompts.push(Self::build_blank());
        Ok(Self { prompts })
    }

    fn build_blank() -> SystemPrompt {
        SystemPrompt {
            name: "blank".to_owned(),
            instructions: String::new(),
            tools: Vec::new(),
            mcp_servers: Vec::new(),
            order: 0,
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

    pub(crate) fn get_position(&self, name: &str) -> Option<usize> {
        self.prompts.iter().position(|prompt| prompt.name == name)
    }

    pub(crate) fn get_blank_position(&self) -> usize {
        self.prompts.len() - 1
    }

    pub(crate) fn get_next_position(&self, position: usize) -> usize {
        (position + 1) % self.prompts.len()
    }
    pub(crate) fn get(&self, position: usize) -> &SystemPrompt {
        &self.prompts[position]
    }
}

impl SystemPrompt {
    pub(crate) fn get_system_message(&self) -> String {
        if self.name == "blank" {
            return String::new();
        }
        let workspace_agents = fs::read_to_string("../AGENTS.md").unwrap_or_default();
        let project_agents = fs::read_to_string("AGENTS.md").unwrap_or_default();
        [
            self.instructions.trim_matches('\n'),
            workspace_agents.trim_matches('\n'),
            project_agents.trim_start_matches('\n'),
        ]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
    }
}
