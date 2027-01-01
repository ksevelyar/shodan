use std::fs;

#[derive(Clone)]
pub(crate) struct SystemPrompt {
    pub name: String,
    pub instructions: String,
    pub tools: Vec<String>,
    pub mcp_servers: Vec<String>,
    pub(crate) default: bool,
}

pub(crate) struct SystemPrompts {
    pub(crate) prompts: Vec<SystemPrompt>,
}

impl SystemPrompts {
    pub(crate) fn build_blank() -> SystemPrompt {
        SystemPrompt {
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
}

impl SystemPrompt {
    pub(crate) fn get_system_message(&self, working_directory: &std::path::Path) -> String {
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
