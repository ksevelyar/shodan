use std::path::{Path, PathBuf};

use serde_json::Value;

pub fn configure_blender_server(home: &Path, command: impl AsRef<[String]>) {
    let settings_path = home.join(".shodan/settings.json");
    let mut settings: Value =
        serde_json::from_slice(&std::fs::read(&settings_path).expect("settings exist"))
            .expect("settings are valid");
    settings["mcp"] = serde_json::json!({"blender": {"command": command.as_ref()}});
    std::fs::write(
        &settings_path,
        serde_json::to_vec(&settings).expect("settings can be serialized"),
    )
    .expect("settings can be written");
}

pub const BLENDER_TOOLS_TRANSCRIPT: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/features/fixtures/blender_tools/mcp/blender/connection.jsonl"
);

pub struct MockedMcp {
    transcript_path: PathBuf,
}

impl MockedMcp {
    pub fn new(transcript_path: &Path) -> Self {
        Self {
            transcript_path: transcript_path.to_owned(),
        }
    }

    pub fn command(&self) -> Vec<String> {
        vec![
            env!("CARGO_BIN_EXE_mock-mcp-server").to_owned(),
            self.transcript_path.display().to_string(),
        ]
    }
}

pub fn recorded_mcp_image(transcript_path: &std::path::Path) -> String {
    let transcript = std::fs::read_to_string(transcript_path).expect("the MCP transcript exists");
    transcript
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).expect("MCP message is valid"))
        .find_map(|entry| {
            entry["message"]["result"]["content"]
                .as_array()?
                .iter()
                .find(|block| block["type"] == "image")
                .map(|block| {
                    block["data"]
                        .as_str()
                        .expect("image data is available")
                        .to_owned()
                })
        })
        .expect("the transcript contains an image")
}
