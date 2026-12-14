use crate::features::support::build_app_snapshot;

#[tokio::test]
async fn user_attempts_to_override_saved_session_prompt() {
    let home = tempfile::tempdir().expect("the test home can be created");
    let output = tokio::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
        .env("HOME", home.path())
        .args(["--session", "0", "--system-prompt", "inspect"])
        .output()
        .await
        .expect("Shodan starts");
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("--system-prompt cannot be combined with --session because changing the system prompt would cause a cache miss. Resume the session, ask the model to summarize it, and start a new session."));
}

#[tokio::test]
async fn user_configures_duplicate_builtin_tools() {
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_llama("http://127.0.0.1:8080")
        .build_file(
            ".shodan/system-prompts/inspect.md",
            "---\ndefault: true\ntools: [read, read]\nmcp_servers: []\n---\nInspect\n",
        )
        .write()
        .expect("the application snapshot can be written");
    let output = tokio::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
        .arg("--state")
        .arg(home.path().join(".shodan"))
        .output()
        .await
        .expect("Shodan starts");
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("inspect.md"));
    assert!(error.contains("duplicate built-in tool: read"));
}

#[tokio::test]
async fn user_selects_duplicate_builtin_tools() {
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_llama("http://127.0.0.1:8080")
        .write()
        .expect("the application snapshot can be written");
    let output = tokio::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
        .arg("--state")
        .arg(home.path().join(".shodan"))
        .args(["--tools", "read,read"])
        .output()
        .await
        .expect("Shodan starts");
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("Duplicate built-in tool: read"));
}

#[test]
fn user_configures_unknown_builtin_tool() {
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_llama("http://127.0.0.1:8080")
        .build_file(
            ".shodan/system-prompts/inspect.md",
            "---\ndefault: true\ntools: [unknown_tool]\nmcp_servers: []\n---\n",
        )
        .write()
        .expect("the application snapshot can be written");
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
        .arg("--state")
        .arg(home.path().join(".shodan"))
        .output()
        .expect("Shodan starts");
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("unknown_tool"), "{error}");
}

#[test]
fn user_configures_unknown_mcp_server() {
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_llama("http://127.0.0.1:8080")
        .build_file(
            ".shodan/system-prompts/inspect.md",
            "---\ndefault: true\ntools: []\nmcp_servers: [missing]\n---\n",
        )
        .write()
        .expect("the application snapshot can be written");
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
        .arg("--state")
        .arg(home.path().join(".shodan"))
        .output()
        .expect("Shodan starts");
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("missing"), "{error}");
}

#[test]
fn user_omits_required_prompt_metadata() {
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_llama("http://127.0.0.1:8080")
        .build_file(
            ".shodan/system-prompts/inspect.md",
            "---\ndefault: true\ntools: []\n---\n",
        )
        .write()
        .expect("the application snapshot can be written");
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
        .arg("--state")
        .arg(home.path().join(".shodan"))
        .output()
        .expect("Shodan starts");
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("mcp_servers"), "{error}");
}

#[test]
fn user_configures_duplicate_mcp_servers() {
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
            "default_provider": "llama",
            "providers": {"llama": {"address": "http://127.0.0.1:8080", "default_model": "model", "models": [{"name": "model"}]}},
            "mcp": {"blender": {"command": ["blender-mcp-server"]}}
        }))
        .build_file(".shodan/system-prompts/inspect.md", "---\ndefault: true\ntools: []\nmcp_servers: [blender, blender]\n---\n")
        .write()
        .expect("the application snapshot can be written");
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
        .arg("--state")
        .arg(home.path().join(".shodan"))
        .output()
        .expect("Shodan starts");
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("duplicate MCP server: blender"), "{error}");
}

#[test]
fn user_configures_reserved_prompt_name() {
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_llama("http://127.0.0.1:8080")
        .build_file(
            ".shodan/system-prompts/blank.md",
            "---\ndefault: true\ntools: []\nmcp_servers: []\n---\n",
        )
        .write()
        .expect("the application snapshot can be written");
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
        .arg("--state")
        .arg(home.path().join(".shodan"))
        .output()
        .expect("Shodan starts");
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("blank"), "{error}");
}

#[test]
fn user_configures_duplicate_prompt_hotkeys() {
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_llama("http://127.0.0.1:8080")
        .build_file(
            ".shodan/system-prompts/first.md",
            "---\nhotkey: ctrl+b\ntools: []\nmcp_servers: []\n---\n",
        )
        .build_file(
            ".shodan/system-prompts/second.md",
            "---\nhotkey: ctrl+b\ntools: []\nmcp_servers: []\n---\n",
        )
        .write()
        .expect("the application snapshot can be written");
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
        .arg("--state")
        .arg(home.path().join(".shodan"))
        .output()
        .expect("Shodan starts");
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("duplicate hotkey ctrl+b"), "{error}");
}

#[test]
fn user_configures_reserved_prompt_hotkey() {
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_llama("http://127.0.0.1:8080")
        .build_file(
            ".shodan/system-prompts/inspect.md",
            "---\nhotkey: ctrl+c\ntools: []\nmcp_servers: []\n---\n",
        )
        .write()
        .expect("the application snapshot can be written");
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
        .arg("--state")
        .arg(home.path().join(".shodan"))
        .output()
        .expect("Shodan starts");
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("reserved hotkey"), "{error}");
}

#[test]
fn user_configures_multiple_default_prompts() {
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_llama("http://127.0.0.1:8080")
        .build_file(
            ".shodan/system-prompts/first.md",
            "---\ndefault: true\ntools: []\nmcp_servers: []\n---\n",
        )
        .build_file(
            ".shodan/system-prompts/second.md",
            "---\ndefault: true\ntools: []\nmcp_servers: []\n---\n",
        )
        .write()
        .expect("the application snapshot can be written");
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
        .arg("--state")
        .arg(home.path().join(".shodan"))
        .output()
        .expect("Shodan starts");
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(
        error.contains("System prompts first and second are both default"),
        "{error}"
    );
}

#[test]
fn user_configures_invalid_prompt_hotkey() {
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_llama("http://127.0.0.1:8080")
        .build_file(
            ".shodan/system-prompts/inspect.md",
            "---\nhotkey: ctrl+10\ntools: []\nmcp_servers: []\n---\n",
        )
        .write()
        .expect("the application snapshot can be written");
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
        .arg("--state")
        .arg(home.path().join(".shodan"))
        .output()
        .expect("Shodan starts");
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("hotkey"), "{error}");
}

#[test]
fn user_selects_unknown_builtin_tool() {
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_llama("http://127.0.0.1:8080")
        .write()
        .expect("the application snapshot can be written");
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
        .arg("--state")
        .arg(home.path().join(".shodan"))
        .args(["--tools", "read,unknown"])
        .output()
        .expect("Shodan starts");
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("unknown"), "{error}");
}

#[test]
fn user_selects_unknown_mcp_server() {
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_llama("http://127.0.0.1:8080")
        .write()
        .expect("the application snapshot can be written");
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
        .arg("--state")
        .arg(home.path().join(".shodan"))
        .args(["--mcp", "unknown"])
        .output()
        .expect("Shodan starts");
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("unknown"), "{error}");
}

#[test]
fn user_selects_unknown_system_prompt() {
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_llama("http://127.0.0.1:8080")
        .write()
        .expect("the application snapshot can be written");
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
        .arg("--state")
        .arg(home.path().join(".shodan"))
        .args(["--system-prompt", "unknown"])
        .output()
        .expect("Shodan starts");
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("Unknown system prompt: unknown"), "{error}");
}

#[test]
fn user_attempts_to_override_resumed_builtin_tools() {
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_llama("http://127.0.0.1:8080")
        .write()
        .expect("the application snapshot can be written");
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
        .arg("--state")
        .arg(home.path().join(".shodan"))
        .args(["--session", "0", "--tools", ""])
        .output()
        .expect("Shodan starts");
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(
        error.contains("--tools cannot be combined with --session"),
        "{error}"
    );
    assert!(error.contains("would cause a cache miss. Resume the session, ask the model to summarize it, and start a new session."), "{error}");
}

#[test]
fn user_attempts_to_override_resumed_mcp_servers() {
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_llama("http://127.0.0.1:8080")
        .write()
        .expect("the application snapshot can be written");
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
        .arg("--state")
        .arg(home.path().join(".shodan"))
        .args(["--session", "0", "--mcp", ""])
        .output()
        .expect("Shodan starts");
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(
        error.contains("--mcp cannot be combined with --session"),
        "{error}"
    );
    assert!(error.contains("would cause a cache miss. Resume the session, ask the model to summarize it, and start a new session."), "{error}");
}
