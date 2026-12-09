use crate::features::support::{build_app_snapshot, build_test_app};
use crossterm::event::KeyCode;
use ratatui::style::{Color, Modifier};
use shdn::settings::build_settings;
use std::path::Path;

use super::support::{
    MockedBlenderMcp, RecordedProvider, read_bottom_line, read_history, read_screen,
    receive_request, send_initial_recorded_response, send_recorded_response,
    send_remaining_recorded_response, send_response_bytes, wait_for_session_unlock,
};

fn write_system_prompt(home: &Path, name: &str, order: usize, tools: &str, instructions: &str) {
    let directory = home.join(".shodan/system-prompts");
    std::fs::create_dir_all(&directory).expect("system prompt directory can be created");
    std::fs::write(
        directory.join(format!("{name}.md")),
        format!("---\norder: {order}\ntools: [{tools}]\nmcp_servers: []\n---\n{instructions}\n"),
    )
    .expect("system prompt can be written");
}

#[tokio::test]
async fn user_starts_session_with_project_instructions() {
    let (address, mut requests) = RecordedProvider::new().start().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": address, "default_model": "model", "models": [{"name": "model"}]}}
    }))
        .write()
        .expect("the application snapshot can be written");
    let instructions = format!(
        "Inspect **bold** instructions {}\n\nFinal line",
        "with wrapped content ".repeat(7).trim_end()
    );
    write_system_prompt(home.path(), "inspect", 0, "read, grep", &instructions);
    let mut application = build_test_app(home.path()).with_terminal_size(60, 40).run();
    let screen = application
        .wait_for_screen(|screen| read_screen(screen).contains("Inspect bold instructions"))
        .await;
    let row_with = |text: &str| {
        (0..screen.area.height)
            .find(|&row| {
                (0..screen.area.width)
                    .map(|column| screen[(column, row)].symbol())
                    .collect::<String>()
                    .contains(text)
            })
            .expect("the system prompt line is visible")
    };
    let first_row = row_with("Inspect bold instructions");
    let instruction_row = row_with("Final line");
    let last_row = row_with("avoid broad searches");
    assert!(instruction_row > first_row + 2);
    for row in first_row - 1..=last_row + 1 {
        for column in 0..screen.area.width {
            assert_eq!(screen[(column, row)].bg, Color::Rgb(38, 34, 41));
            if row == first_row - 1 || row == last_row + 1 {
                assert_eq!(screen[(column, row)].symbol(), " ");
            } else if screen[(column, row)].symbol() != " " {
                assert_eq!(screen[(column, row)].fg, Color::Rgb(213, 170, 42));
            }
        }
    }
    assert!(screen[(8, first_row)].modifier.contains(Modifier::BOLD));
    application.send_message("Hello");
    let screen = application
        .wait_for_screen(|screen| read_history(screen).contains("Hello"))
        .await;
    let user_row = (0..screen.area.height)
        .find(|&row| {
            (0..screen.area.width)
                .map(|column| screen[(column, row)].symbol())
                .collect::<String>()
                .starts_with("Hello")
        })
        .expect("the user message is visible");
    for row in user_row - 1..=user_row + 1 {
        for column in 0..screen.area.width {
            assert_eq!(screen[(column, row)].bg, Color::Rgb(38, 34, 41));
        }
    }
    assert_eq!(screen[(0, user_row)].fg, Color::Rgb(200, 195, 185));
    let request = receive_request(&mut requests).await;
    assert_eq!(
        request.body["messages"][0]["content"],
        format!("{}\n\n{}", instructions, include_str!("../../AGENTS.md"))
    );
    let names: Vec<_> = request.body["tools"]
        .as_array()
        .expect("tools are present")
        .iter()
        .map(|tool| tool["function"]["name"].as_str().expect("tool has a name"))
        .collect();
    assert_eq!(names, ["grep", "read"]);
}

#[tokio::test]
async fn user_starts_session_with_workspace_and_project_instructions() {
    let (address, mut requests) = RecordedProvider::new().start().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": address, "default_model": "model", "models": [{"name": "model"}]}}
    }))
        .write()
        .expect("the application snapshot can be written");
    write_system_prompt(home.path(), "inspect", 0, "read", "Prompt instructions");
    let project_directory = home.path().join("project");
    std::fs::create_dir(&project_directory).expect("project directory can be created");
    std::fs::write(home.path().join("AGENTS.md"), "Workspace instructions\n")
        .expect("workspace instructions can be written");
    std::fs::write(
        project_directory.join("AGENTS.md"),
        "Project instructions\n",
    )
    .expect("project instructions can be written");
    let process = tokio::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
        .env("HOME", home.path())
        .current_dir(&project_directory)
        .args(["--prompt", "Hello"])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .expect("Shodan starts");
    let request = receive_request(&mut requests).await;
    assert_eq!(
        request.body["messages"][0]["content"],
        "Prompt instructions\n\nWorkspace instructions\n\nProject instructions\n"
    );
    send_recorded_response(&request).await;
    let output = process.wait_with_output().await.expect("Shodan exits");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[tokio::test]
async fn user_selects_system_prompt() {
    let (address, mut requests) = RecordedProvider::new().start().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": address, "default_model": "model", "models": [{"name": "model"}]}}
    }))
        .write()
        .expect("the application snapshot can be written");
    write_system_prompt(home.path(), "inspect", 0, "read", "Inspect instructions");
    write_system_prompt(home.path(), "change", 1, "write", "Change instructions");
    let application = build_test_app(home.path())
        .with_system_prompt("change")
        .run();
    application.send_message("Hello");
    let request = receive_request(&mut requests).await;
    assert!(
        request.body["messages"][0]["content"]
            .as_str()
            .expect("instructions are present")
            .starts_with("Change instructions")
    );
    let tools = request.body["tools"].as_array().expect("tools are present");
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0]["function"]["name"], "write");
}

#[tokio::test]
async fn user_switches_system_prompts() {
    let (address, mut requests) = RecordedProvider::new().start().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": address, "default_model": "model", "models": [{"name": "model"}]}}
    }))
        .write()
        .expect("the application snapshot can be written");
    write_system_prompt(home.path(), "change", 3, "write", "Change instructions");
    write_system_prompt(home.path(), "inspect", 2, "read", "Inspect instructions");
    let mut application = build_test_app(home.path()).run();
    application
        .wait_for_screen(|screen| read_screen(screen).starts_with("╰─ inspect "))
        .await;
    application.send_message("Hello");
    let request = receive_request(&mut requests).await;
    assert!(
        request.body["messages"][0]["content"]
            .as_str()
            .expect("instructions are present")
            .starts_with("Inspect instructions")
    );
    send_recorded_response(&request).await;
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains('⌛'))
        .await;
    application.enter_text("Draft");
    application.press_key(KeyCode::Tab);
    let screen = application
        .wait_for_screen(|screen| read_screen(screen).starts_with("╰─ change "))
        .await;
    assert!(!read_history(&screen).contains("Hello"));
    application.press_key(KeyCode::Enter);
    let request = receive_request(&mut requests).await;
    let messages = request.body["messages"]
        .as_array()
        .expect("messages are present");
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[1]["role"], "user");
    let input = messages[1]["content"].as_str().expect("input is text");
    assert!(input.ends_with("\nDraft"));
    assert!(input.len() > "\nDraft".len());
    send_recorded_response(&request).await;
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains('⌛'))
        .await;
    application.press_key(KeyCode::Tab);
    application
        .wait_for_screen(|screen| read_screen(screen).starts_with("╰─ blank "))
        .await;
    application.press_key(KeyCode::Tab);
    application
        .wait_for_screen(|screen| read_screen(screen).starts_with("╰─ inspect "))
        .await;
}

#[tokio::test]
async fn user_presses_tab_during_response() {
    let (address, mut requests) = RecordedProvider::new().start().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": address, "default_model": "model", "models": [{"name": "model"}]}}
    }))
        .write()
        .expect("the application snapshot can be written");
    write_system_prompt(home.path(), "inspect", 0, "read", "Inspect instructions");
    write_system_prompt(home.path(), "change", 1, "write", "Change instructions");
    let mut application = build_test_app(home.path()).run();
    application.send_message("Hello");
    let request = receive_request(&mut requests).await;
    send_initial_recorded_response(&request).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Hello"))
        .await;
    application.press_key(KeyCode::Tab);
    application.wait_for_next_frame().await;
    send_remaining_recorded_response(&request).await;
    let screen = application
        .wait_for_screen(|screen| read_bottom_line(screen).contains('⌛'))
        .await;
    assert!(read_screen(&screen).starts_with("╰─ inspect "));
    application.press_key(KeyCode::Tab);
    application
        .wait_for_screen(|screen| read_screen(screen).starts_with("╰─ change "))
        .await;
}

#[tokio::test]
async fn user_starts_without_prompt_files() {
    let (address, mut requests) = RecordedProvider::new().start().await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": address, "default_model": "model", "models": [{"name": "model"}]}}
    }))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path()).run();
    application
        .wait_for_screen(|screen| read_screen(screen).starts_with("╰─ blank "))
        .await;
    application.send_message("Hello");
    let request = receive_request(&mut requests).await;
    assert_eq!(request.body["messages"][0]["content"], "");
    assert_eq!(request.body["tools"], serde_json::json!([]));
}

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
async fn user_enables_mcp_server_for_prompt() {
    let (address, mut requests) = RecordedProvider::new().start().await;
    let server_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(server_home.path())
        .build_configuration(serde_json::json!({}))
        .write()
        .expect("the application snapshot can be written");
    let server = MockedBlenderMcp::new(server_home.path());
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": address, "default_model": "model", "models": [{"name": "model"}]}},
        "mcp": {"blender": {"command": server.command()}}
    }))
        .write()
        .expect("the application snapshot can be written");
    let prompt_directory = home.path().join(".shodan/system-prompts");
    std::fs::create_dir_all(&prompt_directory).expect("prompt directory can be created");
    std::fs::write(
        prompt_directory.join("inspect.md"),
        "---\norder: 0\ntools: []\nmcp_servers: [blender]\n---\nInspect the scene\n",
    )
    .expect("prompt can be written");
    let mut application = build_test_app(home.path())
        .with_terminal_size(120, 24)
        .run();
    application.send_message("Hello");
    let request = receive_request(&mut requests).await;
    let tools = request.body["tools"].as_array().expect("tools are present");
    assert!(
        tools
            .iter()
            .any(|tool| tool["function"]["name"] == "blender_get_scene_info")
    );
    send_recorded_response(&request).await;
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains('⌛'))
        .await;
    application.press_key(KeyCode::Tab);
    application
        .wait_for_screen(|screen| read_screen(screen).starts_with("╰─ blank "))
        .await;
    application.press_key(KeyCode::Enter);
    let request = receive_request(&mut requests).await;
    let tools = request.body["tools"].as_array().expect("tools are present");
    assert_eq!(tools.len(), 0);
}

#[tokio::test]
async fn user_starts_with_unavailable_mcp_server() {
    let (address, mut requests) = RecordedProvider::new().start().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": address, "default_model": "model", "models": [{"name": "model"}]}},
        "mcp": {"blender": {"command": ["/nonexistent/shodan-mcp-server"]}}
    }))
        .write()
        .expect("the application snapshot can be written");
    let prompt_directory = home.path().join(".shodan/system-prompts");
    std::fs::create_dir_all(&prompt_directory).expect("prompt directory can be created");
    std::fs::write(
        prompt_directory.join("inspect.md"),
        "---\norder: 0\ntools: [read]\nmcp_servers: [blender]\n---\nInspect the scene\n",
    )
    .expect("prompt can be written");
    let mut application = build_test_app(home.path())
        .with_terminal_size(120, 24)
        .run();
    application
        .wait_for_screen(|screen| read_screen(screen).contains("MCP"))
        .await;
    application.send_message("Hello");
    let request = receive_request(&mut requests).await;
    let tools = request.body["tools"].as_array().expect("tools are present");
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0]["function"]["name"], "read");
}

#[tokio::test]
async fn user_sends_openai_message_after_mcp_connection_error() {
    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let settings_path = home.path().join(".shodan/settings.json");
    let mut configuration: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&settings_path).expect("settings exist"))
            .expect("settings are valid");
    configuration["mcp"] = serde_json::json!({"missing": {"command": ["/nonexistent/mcp-server"]}});
    std::fs::write(
        &settings_path,
        serde_json::to_vec(&configuration).expect("settings serialize"),
    )
    .expect("settings can be written");
    let directory = home.path().join(".shodan/system-prompts");
    std::fs::create_dir_all(&directory).expect("prompt directory can be created");
    std::fs::write(
        directory.join("inspect.md"),
        "---\norder: 0\ntools: [read]\nmcp_servers: [missing]\n---\nInspect\n",
    )
    .expect("prompt can be written");
    let mut application = build_test_app(home.path())
        .with_terminal_size(120, 24)
        .run();
    application
        .wait_for_screen(|screen| read_history(screen).contains("missing"))
        .await;
    application.send_message("Hello");
    let request = receive_request(&mut requests).await;
    let input = request.body["input"].as_array().expect("input is present");
    assert_eq!(input.len(), 1);
    assert_eq!(input[0]["role"], "user");
    assert_eq!(input[0]["content"], "Hello");
}

#[tokio::test]
async fn user_calls_tool_from_selected_mcp_server() {
    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let other_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(other_home.path())
        .build_configuration(serde_json::json!({}))
        .write()
        .expect("the application snapshot can be written");
    let blender = MockedBlenderMcp::new(home.path());
    let other = MockedBlenderMcp::new(other_home.path());
    let settings_path = home.path().join(".shodan/settings.json");
    let mut configuration: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&settings_path).expect("settings exist"))
            .expect("settings are valid");
    configuration["mcp"] = serde_json::json!({
        "blender": {"command": blender.command()},
        "other": {"command": other.command()}
    });
    std::fs::write(
        &settings_path,
        serde_json::to_vec(&configuration).expect("settings serialize"),
    )
    .expect("settings can be written");
    let directory = home.path().join(".shodan/system-prompts");
    std::fs::create_dir_all(&directory).expect("prompt directory can be created");
    std::fs::write(
        directory.join("inspect.md"),
        "---\norder: 0\ntools: [read]\nmcp_servers: [other, blender]\n---\nInspect the scene\n",
    )
    .expect("prompt can be written");
    let application = build_test_app(home.path())
        .with_terminal_size(120, 24)
        .run();
    application.send_message("Describe the open Blender scene.");
    let request = receive_request(&mut requests).await;
    send_response_bytes(
        &request,
        include_str!("fixtures/openai/mcp/user_inspects_blender_scene/response-1.txt"),
    )
    .await;
    let request = receive_request(&mut requests).await;
    assert!(
        request.body["input"]
            .as_array()
            .expect("input is present")
            .iter()
            .any(|item| item["type"] == "function_call_output"
                && item["output"]
                    .as_str()
                    .is_some_and(|output| output.contains("Cube | mesh")))
    );
    assert!(
        blender
            .received_requests()
            .iter()
            .any(|request| request["method"] == "tools/call")
    );
    assert!(
        other
            .received_requests()
            .iter()
            .all(|request| request["method"] != "tools/call")
    );
}

#[tokio::test]
async fn user_starts_with_colliding_mcp_tools() {
    let (address, mut requests) = RecordedProvider::new().start().await;
    let server_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(server_home.path())
        .build_configuration(serde_json::json!({}))
        .write()
        .expect("the application snapshot can be written");
    let server = MockedBlenderMcp::new(server_home.path());
    let recording = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/features/fixtures/mcp/blender/get-scene-info.jsonl");
    let contents = std::fs::read_to_string(recording).expect("MCP recording exists");
    let renamed = contents.replace("\"name\":\"get_scene_info\"", "\"name\":\"scene_info\"");
    let renamed_recording = server_home.path().join("renamed-mcp.jsonl");
    std::fs::write(&renamed_recording, renamed).expect("MCP recording can be written");
    let renamed_command = vec![
        env!("CARGO_BIN_EXE_mock-mcp-server").to_owned(),
        "scene".to_owned(),
        renamed_recording.display().to_string(),
        server_home
            .path()
            .join("renamed-requests.jsonl")
            .display()
            .to_string(),
    ];
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": address, "default_model": "model", "models": [{"name": "model"}]}},
        "mcp": {"alpha": {"command": server.command()}, "alpha_get": {"command": renamed_command}}
    }))
        .write()
        .expect("the application snapshot can be written");
    let directory = home.path().join(".shodan/system-prompts");
    std::fs::create_dir_all(&directory).expect("prompt directory can be created");
    std::fs::write(
        directory.join("inspect.md"),
        "---\norder: 0\ntools: [read]\nmcp_servers: [alpha, alpha_get]\n---\nInspect the scene\n",
    )
    .expect("prompt can be written");
    let mut application = build_test_app(home.path())
        .with_terminal_size(160, 40)
        .run();
    application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains("alpha_get_scene_info") && history.contains("conflicts")
        })
        .await;
    application.send_message("Hello");
    let request = receive_request(&mut requests).await;
    let messages = request.body["messages"]
        .as_array()
        .expect("messages are present");
    assert_eq!(messages.len(), 2);
    let tools = request.body["tools"].as_array().expect("tools are present");
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0]["function"]["name"], "read");
}

#[tokio::test]
async fn user_connects_available_server_with_multiple_unavailable_servers() {
    let (address, mut requests) = RecordedProvider::new().start().await;
    let server_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(server_home.path())
        .build_configuration(serde_json::json!({}))
        .write()
        .expect("the application snapshot can be written");
    let server = MockedBlenderMcp::new(server_home.path());
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": address, "default_model": "model", "models": [{"name": "model"}]}},
        "mcp": {
            "blender": {"command": server.command()},
            "missing_first": {"command": ["/nonexistent/first-server"]},
            "missing_second": {"command": ["/nonexistent/second-server"]}
        }
    }))
        .write()
        .expect("the application snapshot can be written");
    let directory = home.path().join(".shodan/system-prompts");
    std::fs::create_dir_all(&directory).expect("prompt directory can be created");
    std::fs::write(directory.join("inspect.md"), "---\norder: 0\ntools: [write, read]\nmcp_servers: [missing_first, blender, missing_second]\n---\nInspect the scene\n")
        .expect("prompt can be written");
    let mut application = build_test_app(home.path())
        .with_terminal_size(160, 40)
        .run();
    application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains("missing_first") && history.contains("missing_second")
        })
        .await;
    application.send_message("Hello");
    let request = receive_request(&mut requests).await;
    let messages = request.body["messages"]
        .as_array()
        .expect("messages are present");
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[1]["content"], "Hello");
    let names = request.body["tools"]
        .as_array()
        .expect("tools are present")
        .iter()
        .map(|tool| tool["function"]["name"].as_str().expect("tool has a name"))
        .collect::<Vec<_>>();
    assert_eq!(&names[..2], ["read", "write"]);
    assert!(names[2..].iter().all(|name| name.starts_with("blender_")));
    assert!(names[2..].windows(2).all(|pair| pair[0] < pair[1]));
    send_recorded_response(&request).await;
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains('⌛'))
        .await;
    application.stop().await;
    wait_for_session_unlock(home.path()).await;
    let mut application = build_test_app(home.path())
        .with_arguments(&["--session", "0"])
        .with_terminal_size(160, 40)
        .run();
    application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains("missing_first") && history.contains("missing_second")
        })
        .await;
    application.send_message("Continue");
    let request = receive_request(&mut requests).await;
    let messages = request.body["messages"]
        .as_array()
        .expect("messages are present");
    assert!(
        messages
            .iter()
            .all(|message| !message.to_string().contains("missing_first")
                && !message.to_string().contains("missing_second"))
    );
    let resumed_names = request.body["tools"]
        .as_array()
        .expect("tools are present")
        .iter()
        .map(|tool| tool["function"]["name"].as_str().expect("tool has a name"))
        .collect::<Vec<_>>();
    assert_eq!(resumed_names, names);
}

#[tokio::test]
async fn user_resumes_session_after_changing_prompt() {
    let (address, mut requests) = RecordedProvider::new().start().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    super::support::build_app_snapshot(home.path())
        .build_llama(&address)
        .build_file(
            super::support::get_project_session_path("26-01-01_00-00-00-000.jsonl"),
            include_str!("fixtures/sessions/user_resumes_with_original_prompt.jsonl"),
        )
        .build_file(
            ".shodan/system-prompts/inspect.md",
            "---\norder: 0\ntools: [write]\nmcp_servers: []\n---\nChanged instructions\n",
        )
        .write()
        .expect("the application snapshot can be written");
    let mut application = super::support::build_test_app(home.path())
        .with_arguments(&["--session", "0"])
        .run();
    application
        .wait_for_screen(|screen| read_screen(screen).starts_with("╰─ inspect "))
        .await;
    application.send_message("Continue");
    let request = receive_request(&mut requests).await;
    assert_eq!(
        request.body["messages"][0]["content"],
        "Original instructions"
    );
    let tools = request.body["tools"].as_array().expect("tools are present");
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0]["function"]["name"], "read");
}

#[tokio::test]
async fn user_starts_with_no_enabled_tools() {
    let (address, mut requests) = RecordedProvider::new().start().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": address, "default_model": "model", "models": [{"name": "model"}]}}
    }))
        .write()
        .expect("the application snapshot can be written");
    write_system_prompt(home.path(), "inspect", 0, "", "Instructions");
    let application = build_test_app(home.path()).run();
    application.send_message("Hello");
    let request = receive_request(&mut requests).await;
    assert_eq!(request.body["tools"], serde_json::json!([]));
}

#[tokio::test]
async fn user_configures_duplicate_builtin_tools() {
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_llama("http://127.0.0.1:8080")
        .write()
        .expect("the application snapshot can be written");
    write_system_prompt(home.path(), "inspect", 0, "read, read", "Inspect");
    let error = match build_settings(home.path().to_owned(), Vec::new()) {
        Ok(_) => panic!("duplicate prompt tools must be rejected"),
        Err(error) => error.to_string(),
    };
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
    let error = match build_settings(
        home.path().to_owned(),
        ["--tools".to_owned(), "read,read".to_owned()],
    ) {
        Ok(_) => panic!("duplicate command-line tools must be rejected"),
        Err(error) => error.to_string(),
    };
    assert!(error.contains("Duplicate built-in tool: read"));
}

#[tokio::test]
async fn user_starts_with_invalid_prompt_configuration() {
    type InvalidPromptCase<'a> = (&'a str, &'a [(&'a str, &'a str)], &'a str);
    let cases: &[InvalidPromptCase<'_>] = &[
        (
            "unknown tool",
            &[(
                "inspect.md",
                "---\norder: 0\ntools: [unknown_tool]\nmcp_servers: []\n---\n",
            )],
            "unknown_tool",
        ),
        (
            "unknown server",
            &[(
                "inspect.md",
                "---\norder: 0\ntools: []\nmcp_servers: [missing]\n---\n",
            )],
            "missing",
        ),
        (
            "missing field",
            &[("inspect.md", "---\norder: 0\ntools: []\n---\n")],
            "mcp_servers",
        ),
        (
            "duplicate server",
            &[(
                "inspect.md",
                "---\norder: 0\ntools: []\nmcp_servers: [blender, blender]\n---\n",
            )],
            "duplicate MCP server: blender",
        ),
        (
            "reserved name",
            &[(
                "blank.md",
                "---\norder: 0\ntools: []\nmcp_servers: []\n---\n",
            )],
            "blank",
        ),
        (
            "duplicate order",
            &[
                (
                    "first.md",
                    "---\norder: 0\ntools: []\nmcp_servers: []\n---\n",
                ),
                (
                    "second.md",
                    "---\norder: 0\ntools: []\nmcp_servers: []\n---\n",
                ),
            ],
            "duplicate",
        ),
    ];
    for (scenario, files, expected_error) in cases {
        let home = tempfile::tempdir().expect("the test home can be created");
        build_app_snapshot(home.path())
            .build_configuration(serde_json::json!({
            "default_provider": "llama",
            "providers": {"llama": {"address": "http://127.0.0.1:8080", "default_model": "model", "models": [{"name": "model"}]}},
            "mcp": {"blender": {"command": ["blender-mcp-server"]}}
        }))
            .write()
            .expect("the application snapshot can be written");
        let directory = home.path().join(".shodan/system-prompts");
        std::fs::create_dir_all(&directory).expect("prompt directory can be created");
        for (name, contents) in *files {
            std::fs::write(directory.join(name), contents).expect("prompt can be written");
        }
        let error = match build_settings(home.path().to_owned(), Vec::new()) {
            Ok(_) => panic!("{scenario} must be rejected"),
            Err(error) => error.to_string(),
        };
        assert!(error.contains(expected_error), "{scenario}: {error}");
    }
}

#[tokio::test]
async fn user_resumes_session_after_deleting_prompt() {
    let (address, mut requests) = RecordedProvider::new().start().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    super::support::build_app_snapshot(home.path())
        .build_llama(&address)
        .build_file(
            super::support::get_project_session_path("26-01-01_00-00-00-000.jsonl"),
            include_str!("fixtures/sessions/user_resumes_with_original_prompt.jsonl"),
        )
        .write()
        .expect("the application snapshot can be written");
    let mut application = super::support::build_test_app(home.path())
        .with_arguments(&["--session", "0"])
        .run();
    application
        .wait_for_screen(|screen| read_screen(screen).starts_with("╰─ blank "))
        .await;
    application.send_message("Continue");
    let request = receive_request(&mut requests).await;
    assert_eq!(
        request.body["messages"][0]["content"],
        "Original instructions"
    );
    let tools = request.body["tools"].as_array().expect("tools are present");
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0]["function"]["name"], "read");
}

#[tokio::test]
async fn user_resumes_session_after_removing_mcp_server() {
    let (address, _requests) = RecordedProvider::new().start().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    super::support::build_app_snapshot(home.path())
        .build_llama(&address)
        .build_file(
            super::support::get_project_session_path("26-01-01_00-00-00-000.jsonl"),
            include_str!("fixtures/sessions/user_resumes_without_mcp_server.jsonl"),
        )
        .write()
        .expect("the application snapshot can be written");
    let output = tokio::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
        .env("HOME", home.path())
        .args(["--session", "0", "--prompt", "Continue"])
        .output()
        .await
        .expect("Shodan starts");
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("Saved MCP server is not configured: blender")
    );
}

#[tokio::test]
async fn user_overrides_prompt_tools() {
    let (address, mut requests) = RecordedProvider::new().start().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": address, "default_model": "model", "models": [{"name": "model"}]}}
    }))
        .write()
        .expect("the application snapshot can be written");
    write_system_prompt(home.path(), "inspect", 0, "write", "Inspect");
    let application = build_test_app(home.path())
        .with_arguments(&["--tools", "read,grep"])
        .run();
    application.send_message("Hello");
    let request = receive_request(&mut requests).await;
    let names: Vec<_> = request.body["tools"]
        .as_array()
        .expect("tools are present")
        .iter()
        .map(|tool| tool["function"]["name"].as_str().expect("tool has a name"))
        .collect();
    assert_eq!(names, ["grep", "read"]);
}

#[tokio::test]
async fn user_disables_prompt_tools_and_servers() {
    let (address, mut requests) = RecordedProvider::new().start().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": address, "default_model": "model", "models": [{"name": "model"}]}},
        "mcp": {"missing": {"command": ["/nonexistent/server"]}}
    }))
        .write()
        .expect("the application snapshot can be written");
    let directory = home.path().join(".shodan/system-prompts");
    std::fs::create_dir_all(&directory).expect("prompt directory can be created");
    std::fs::write(
        directory.join("inspect.md"),
        "---\norder: 0\ntools: [read]\nmcp_servers: [missing]\n---\nInspect\n",
    )
    .expect("prompt can be written");
    let application = build_test_app(home.path())
        .with_arguments(&["--tools", ""])
        .with_arguments(&["--mcp", ""])
        .run();
    application.send_message("Hello");
    let request = receive_request(&mut requests).await;
    assert_eq!(request.body["tools"], serde_json::json!([]));
}

#[tokio::test]
async fn user_resumes_session_with_command_line_tool_selection() {
    let (address, mut requests) = RecordedProvider::new().start().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    let server = MockedBlenderMcp::new(home.path());
    super::support::build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
            "default_provider": "llama",
            "providers": {"llama": {"address": address, "default_model": "model", "models": [{"name": "model"}]}},
            "mcp": {"blender": {"command": server.command()}}
        }))
        .build_file(super::support::get_project_session_path("26-01-01_00-00-00-000.jsonl"), include_str!("fixtures/sessions/user_resumes_with_saved_tools.jsonl"))
        .build_file(".shodan/system-prompts/default.md", "---\norder: 0\ntools: [write]\nmcp_servers: []\n---\nChanged prompt\n")
        .write()
        .expect("the application snapshot can be written");
    let application = super::support::build_test_app(home.path())
        .with_arguments(&["--session", "0"])
        .run();
    application.send_message("Continue");
    let request = receive_request(&mut requests).await;
    let tools = request.body["tools"].as_array().expect("tools are present");
    let names: Vec<_> = tools
        .iter()
        .map(|tool| {
            tool["function"]["name"]
                .as_str()
                .expect("the tool has a name")
        })
        .collect();
    assert_eq!(&names[..2], ["grep", "read"]);
    assert!(names[2..].iter().any(|name| name.starts_with("blender_")));
}

#[tokio::test]
async fn user_selects_unknown_tool_or_server() {
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": "http://127.0.0.1:8080", "default_model": "model", "models": [{"name": "model"}]}}
    }))
        .write()
        .expect("the application snapshot can be written");
    for option in ["--tools", "--mcp"] {
        let result = build_settings(
            home.path().to_owned(),
            [option, "unknown"].map(str::to_owned),
        );
        let error = match result {
            Ok(_) => panic!("unknown selection must be rejected"),
            Err(error) => error.to_string(),
        };
        assert!(error.contains("unknown"));
    }
}

#[tokio::test]
async fn user_attempts_to_override_resumed_tool_selection() {
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": "http://127.0.0.1:8080", "default_model": "model", "models": [{"name": "model"}]}}
    }))
        .write()
        .expect("the application snapshot can be written");
    for option in ["--tools", "--mcp"] {
        let result = build_settings(
            home.path().to_owned(),
            ["--session", "0", option, ""].map(str::to_owned),
        );
        let error = match result {
            Ok(_) => panic!("overriding a saved session must fail"),
            Err(error) => error.to_string(),
        };
        assert!(error.contains(&format!("{option} cannot be combined with --session")));
        assert!(error.contains("would cause a cache miss. Resume the session, ask the model to summarize it, and start a new session."));
    }
}
