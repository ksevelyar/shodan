use super::support::{
    MockedMcp, RecordedProvider, configure_blender_server, read_history, receive_request,
};
use crate::features::support::{build_app_snapshot, build_test_app};
use std::path::Path;

const PROMPT: &str = "Create a low-poly blockout of the character in `tests/features/fixtures/assets/akira.png` using three colors.\n\nWhen finished, save the model as a `.blend` file and a preview as a `.png` file in `/tmp/shodan/`. Focus Blender on the character’s silhouette, show me the Blender viewport as a PNG limited to 256 KiB, and report both file paths. Do not apply the size limit to the saved preview file.";
const TRANSCRIPT: &str = "tests/features/fixtures/openai/akira_blockout/mcp-blender.jsonl";
const RESPONSES: [&str; 4] = [
    include_str!("fixtures/openai/akira_blockout/0001.response.txt"),
    include_str!("fixtures/openai/akira_blockout/0002.response.txt"),
    include_str!("fixtures/openai/akira_blockout/0003.response.txt"),
    include_str!("fixtures/openai/akira_blockout/0004.response.txt"),
];

fn get_blender_transcript() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(TRANSCRIPT)
}

#[tokio::test]
async fn user_creates_character_blockout_from_reference_image() {
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_response(RESPONSES[0])
        .with_response(RESPONSES[1])
        .with_response(RESPONSES[2])
        .with_response(RESPONSES[3])
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let transcript = get_blender_transcript();
    let blender = MockedMcp::new(&transcript);
    configure_blender_server(home.path(), blender.command());
    let mut application = build_test_app(home.path())
        .with_arguments(&[
            "--system-prompt",
            "blank",
            "--tools",
            "read",
            "--mcp",
            "blender",
        ])
        .with_terminal_size(160, 80)
        .run();
    application
        .wait_for_screen(super::support::is_mcp_status_hidden)
        .await;
    application.paste_text(PROMPT);
    application.press_key(crossterm::event::KeyCode::Enter);

    let mut request = receive_request(&mut requests).await;
    let tool_definitions = request.body["tools"].clone();
    crate::features::support::send_response(&mut request).await;
    let mut request = receive_request(&mut requests).await;
    assert_eq!(request.body["tools"], tool_definitions);
    assert!(
        request.body["input"]
            .as_array()
            .expect("provider input exists")
            .iter()
            .any(|item| item["type"] == "function_call" && item["name"] == "read")
    );
    application
        .wait_for_screen(|screen| read_history(screen).contains("assets/akira.png"))
        .await;
    crate::features::support::send_response(&mut request).await;

    let mut request = receive_request(&mut requests).await;
    let input = request.body["input"]
        .as_array()
        .expect("provider input exists");
    assert!(
        input.iter().any(|item| item["type"] == "function_call"
            && item["name"] == "blender_execute_blender_code")
    );
    assert!(input.iter().any(|item| {
        item["type"] == "function_call_output"
            && item["output"].as_str().is_some_and(|output| {
                output.contains("akira_character.blend") && output.contains("akira_preview.png")
            })
    }));
    application
        .wait_for_screen(|screen| read_history(screen).contains("akira_character.blend"))
        .await;
    crate::features::support::send_response(&mut request).await;

    let mut request = receive_request(&mut requests).await;
    let input = request.body["input"]
        .as_array()
        .expect("provider input exists");
    let call = input
        .iter()
        .find(|item| {
            item["type"] == "function_call"
                && item["name"] == "blender_get_screenshot_of_area_as_image"
        })
        .expect("the model requests the viewport");
    let result = input
        .iter()
        .find(|item| item["type"] == "function_call_output" && item["call_id"] == call["call_id"])
        .expect("the provider receives the viewport");
    let image = super::support::recorded_mcp_image(&transcript);
    let content = result["output"]
        .as_array()
        .expect("the viewport contains an image");
    assert_eq!(content.len(), 1);
    assert_eq!(content[0]["type"], "input_image");
    assert!(
        content[0]["image_url"]
            .as_str()
            .is_some_and(|url| url == format!("data:image/png;base64,{image}"))
    );
    crate::features::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains("akira_character.blend") && history.contains("akira_preview.png")
        })
        .await;
}

#[tokio::test]
async fn user_receives_mcp_image_with_image_disabled_model() {
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_response(RESPONSES[0])
        .with_response(RESPONSES[1])
        .with_response(RESPONSES[2])
        .with_response(RESPONSES[3])
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let settings_path = home.path().join(".shodan/settings.json");
    let mut settings: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&settings_path).expect("the settings can be read"))
            .expect("the settings are JSON");
    settings["providers"]["openai"]["models"][0]["image"] = false.into();
    std::fs::write(&settings_path, settings.to_string()).expect("the settings can be written");
    let transcript = get_blender_transcript();
    let blender = MockedMcp::new(&transcript);
    configure_blender_server(home.path(), blender.command());
    let mut application = build_test_app(home.path())
        .with_arguments(&[
            "--system-prompt",
            "blank",
            "--tools",
            "read",
            "--mcp",
            "blender",
        ])
        .with_terminal_size(160, 80)
        .run();
    application
        .wait_for_screen(super::support::is_mcp_status_hidden)
        .await;
    application.send_message(PROMPT);
    for _ in 0..3 {
        let mut request = receive_request(&mut requests).await;
        crate::features::support::send_response(&mut request).await;
    }
    let mut request = receive_request(&mut requests).await;
    let input = request.body["input"]
        .as_array()
        .expect("provider input exists");
    let call = input
        .iter()
        .find(|item| {
            item["type"] == "function_call"
                && item["name"] == "blender_get_screenshot_of_area_as_image"
        })
        .expect("the model requests the viewport");
    let result = input
        .iter()
        .find(|item| item["type"] == "function_call_output" && item["call_id"] == call["call_id"])
        .expect("the provider receives the viewport result");
    assert_eq!(
        result["output"],
        "Image omitted: the selected model does not support image input."
    );
    assert!(input.iter().any(|item| {
        item["type"] == "function_call_output"
            && item["output"]
                .as_str()
                .is_some_and(|text| text.contains("akira_character.blend"))
    }));
    application
        .wait_for_screen(|screen| {
            read_history(screen)
                .contains("Image omitted: the selected model does not support image input.")
        })
        .await;
    crate::features::support::send_response(&mut request).await;
}

#[tokio::test]
async fn user_records_mcp_interactions() {
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_response(RESPONSES[0])
        .with_response(RESPONSES[1])
        .with_response(RESPONSES[2])
        .with_response(RESPONSES[3])
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .build_file(
            "tests/features/fixtures/assets/akira.png",
            include_bytes!("fixtures/assets/akira.png"),
        )
        .write()
        .expect("the application snapshot can be written");
    let transcript = get_blender_transcript();
    let blender = MockedMcp::new(&transcript);
    configure_blender_server(home.path(), blender.command());
    let process = tokio::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
        .env("HOME", home.path())
        .current_dir(home.path())
        .args([
            "--record",
            "--system-prompt",
            "blank",
            "--tools",
            "read",
            "--mcp",
            "blender",
            "--prompt",
            PROMPT,
        ])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .expect("Shodan starts");
    for _ in RESPONSES {
        receive_request(&mut requests).await;
    }
    let output = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        process.wait_with_output(),
    )
    .await
    .expect("Shodan exits promptly")
    .expect("Shodan exits");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let directory =
        super::responses_recording::get_session_recording_directory(home.path(), home.path())
            .join("mcp/blender");
    let paths: Vec<_> = std::fs::read_dir(directory)
        .expect("MCP recordings exist")
        .map(|entry| entry.expect("recording entry exists").path())
        .collect();
    assert_eq!(paths.len(), 1);
    let actual = std::fs::read_to_string(&paths[0]).expect("the recording can be read");
    let expected = std::fs::read_to_string(transcript).expect("the transcript can be read");
    let parse = |contents: &str| {
        contents
            .lines()
            .map(|line| {
                serde_json::from_str::<serde_json::Value>(line)
                    .expect("each transcript line is JSON")
            })
            .collect::<Vec<_>>()
    };
    let actual = parse(&actual);
    let expected = parse(&expected);
    assert_eq!(actual.len(), expected.len());
    for (index, (actual, expected)) in actual.iter().zip(&expected).enumerate() {
        assert!(
            actual == expected,
            "MCP message {index} differs from the original recording"
        );
    }
}

fn configure_connection_scenarios(home: &Path, address: &str, command: &[String]) {
    build_app_snapshot(home)
        .build_configuration(serde_json::json!({
            "default_provider": "llama",
            "providers": {"llama": {"address": address, "default_model": "model", "models": [{"name": "model"}]}},
            "mcp": {"blender": {"command": command}}
        }))
        .build_file(".shodan/system-prompts/default.md", "---\ndefault: true\ntools: []\nmcp_servers: []\n---\nDefault\n")
        .build_file(".shodan/system-prompts/blender.md", "---\nhotkey: ctrl+b\ntools: []\nmcp_servers: [blender]\n---\nBlender\n")
        .build_file(".shodan/system-prompts/other.md", "---\nhotkey: ctrl+f\ntools: []\nmcp_servers: []\n---\nOther\n")
        .write()
        .expect("the application snapshot can be written");
}

fn get_retry_command(gate: &Path) -> Vec<String> {
    let server = MockedMcp::new(Path::new(super::support::BLENDER_TOOLS_TRANSCRIPT));
    let mut command = server.command();
    command.push("--require".to_owned());
    command.push(gate.display().to_string());
    command
}

async fn wait_for_process_exit(pid: &str) {
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let status = tokio::process::Command::new("/bin/sh")
                .args(["-c", "kill -0 \"$1\" 2>/dev/null", "sh", pid])
                .status()
                .await
                .expect("process can be checked");
            if !status.success() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the previous MCP server exits");
}

#[tokio::test]
async fn user_switches_to_prompt_while_mcp_server_connects() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/watch_model_thinking/0001.response.txt"
        ))
        .with_response(include_str!(
            "fixtures/llama/watch_model_thinking/0001.response.txt"
        ))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    let gate = home.path().join("release");
    let mut command = MockedMcp::new(Path::new(super::support::BLENDER_TOOLS_TRANSCRIPT)).command();
    command.push(gate.display().to_string());
    configure_connection_scenarios(home.path(), &address, &command);
    let mut application = build_test_app(home.path())
        .with_terminal_size(120, 30)
        .run();
    application.press_control_key('b');
    let screen = application
        .wait_for_screen(|screen| {
            super::support::read_screen(screen).starts_with("╰─ blender ")
                && super::support::read_bottom_line(screen).contains("MCP ")
        })
        .await;
    let status = super::support::read_bottom_line(&screen);
    let spinner = status.split_once("MCP ").expect("MCP spinner is visible").1;
    assert!(spinner.starts_with(['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏']));
    assert_eq!(spinner.chars().nth(1), Some(' '));
    application.send_message("Draft while connecting");
    application
        .wait_for_screen(|screen| {
            super::support::read_screen(screen).contains("Draft while connecting")
        })
        .await;
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(100), requests.recv())
            .await
            .is_err()
    );
    let pid_path = gate.with_extension("pid");
    let pid = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            if let Ok(pid) = std::fs::read_to_string(&pid_path) {
                break pid;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the MCP server starts");
    application.press_control_key('f');
    application
        .wait_for_screen(|screen| super::support::read_screen(screen).starts_with("╰─ other "))
        .await;
    wait_for_process_exit(&pid).await;
    std::fs::write(&gate, "ready").expect("connection can be released");
    application.press_key(crossterm::event::KeyCode::Enter);
    let mut request = receive_request(&mut requests).await;
    assert_eq!(
        request.body["tools"]
            .as_array()
            .expect("tools exist")
            .as_slice(),
        [] as [serde_json::Value; 0]
    );
    assert!(
        request.body["input"]
            .to_string()
            .contains("Draft while connecting")
    );
    super::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| super::support::read_bottom_line(screen).contains('⌛'))
        .await;
    application.press_control_key('b');
    application
        .wait_for_screen(|screen| {
            super::support::read_screen(screen).starts_with("╰─ blender ")
                && super::support::is_mcp_status_hidden(screen)
        })
        .await;
    application.send_message("Use Blender");
    let mut request = receive_request(&mut requests).await;
    assert!(
        request.body["tools"]
            .as_array()
            .expect("tools exist")
            .iter()
            .any(|tool| tool["name"]
                .as_str()
                .is_some_and(|name| name.starts_with("blender_")))
    );
    super::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| {
            let line = super::support::read_bottom_line(screen);
            line.contains('⌛') && !line.contains("MCP")
        })
        .await;
}

#[tokio::test]
async fn user_reconnects_after_mcp_connection_fails() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/watch_model_thinking/0001.response.txt"
        ))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    let gate = home.path().join("available");
    configure_connection_scenarios(home.path(), &address, &get_retry_command(&gate));
    let mut application = build_test_app(home.path())
        .with_terminal_size(120, 30)
        .run();
    application.press_control_key('b');
    application
        .wait_for_screen(|screen| {
            read_history(screen).contains("MCP server blender connection failed")
                && super::support::read_bottom_line(screen).contains("Tab to reconnect")
        })
        .await;
    application.send_message("Keep this draft");
    application
        .wait_for_screen(|screen| super::support::read_screen(screen).contains("Keep this draft"))
        .await;
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(100), requests.recv())
            .await
            .is_err()
    );
    std::fs::write(gate, "ready").expect("server can be enabled");
    application.press_key(crossterm::event::KeyCode::Tab);
    application
        .wait_for_screen(super::support::is_mcp_status_hidden)
        .await;
    application.press_key(crossterm::event::KeyCode::Enter);
    let request = receive_request(&mut requests).await;
    assert!(
        request.body["input"]
            .to_string()
            .contains("Keep this draft")
    );
}

#[tokio::test]
async fn user_reconnects_to_mcp_server_with_prompt_hotkey() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/watch_model_thinking/0001.response.txt"
        ))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    let gate = home.path().join("available");
    configure_connection_scenarios(home.path(), &address, &get_retry_command(&gate));
    let mut application = build_test_app(home.path())
        .with_terminal_size(120, 30)
        .run();
    application.press_control_key('b');
    application
        .wait_for_screen(|screen| {
            read_history(screen).contains("MCP server blender connection failed")
                && super::support::read_bottom_line(screen).contains("Tab to reconnect")
        })
        .await;
    std::fs::write(gate, "ready").expect("server can be enabled");
    application.press_control_key('b');
    application
        .wait_for_screen(super::support::is_mcp_status_hidden)
        .await;
    application.send_message("Hello");
    receive_request(&mut requests).await;
}

#[tokio::test]
async fn user_starts_with_mcp_enabled_prompt() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/watch_model_thinking/0001.response.txt"
        ))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    let gate = home.path().join("release");
    let mut command = MockedMcp::new(Path::new(super::support::BLENDER_TOOLS_TRANSCRIPT)).command();
    command.push(gate.display().to_string());
    configure_connection_scenarios(home.path(), &address, &command);
    let mut application = build_test_app(home.path())
        .with_arguments(&["--system-prompt", "blender"])
        .run();
    application
        .wait_for_screen(|screen| {
            super::support::read_screen(screen).starts_with("╰─ blender ")
                && super::support::read_bottom_line(screen).contains("MCP ")
        })
        .await;
    application.send_message("Start draft");
    application
        .wait_for_screen(|screen| super::support::read_screen(screen).contains("Start draft"))
        .await;
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(100), requests.recv())
            .await
            .is_err()
    );
    std::fs::write(gate, "ready").expect("connection can be released");
    application
        .wait_for_screen(super::support::is_mcp_status_hidden)
        .await;
    application.press_key(crossterm::event::KeyCode::Enter);
    let request = receive_request(&mut requests).await;
    assert!(request.body["input"].to_string().contains("Start draft"));
}
