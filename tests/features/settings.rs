use crate::features::support::{build_app_snapshot, build_test_app};

use super::support::read_bottom_line;

#[test]
fn user_views_command_line_help() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
        .arg("--help")
        .output()
        .expect("Shodan starts");
    assert!(output.status.success());
    let help = String::from_utf8(output.stdout).expect("help is text");
    assert!(
        help.contains("--tools <NAMES>         Override built-in tools with comma-separated names")
    );
    assert!(
        help.contains("--mcp <NAMES>           Override MCP servers with comma-separated names")
    );
    assert!(help.contains(
        "--session <NUMBER>      Resume a saved session, starting with 0 for the latest"
    ));
    assert!(help.contains("Pass an empty value to --tools or --mcp to select none."));
    assert!(help.contains("--session cannot be combined with --system-prompt, --tools, or --mcp:"));
    assert!(help.contains("changing these selections would cause a cache miss"));
    assert!(help.contains("ask the model to summarize it, and start a new session"));
    assert!(
        help.lines()
            .any(|line| line.contains("Ctrl+S") && line.contains("Insert handoff template"))
    );
    for line in help.lines().skip_while(|line| *line != "Hotkeys:").skip(1) {
        let (_, description) = line
            .trim_start()
            .split_once("  ")
            .expect("a hotkey has a description");
        assert!(
            description.trim_start().starts_with(char::is_uppercase),
            "{line}"
        );
    }
    for hotkey in [
        "Enter",
        "Shift+Enter",
        "Escape",
        "Ctrl+C",
        "Ctrl+H",
        "Toggle help",
        "Tab",
        "Ctrl+S",
        "Ctrl+R",
        "Ctrl+E",
        "Ctrl+L",
        "Ctrl+Space",
        "Configured hotkey",
        "Page Up",
        "Page Down",
        "Ctrl+End",
        "Left",
        "Right",
        "Up",
        "Down",
        "Backspace",
    ] {
        assert!(help.contains(hotkey), "help includes {hotkey}");
    }
}

#[test]
fn user_views_help_without_home_directory() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
        .env_remove("HOME")
        .arg("--help")
        .output()
        .expect("Shodan starts");
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("Usage: shdn"));
}

#[test]
fn user_starts_with_invalid_configuration() {
    let home_directory = std::env::temp_dir().join(format!("shodan-home-{}", uuid::Uuid::new_v4()));
    let directory = home_directory.join(".shodan");
    std::fs::create_dir_all(&directory).expect("the settings directory can be created");
    std::fs::write(directory.join("settings.json"), "invalid JSON")
        .expect("the settings can be written");
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
        .arg("--state")
        .arg(home_directory.join(".shodan"))
        .output()
        .expect("Shodan starts");
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("Configuration"));
    assert!(error.contains("settings.json"));
    std::fs::remove_dir_all(home_directory).expect("the home directory can be removed");
}

#[tokio::test]
async fn user_starts_with_existing_settings() {
    let home_directory = std::env::temp_dir().join(format!("shodan-home-{}", uuid::Uuid::new_v4()));
    let directory = home_directory.join(".shodan");
    std::fs::create_dir_all(&directory).expect("the settings directory can be created");
    let address = "http://127.0.0.1:8080";
    let settings = serde_json::json!({
        "default_provider": "llama",
        "providers": {
            "llama": {
                "address": address,
                "default_model": "Inkling-2-Mini-UD-IQ3_XXS",
                "models": [
                    {
                        "name": "Inkling-2-Mini-UD-IQ3_XXS",
                        "thinking_level": "low"
                    }
                ]
            }
        }
    })
    .to_string();
    let path = directory.join("settings.json");
    std::fs::write(&path, &settings).expect("the settings can be written");
    let mut application = build_test_app(&home_directory).run();
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("Inkling-2-Mini-UD-IQ3_XXS"))
        .await;
    assert_eq!(
        std::fs::read_to_string(path).expect("the settings are readable"),
        settings
    );
    drop(application);
    std::fs::remove_dir_all(home_directory).expect("the home directory can be removed");
}

#[tokio::test]
async fn user_starts_with_existing_shodan_directory() {
    let home_directory = std::env::temp_dir().join(format!("shodan-home-{}", uuid::Uuid::new_v4()));
    let configuration_directory = home_directory.join(".shodan");
    std::fs::create_dir_all(&configuration_directory)
        .expect("the configuration directory can be created");
    let mut application = build_test_app(&home_directory).run();
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("Inkling-2-Mini-UD-IQ3_XXS"))
        .await;
    let configuration: serde_json::Value = serde_json::from_slice(
        &std::fs::read(configuration_directory.join("settings.json"))
            .expect("the provider configuration exists"),
    )
    .expect("the provider configuration is JSON");
    assert_eq!(configuration["default_provider"], "llama");
    assert_eq!(
        configuration["providers"]["llama"]["default_model"],
        "Inkling-2-Mini-UD-IQ3_XXS"
    );
    drop(application);
    std::fs::remove_dir_all(home_directory).expect("the home directory can be removed");
}

#[tokio::test]
async fn user_starts_shodan_for_first_time() {
    let home = tempfile::tempdir().expect("the test home can be created");
    let mut application = build_test_app(home.path()).run();
    application
        .wait_for_screen(|screen| {
            read_bottom_line(screen).contains("llama Inkling-2-Mini-UD-IQ3_XXS low")
        })
        .await;
    let path = application
        .get_home_directory()
        .join(".shodan/settings.json");
    let configuration: serde_json::Value =
        serde_json::from_slice(&std::fs::read(path).expect("the provider configuration exists"))
            .expect("the provider configuration is JSON");
    assert_eq!(configuration["default_provider"], "llama");
    assert_eq!(
        configuration["providers"]["llama"]["address"],
        "http://127.0.0.1:8080"
    );
    assert_eq!(
        configuration["providers"]["llama"]["default_model"],
        "Inkling-2-Mini-UD-IQ3_XXS"
    );
    assert_eq!(
        configuration["providers"]["llama"]["models"],
        serde_json::json!([{"name": "Inkling-2-Mini-UD-IQ3_XXS", "thinking_level": "low"}])
    );
}

#[tokio::test]
async fn user_chats_with_inkling_at_its_configured_thinking_level() {
    let (address, mut requests) = super::support::RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/watch_model_thinking/llama/v1-responses/0001.response.txt"
        ))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
            "default_provider": "llama",
            "providers": {
                "llama": {
                    "address": address,
                    "default_model": "Inkling-2-Mini-UD-IQ3_XXS",
                    "models": [
                        {
                            "name": "Inkling-2-Mini-UD-IQ3_XXS",
                            "thinking_level": "low"
                        }
                    ]
                }
            }
        }))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path()).run();
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("Inkling-2-Mini-UD-IQ3_XXS"))
        .await;
    application.send_message("Hello");
    let mut request = super::support::receive_request(&mut requests).await;
    assert_eq!(request.body["model"], "Inkling-2-Mini-UD-IQ3_XXS");
    assert_eq!(request.body["reasoning"]["effort"], "low");
    crate::features::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| {
            super::support::read_screen(screen).contains("Hello! How can I help you today?")
        })
        .await;
}

#[test]
fn user_starts_with_invalid_model_hotkey() {
    for hotkey in [
        serde_json::json!("ctrl+10"),
        serde_json::json!("alt+ctrl+b"),
        serde_json::json!("shift+b"),
        serde_json::json!("b"),
        serde_json::json!("ctrl+"),
        serde_json::json!("alt+é"),
        serde_json::json!(1),
    ] {
        let home = tempfile::tempdir().expect("the test home can be created");
        build_app_snapshot(home.path())
            .build_configuration(serde_json::json!({
                "default_provider": "llama",
                "providers": {"llama": {"address": "http://localhost:8080", "default_model": "model", "models": [{"name": "model", "hotkey": hotkey}]}}
            }))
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
            error.contains("llama/model") && error.contains("hotkey"),
            "{error}"
        );
        assert!(
            error.contains(
                &home
                    .path()
                    .join(".shodan/settings.json")
                    .display()
                    .to_string()
            ),
            "{error}"
        );
    }
}

#[test]
fn user_starts_with_duplicated_model_hotkey() {
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
            "default_provider": "llama",
            "providers": {
                "llama": {"address": "http://localhost:8080", "default_model": "local", "models": [{"name": "local", "hotkey": "ctrl+1"}]},
                "openai": {"default_model": "remote", "models": [{"name": "remote", "hotkey": "ctrl+1"}]}
            }
        }))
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
        error.contains("ctrl+1")
            && error.contains("llama/local")
            && error.contains("openai/remote"),
        "{error}"
    );
}

#[test]
fn user_starts_with_hotkey_assigned_to_model_and_prompt() {
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
            "default_provider": "llama",
            "providers": {"llama": {"address": "http://localhost:8080", "default_model": "model", "models": [{"name": "model", "hotkey": "alt+b"}]}}
        }))
        .build_file(".shodan/system-prompts/blender.md", "---\nhotkey: alt+b\ntools: []\nmcp_servers: []\n---\n")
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
        error.contains("alt+b") && error.contains("llama/model") && error.contains("blender"),
        "{error}"
    );
}

#[test]
fn user_assigns_hotkey_reserved_for_exit() {
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
            "default_provider": "llama",
            "providers": {"llama": {"address": "http://localhost:8080", "default_model": "model", "models": [{"name": "model", "hotkey": "ctrl+c"}]}}
        }))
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
        error.contains("reserved")
            && error.contains("ctrl+c")
            && error.contains("llama/model")
            && error.contains("Exit"),
        "{error}"
    );
}

#[test]
fn user_assigns_hotkey_reserved_for_help() {
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
            "default_provider": "llama",
            "providers": {"llama": {"address": "http://localhost:8080", "default_model": "model", "models": [{"name": "model", "hotkey": "ctrl+h"}]}}
        }))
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
        error.contains("reserved") && error.contains("ctrl+h") && error.contains("Toggle help"),
        "{error}"
    );
}

#[tokio::test]
async fn user_starts_with_existing_provider_configuration() {
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "openai",
        "providers": {"openai": {"default_model": "gpt-6.1-terra", "models": [{"name": "gpt-6.1-terra", "thinking_level": "high"}]}}
    }))
        .write()
        .expect("the application snapshot can be written");
    let path = home.path().join(".shodan/settings.json");
    let original = std::fs::read_to_string(&path).expect("settings are readable");
    let mut application = build_test_app(home.path()).run();
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("openai gpt-6.1-terra high"))
        .await;
    assert_eq!(
        std::fs::read_to_string(path).expect("settings are readable"),
        original
    );
}
