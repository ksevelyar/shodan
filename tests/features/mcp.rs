use super::support::{
    MockedBlenderMcp, MockedMcp, RecordedProvider, configure_blender_server, read_history,
    receive_request, send_response_bytes,
};
use crate::features::support::{build_app_snapshot, build_test_app};

#[tokio::test]
async fn user_inspects_blender_scene() {
    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mocked_blender = MockedBlenderMcp::new(home.path());
    configure_blender_server(home.path(), mocked_blender.command());
    let mut application = build_test_app(home.path())
        .with_arguments(&["--mcp", "blender"])
        .with_terminal_size(120, 24)
        .run();
    application.send_message("Describe the open Blender scene. Call blender_get_scene_info with an empty object as its arguments, then answer using its result.");

    let first_request = receive_request(&mut requests).await;
    assert!(
        first_request.body["tools"]
            .as_array()
            .expect("tools are available")
            .iter()
            .any(|tool| tool["name"] == "blender_get_scene_info")
    );
    send_response_bytes(
        &first_request,
        include_str!("fixtures/openai/mcp/user_inspects_blender_scene/response-1.txt"),
    )
    .await;

    let second_request = receive_request(&mut requests).await;
    let input = second_request.body["input"]
        .as_array()
        .expect("input is available");
    assert!(input.iter().any(|item| item["type"] == "function_call" && item["name"] == "blender_get_scene_info"));
    assert!(
        input
            .iter()
            .any(|item| item["type"] == "function_call_output"
                && item["output"].as_str().is_some_and(
                    |output| output.contains("Cube | mesh") && output.contains("Light | light")
                ))
    );
    let screen = application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains("blender_get_scene_info")
                && history.contains("Cube")
                && history.contains("Light")
        })
        .await;
    assert!(read_history(&screen).contains("Camera"));
    send_response_bytes(
        &second_request,
        include_str!("fixtures/openai/mcp/user_inspects_blender_scene/response-2.txt"),
    )
    .await;
    application
        .wait_for_screen(|screen| {
            read_history(screen).contains("The open scene contains three objects")
        })
        .await;

    let received_requests = mocked_blender.received_requests();
    assert!(
        received_requests
            .iter()
            .any(|request| request["method"] == "tools/call"
                && request["params"]["name"] == "get_scene_info")
    );
}

#[cfg(unix)]
#[tokio::test]
async fn user_starts_shodan_with_diagnostic_message_from_mcp_server() {
    use std::os::unix::fs::PermissionsExt;

    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mocked_blender = MockedBlenderMcp::new(home.path());
    let command = mocked_blender.command();
    let server_path = home.path().join("blender-mcp-server");
    configure_blender_server(home.path(), vec!["blender-mcp-server".to_owned()]);
    std::fs::write(
        &server_path,
        format!(
            "#!/bin/sh\necho 'MCP startup diagnostic' >&2\nexec '{}' scene '{}' '{}'\n",
            command[0], command[2], command[3]
        ),
    )
    .expect("the MCP server can be created");
    std::fs::set_permissions(&server_path, std::fs::Permissions::from_mode(0o755))
        .expect("the MCP server can be executed");
    let search_path = format!(
        "{}:{}",
        home.path().display(),
        std::env::var("PATH").expect("the executable search path is available")
    );
    let process = tokio::process::Command::new(env!("CARGO_BIN_EXE_shodan"))
        .env("HOME", home.path())
        .env("PATH", search_path)
        .args([
            "--mcp",
            "blender",
            "--prompt",
            "Describe the open Blender scene.",
        ])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .expect("Shodan starts");
    let request = receive_request(&mut requests).await;
    assert!(
        request.body["tools"]
            .as_array()
            .expect("tools are available")
            .iter()
            .any(|tool| tool["name"] == "blender_get_scene_info")
    );
    send_response_bytes(
        &request,
        include_str!("fixtures/openai/mcp/user_inspects_blender_scene/response-2.txt"),
    )
    .await;
    let output = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        process.wait_with_output(),
    )
    .await
    .expect("Shodan exits promptly")
    .expect("Shodan exits");
    assert!(output.status.success());
    assert_eq!(String::from_utf8_lossy(&output.stderr), "");
}

#[tokio::test]
async fn user_creates_character_model_from_reference_image() {
    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let transcript = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/features/fixtures/mcp/blender/character-transcript.jsonl");
    let mocked_mcp = MockedMcp::new(home.path(), &transcript);
    configure_blender_server(home.path(), mocked_mcp.command());
    let mut application = build_test_app(home.path())
        .with_arguments(&["--mcp", "blender"])
        .with_terminal_size(160, 80)
        .run();
    application.paste_text("Create a low-poly 3D character model in Blender of the person wearing the pink jacket in tests/features/fixtures/mcp/blender/akira.png, using the image as a reference. Optimize the model for use in a 3D game, with a compact mesh and a recognizable silhouette, outfit, and jacket emblem. Interpret details that aren’t visible in the reference.\n\nSave the model as a .blend file and a preview as a .png file in /tmp/shodan/, and report both file paths.");
    application.press_key(crossterm::event::KeyCode::Enter);

    let initial_request = receive_request(&mut requests).await;
    send_response_bytes(
        &initial_request,
        include_str!("fixtures/openai/mcp/user_creates_character_model_from_reference_image/response-live-1.txt"),
    )
    .await;

    let status_request = receive_request(&mut requests).await;
    let input = status_request.body["input"]
        .as_array()
        .expect("provider input is available");
    assert!(
        input
            .iter()
            .any(|item| item["type"] == "function_call"
                && item["name"] == "blender_get_addon_status")
    );
    assert!(input.iter().any(|item| {
        item["type"] == "function_call_output"
            && item["output"]
                .as_str()
                .is_some_and(|output| output.contains("5.2.3 LTS"))
    }));
    application
        .wait_for_screen(|screen| read_history(screen).contains("5.2.3 LTS"))
        .await;
    send_response_bytes(
        &status_request,
        include_str!("fixtures/openai/mcp/user_creates_character_model_from_reference_image/response-live-2.txt"),
    )
    .await;

    for response in [
        include_str!(
            "fixtures/openai/mcp/user_creates_character_model_from_reference_image/response-live-3.txt"
        ),
        include_str!(
            "fixtures/openai/mcp/user_creates_character_model_from_reference_image/response-live-4.txt"
        ),
    ] {
        send_response_bytes(&receive_request(&mut requests).await, response).await;
    }

    let model_creation_request = receive_request(&mut requests).await;
    let input = model_creation_request.body["input"]
        .as_array()
        .expect("provider input is available");
    assert!(
        input.iter().any(|item| item["type"] == "function_call"
            && item["name"] == "blender_execute_blender_code")
    );
    assert!(input.iter().any(|item| {
        item["type"] == "function_call_output"
            && item["output"]
                .as_str()
                .is_some_and(|output| output.contains("Saved blend and preview"))
    }));
    application
        .wait_for_screen(|screen| read_history(screen).contains("Saved blend and preview"))
        .await;
    send_response_bytes(
        &model_creation_request,
        include_str!("fixtures/openai/mcp/user_creates_character_model_from_reference_image/response-live-5.txt"),
    )
    .await;

    let preview_request = receive_request(&mut requests).await;
    assert_preview_result(&preview_request.body);
    application
        .wait_for_screen(|screen| read_history(screen).contains("768x768"))
        .await;
    send_response_bytes(
        &preview_request,
        include_str!("fixtures/openai/mcp/user_creates_character_model_from_reference_image/response-live-8.txt"),
    )
    .await;
    application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains("Created the low-poly character with a pink jacket")
                && history.contains("capsule_rider.blend")
                && history.contains("capsule_rider_preview.png")
        })
        .await;
    mocked_mcp.assert_consumed();
}

fn assert_preview_result(request: &serde_json::Value) {
    let input = request["input"]
        .as_array()
        .expect("provider input is available");
    let look_call = input
        .iter()
        .find(|item| item["type"] == "function_call" && item["name"] == "blender_look")
        .expect("the model called blender_look");
    let look_result = input
        .iter()
        .find(|item| {
            item["type"] == "function_call_output" && item["call_id"] == look_call["call_id"]
        })
        .expect("the provider receives the blender_look result");
    let content = look_result["output"]
        .as_array()
        .expect("the result contains image and text blocks");
    assert_eq!(content.len(), 2);
    assert_eq!(content[0]["type"], "input_image");
    let transcript = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/features/fixtures/mcp/blender/character-transcript.jsonl");
    let image = super::support::recorded_mcp_image(&transcript);
    assert_eq!(
        content[0]["image_url"],
        format!("data:image/png;base64,{image}")
    );
    assert_eq!(content[1]["type"], "input_text");
    assert_eq!(
        content[1]["text"],
        "Image '/tmp/shodan/capsule_rider_preview.png', 900x900, shown at 768x768."
    );
}

fn assert_recorded_scene_messages(messages: &[serde_json::Value]) {
    assert!(
        messages
            .iter()
            .any(|entry| entry["direction"] == "client_to_server"
                && entry["message"]["method"] == "initialize")
    );
    assert!(
        messages
            .iter()
            .any(|entry| entry["direction"] == "server_to_client"
                && entry["message"]["result"]["serverInfo"].is_object())
    );
    assert!(
        messages
            .iter()
            .any(|entry| entry["message"]["method"] == "notifications/initialized")
    );
    assert!(
        messages
            .iter()
            .any(|entry| entry["message"]["method"] == "tools/list")
    );
    assert!(
        messages
            .iter()
            .any(|entry| entry["direction"] == "client_to_server"
                && entry["message"]["method"] == "tools/call"
                && entry["message"]["params"]["name"] == "get_scene_info")
    );
    let expected: serde_json::Value = serde_json::from_str(
        include_str!("fixtures/mcp/blender/get-scene-info.jsonl")
            .lines()
            .last()
            .expect("the real transcript contains a tool result"),
    )
    .expect("the recorded tool result is valid JSON");
    let result = messages
        .iter()
        .find(|entry| {
            entry["direction"] == "server_to_client"
                && entry["message"]["result"]["structuredContent"].is_object()
        })
        .expect("the complete tool result is recorded");
    assert_eq!(result["message"]["result"], expected["result"]);
}

#[cfg(unix)]
#[tokio::test]
async fn user_records_mcp_interactions() {
    use std::os::unix::fs::PermissionsExt;

    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    configure_blender_server(home.path(), vec!["blender-mcp-server".to_owned()]);
    let mocked_blender = MockedBlenderMcp::new(home.path());
    let command = mocked_blender.command();
    let server_path = home.path().join("blender-mcp-server");
    std::fs::write(
        &server_path,
        format!(
            "#!/bin/sh\nexec '{}' scene '{}' '{}'\n",
            command[0], command[2], command[3]
        ),
    )
    .expect("the MCP server can be created");
    std::fs::set_permissions(&server_path, std::fs::Permissions::from_mode(0o755))
        .expect("the MCP server can be executed");
    let search_path = format!(
        "{}:{}",
        home.path().display(),
        std::env::var("PATH").expect("the executable search path is available")
    );
    let process = tokio::process::Command::new(env!("CARGO_BIN_EXE_shodan"))
        .env("HOME", home.path())
        .env("PATH", &search_path)
        .current_dir(home.path())
        .args([
            "--record",
            "--mcp",
            "blender",
            "--prompt",
            "Describe the open Blender scene.",
        ])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .expect("Shodan starts");
    let request = receive_request(&mut requests).await;
    send_response_bytes(
        &request,
        include_str!("fixtures/openai/mcp/user_inspects_blender_scene/response-1.txt"),
    )
    .await;
    let request = receive_request(&mut requests).await;
    send_response_bytes(
        &request,
        include_str!("fixtures/openai/mcp/user_inspects_blender_scene/response-2.txt"),
    )
    .await;
    let output = tokio::time::timeout(
        std::time::Duration::from_secs(5),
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
    let recording_directory =
        super::responses_recording::get_session_recording_directory(home.path())
            .join("mcp/blender");
    let paths: Vec<_> = std::fs::read_dir(recording_directory)
        .expect("MCP recordings exist")
        .map(|entry| entry.expect("recording entry exists").path())
        .collect();
    assert_eq!(paths.len(), 1);
    let contents = std::fs::read_to_string(&paths[0]).expect("the transcript can be read");
    let messages: Vec<serde_json::Value> = contents
        .lines()
        .map(|line| serde_json::from_str(line).expect("each transcript line is JSON"))
        .collect();
    assert_recorded_scene_messages(&messages);
}

#[cfg(unix)]
#[tokio::test]
async fn user_sees_mcp_recording_error() {
    use std::os::unix::fs::PermissionsExt;

    let (address, _requests) = RecordedProvider::new().start_openai().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    configure_blender_server(home.path(), vec!["blender-mcp-server".to_owned()]);
    std::fs::write(home.path().join(".shodan/recordings"), "not a directory")
        .expect("recording path can be blocked");
    let mocked_blender = MockedBlenderMcp::new(home.path());
    let command = mocked_blender.command();
    let server_path = home.path().join("blender-mcp-server");
    std::fs::write(
        &server_path,
        format!(
            "#!/bin/sh\nexec '{}' scene '{}' '{}'\n",
            command[0], command[2], command[3]
        ),
    )
    .expect("the MCP server can be created");
    std::fs::set_permissions(&server_path, std::fs::Permissions::from_mode(0o755))
        .expect("the MCP server can be executed");
    let search_path = format!(
        "{}:{}",
        home.path().display(),
        std::env::var("PATH").expect("the executable search path is available")
    );
    let output = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        tokio::process::Command::new(env!("CARGO_BIN_EXE_shodan"))
            .env("HOME", home.path())
            .env("PATH", search_path)
            .current_dir(home.path())
            .args([
                "--record",
                "--mcp",
                "blender",
                "--prompt",
                "Describe the open Blender scene.",
            ])
            .output(),
    )
    .await
    .expect("Shodan exits promptly")
    .expect("Shodan starts");
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("recording"), "{error}");
    assert!(error.contains("recordings"), "{error}");
}

#[tokio::test]
async fn user_inspects_image_returned_with_mcp_tool_failure() {
    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let transcript = failed_image_transcript(home.path());
    let image = super::support::recorded_mcp_image(&transcript);
    let mocked_mcp = MockedMcp::new(home.path(), &transcript);
    configure_blender_server(home.path(), mocked_mcp.command());
    let mut application = build_test_app(home.path())
        .with_arguments(&["--mcp", "blender"])
        .with_terminal_size(160, 80)
        .run();
    application.paste_text("Create a low-poly 3D character model in Blender of the person wearing the pink jacket in tests/features/fixtures/mcp/blender/akira.png, using the image as a reference. Optimize the model for use in a 3D game, with a compact mesh and a recognizable silhouette, outfit, and jacket emblem. Interpret details that aren’t visible in the reference.\n\nSave the model as a .blend file and a preview as a .png file in /tmp/shodan/, and report both file paths.");
    application.press_key(crossterm::event::KeyCode::Enter);
    for response in [
        include_str!(
            "fixtures/openai/mcp/user_creates_character_model_from_reference_image/response-live-1.txt"
        ),
        include_str!(
            "fixtures/openai/mcp/user_creates_character_model_from_reference_image/response-live-2.txt"
        ),
        include_str!(
            "fixtures/openai/mcp/user_creates_character_model_from_reference_image/response-live-3.txt"
        ),
        include_str!(
            "fixtures/openai/mcp/user_creates_character_model_from_reference_image/response-live-4.txt"
        ),
        include_str!(
            "fixtures/openai/mcp/user_creates_character_model_from_reference_image/response-live-5.txt"
        ),
    ] {
        let request = receive_request(&mut requests).await;
        send_response_bytes(&request, response).await;
    }
    let request = receive_request(&mut requests).await;
    let input = request.body["input"]
        .as_array()
        .expect("provider input is available");
    let call = input
        .iter()
        .find(|item| item["type"] == "function_call" && item["name"] == "blender_look")
        .expect("the model calls blender_look");
    let result = input
        .iter()
        .find(|item| item["type"] == "function_call_output" && item["call_id"] == call["call_id"])
        .expect("the provider receives the tool result");
    let parts = result["output"]
        .as_array()
        .expect("the result contains failure, image, and text");
    assert_eq!(parts.len(), 3);
    assert_eq!(parts[0]["type"], "input_text");
    assert!(
        parts[0]["text"]
            .as_str()
            .expect("failure is text")
            .contains("failed")
    );
    assert_eq!(parts[1]["type"], "input_image");
    assert_eq!(
        parts[1]["image_url"],
        format!("data:image/png;base64,{image}")
    );
    assert_eq!(parts[2]["type"], "input_text");
    assert_eq!(parts[2]["text"], "Preview render failed.");
    let screen = application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains("Error: tool failed")
                && history.contains("768x768")
                && history.contains("Preview render failed.")
        })
        .await;
    let failure_row = (0..screen.area.height)
        .find(|row| {
            (0..screen.area.width)
                .map(|column| screen[(column, *row)].symbol())
                .collect::<String>()
                .contains("Error: tool failed")
        })
        .expect("the failure is visible");
    assert_eq!(
        screen[(0, failure_row)].bg,
        ratatui::style::Color::Rgb(73, 30, 39)
    );
    assert_eq!(
        screen[(0, failure_row)].fg,
        ratatui::style::Color::Rgb(200, 195, 185)
    );
    mocked_mcp.assert_consumed();
}

fn failed_image_transcript(directory: &std::path::Path) -> std::path::PathBuf {
    let original = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/features/fixtures/mcp/blender/character-transcript.jsonl"),
    )
    .expect("the MCP transcript exists");
    let mut transcript = String::new();
    let mut image_found = false;
    for line in original.lines() {
        let mut entry: serde_json::Value =
            serde_json::from_str(line).expect("MCP message is valid");
        if entry["message"]["result"]["content"]
            .as_array()
            .is_some_and(|content| content.iter().any(|block| block["type"] == "image"))
        {
            entry["message"]["result"]["isError"] = serde_json::json!(true);
            entry["message"]["result"]["content"][1]["text"] =
                serde_json::json!("Preview render failed.");
            image_found = true;
        }
        transcript.push_str(&serde_json::to_string(&entry).expect("MCP message serializes"));
        transcript.push('\n');
    }
    assert!(image_found);
    let path = directory.join("failed-image-transcript.jsonl");
    std::fs::write(&path, transcript).expect("the MCP transcript is written");
    path
}

#[tokio::test]
async fn user_receives_mcp_image_exceeding_dimension_limit() {
    use base64::Engine;

    let mut image_bytes = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(image::RgbaImage::new(8_001, 1))
        .write_to(&mut image_bytes, image::ImageFormat::Png)
        .expect("oversized image is encoded");
    let image_data = base64::engine::general_purpose::STANDARD.encode(image_bytes.into_inner());
    verify_mcp_image_limit(image_data, "8000 pixels").await;
}

#[tokio::test]
async fn user_receives_oversized_mcp_image() {
    use base64::Engine;

    let image = vec![0; 8 * 1024 * 1024 + 1];
    let image_data = base64::engine::general_purpose::STANDARD.encode(image);
    verify_mcp_image_limit(image_data, "8 MiB").await;
}

async fn verify_mcp_image_limit(image_data: String, expected_error: &str) {
    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let transcript = failed_image_transcript(home.path());
    let original = std::fs::read_to_string(&transcript).expect("MCP transcript exists");
    let mut updated = String::new();
    for line in original.lines() {
        let mut entry: serde_json::Value =
            serde_json::from_str(line).expect("MCP message is valid");
        if entry["message"]["result"]["content"]
            .as_array()
            .is_some_and(|content| content.iter().any(|block| block["type"] == "image"))
        {
            entry["message"]["result"]["isError"] = serde_json::json!(false);
            entry["message"]["result"]["content"][0]["data"] = serde_json::json!(image_data);
            entry["message"]["result"]["content"][1]["text"] = serde_json::json!("Preview image.");
        }
        updated.push_str(&serde_json::to_string(&entry).expect("MCP message serializes"));
        updated.push('\n');
    }
    std::fs::write(&transcript, updated).expect("MCP transcript is written");
    let mocked_mcp = MockedMcp::new(home.path(), &transcript);
    configure_blender_server(home.path(), mocked_mcp.command());
    let mut application = build_test_app(home.path())
        .with_arguments(&["--mcp", "blender"])
        .with_terminal_size(160, 80)
        .run();
    application.paste_text("Create a low-poly 3D character model in Blender of the person wearing the pink jacket in tests/features/fixtures/mcp/blender/akira.png, using the image as a reference. Optimize the model for use in a 3D game, with a compact mesh and a recognizable silhouette, outfit, and jacket emblem. Interpret details that aren’t visible in the reference.\n\nSave the model as a .blend file and a preview as a .png file in /tmp/shodan/, and report both file paths.");
    application.press_key(crossterm::event::KeyCode::Enter);
    for response in [
        include_str!(
            "fixtures/openai/mcp/user_creates_character_model_from_reference_image/response-live-1.txt"
        ),
        include_str!(
            "fixtures/openai/mcp/user_creates_character_model_from_reference_image/response-live-2.txt"
        ),
        include_str!(
            "fixtures/openai/mcp/user_creates_character_model_from_reference_image/response-live-3.txt"
        ),
        include_str!(
            "fixtures/openai/mcp/user_creates_character_model_from_reference_image/response-live-4.txt"
        ),
        include_str!(
            "fixtures/openai/mcp/user_creates_character_model_from_reference_image/response-live-5.txt"
        ),
    ] {
        let request = receive_request(&mut requests).await;
        send_response_bytes(&request, response).await;
    }
    let request = receive_request(&mut requests).await;
    let input = request.body["input"]
        .as_array()
        .expect("provider input is available");
    let call = input
        .iter()
        .find(|item| item["type"] == "function_call" && item["name"] == "blender_look")
        .expect("the model calls blender_look");
    let result = input
        .iter()
        .find(|item| item["type"] == "function_call_output" && item["call_id"] == call["call_id"])
        .expect("the provider receives the result");
    let output = result["output"].as_str().expect("the result is an error");
    assert!(output.contains(expected_error) && output.contains("Preview image."));
    application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains(expected_error) && history.contains("Preview image.")
        })
        .await;
    mocked_mcp.assert_consumed();
}
