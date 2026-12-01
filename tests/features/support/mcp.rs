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
    let directory = home.join(".shodan/system-prompts");
    std::fs::create_dir_all(&directory).expect("prompt directory can be created");
    std::fs::write(directory.join("blender.md"), "---\norder: 0\ntools: [edit, bash, ls, read, grep, find, write]\nmcp_servers: [blender]\n---\n")
        .expect("prompt can be written");
}

pub struct MockedBlenderMcp {
    request_path: PathBuf,
}

impl MockedBlenderMcp {
    pub fn new(directory: &Path) -> Self {
        Self {
            request_path: directory.join("blender-mcp-requests.jsonl"),
        }
    }

    pub fn command(&self) -> Vec<String> {
        let fixtures =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/features/fixtures/mcp/blender");
        vec![
            env!("CARGO_BIN_EXE_mock-mcp-server").to_owned(),
            "scene".to_owned(),
            fixtures.join("get-scene-info.jsonl").display().to_string(),
            self.request_path.display().to_string(),
        ]
    }

    pub fn received_requests(&self) -> Vec<Value> {
        std::fs::read_to_string(&self.request_path)
            .expect("MCP requests are recorded")
            .lines()
            .map(|line| serde_json::from_str(line).expect("MCP request is valid JSON"))
            .collect()
    }
}

pub struct MockedMcp {
    transcript_path: PathBuf,
    status_path: PathBuf,
}

impl MockedMcp {
    pub fn new(directory: &Path, transcript_path: &Path) -> Self {
        Self {
            transcript_path: transcript_path.to_owned(),
            status_path: directory.join("mcp-replay-status.json"),
        }
    }

    pub fn command(&self) -> Vec<String> {
        vec![
            env!("CARGO_BIN_EXE_mock-mcp-server").to_owned(),
            "transcript".to_owned(),
            self.transcript_path.display().to_string(),
            self.status_path.display().to_string(),
        ]
    }

    pub fn assert_consumed(&self) -> Vec<Value> {
        let status: Value = serde_json::from_slice(
            &std::fs::read(&self.status_path).expect("MCP replay status is available"),
        )
        .expect("MCP replay status is valid JSON");
        assert!(
            status["error"].is_null(),
            "MCP replay error: {}",
            status["error"]
        );
        assert_eq!(
            status["position"], status["total"],
            "MCP transcript was not fully consumed"
        );
        status["requests"]
            .as_array()
            .expect("MCP requests are available")
            .clone()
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
