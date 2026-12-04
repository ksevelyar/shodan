mod model_selection;

use super::support::{
    RecordedProvider, create_home, read_bottom_line, read_screen, receive_request,
    run_test_application, send_recorded_response,
};
use crossterm::event::KeyCode;
use shodan::settings::build_settings;

#[tokio::test]
async fn user_resumes_session_with_mcp_image_result() {
    use super::support::{
        MockedMcp, configure_blender_server, create_openai_home, read_history, recorded_mcp_image,
        run_test_application_with_server, send_response_bytes,
    };

    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = create_openai_home(&address);
    let transcript_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/features/fixtures/mcp/blender/character-transcript.jsonl");
    let recorded_image = recorded_mcp_image(&transcript_path);
    let mocked_mcp = MockedMcp::new(home.path(), &transcript_path);
    configure_blender_server(home.path(), mocked_mcp.command());
    let settings = build_settings(home.path().to_owned(), Vec::new()).expect("settings are valid");
    let application = run_test_application_with_server(settings, 160, 80);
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
    let call_id = input
        .iter()
        .find(|item| item["type"] == "function_call" && item["name"] == "blender_look")
        .expect("the model calls blender_look")["call_id"]
        .as_str()
        .expect("call id is available")
        .to_owned();
    let result = input
        .iter()
        .find(|item| item["type"] == "function_call_output" && item["call_id"] == call_id)
        .expect("the provider receives the MCP result");
    assert!(
        result["output"]
            .as_array()
            .is_some_and(|parts| { parts.iter().any(|part| part["type"] == "input_image") })
    );
    drop(request);
    application.stop().await;

    let settings = build_settings(
        home.path().to_owned(),
        vec!["--session".to_owned(), "0".to_owned()],
    )
    .expect("settings are valid");
    let mut application = run_test_application_with_server(settings, 160, 80);
    application.press_control_end();
    application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains("768x768") && history.contains("capsule_rider_preview.png")
        })
        .await;
    application.send_message("Describe the preview again.");
    let request = receive_request(&mut requests).await;
    let input = request.body["input"]
        .as_array()
        .expect("provider input is available");
    let result = input
        .iter()
        .find(|item| item["type"] == "function_call_output" && item["call_id"] == call_id)
        .expect("the resumed result is available");
    let parts = result["output"]
        .as_array()
        .expect("the result contains image and text");
    assert_eq!(parts.len(), 2);
    assert_eq!(parts[0]["type"], "input_image");
    assert_eq!(
        parts[0]["image_url"],
        format!("data:image/png;base64,{recorded_image}")
    );
    assert_eq!(parts[1]["type"], "input_text");
    assert_eq!(
        parts[1]["text"],
        "Image '/tmp/shodan/capsule_rider_preview.png', 900x900, shown at 768x768."
    );
    assert!(
        input
            .iter()
            .any(|item| item["role"] == "user" && item["content"] == "Describe the preview again.")
    );
}

#[tokio::test]
async fn user_resumes_session() {
    let (address, mut requests) = RecordedProvider::new().start().await;
    let home = create_home(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": address, "default_model": "model", "models": [{"name": "model"}]}}
    }));
    let settings = build_settings(home.path().to_owned(), Vec::new()).expect("settings are valid");
    let mut application = run_test_application(settings);
    let first_message = format!("{} first message", "long conversation ".repeat(150));
    application.send_message(&first_message);
    let request = receive_request(&mut requests).await;
    send_recorded_response(&request).await;
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains('⏱'))
        .await;
    application.send_message("last saved message");
    let _request = receive_request(&mut requests).await;
    application.stop().await;
    super::support::wait_for_session_unlock(home.path()).await;
    let current_directory = std::env::current_dir().expect("the project directory is available");
    let sessions = home.path().join(".shodan/sessions").join(
        current_directory
            .strip_prefix("/")
            .expect("the project directory is absolute"),
    );
    assert_eq!(
        std::fs::read_dir(sessions)
            .expect("the session directory exists")
            .filter(|entry| entry.as_ref().is_ok_and(|entry| entry
                .path()
                .extension()
                .is_some_and(|extension| extension == "jsonl")))
            .count(),
        1
    );
    let settings = build_settings(
        home.path().to_owned(),
        vec!["--session".to_owned(), "0".to_owned()],
    )
    .expect("settings are valid");
    let mut application = run_test_application(settings);
    let screen = application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("llama model"))
        .await;
    assert!(read_screen(&screen).contains("last saved message"));
    application.send_message("second message");
    let request = receive_request(&mut requests).await;
    let messages = request.body["messages"]
        .as_array()
        .expect("messages are present");
    assert_eq!(messages[1]["content"], first_message);
    assert_eq!(
        messages.last().expect("the new message is present")["content"],
        "second message"
    );
}

fn saved_session_path(home_directory: &std::path::Path) -> std::path::PathBuf {
    let current_directory = std::env::current_dir().expect("the project directory is available");
    let directory = home_directory.join(".shodan/sessions").join(
        current_directory
            .strip_prefix("/")
            .expect("the project directory is absolute"),
    );
    std::fs::read_dir(directory)
        .expect("the session directory exists")
        .map(|entry| entry.expect("the session entry is readable").path())
        .find(|path| {
            path.extension()
                .is_some_and(|extension| extension == "jsonl")
        })
        .expect("the session file exists")
}

#[tokio::test]
async fn user_recovers_session_after_incomplete_save() {
    use std::io::Write;

    let (address, mut requests) = RecordedProvider::new().start().await;
    let home = create_home(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": address, "default_model": "model", "models": [{"name": "model"}]}}
    }));
    let settings = build_settings(home.path().to_owned(), Vec::new()).expect("settings are valid");
    let mut application = run_test_application(settings);
    application.send_message("first message");
    let request = receive_request(&mut requests).await;
    send_recorded_response(&request).await;
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains('⏱'))
        .await;
    application.stop().await;
    super::support::wait_for_session_unlock(home.path()).await;
    let path = saved_session_path(home.path());
    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .expect("the session file is writable");
    write!(file, "{{\"user_message\":{{\"content\":\"incomplete")
        .expect("the interrupted write is simulated");
    drop(file);
    let settings = build_settings(
        home.path().to_owned(),
        vec!["--session".to_owned(), "0".to_owned()],
    )
    .expect("the session can be recovered");
    let mut application = run_test_application(settings);
    application.send_message("second message");
    let request = receive_request(&mut requests).await;
    let messages = request.body["messages"]
        .as_array()
        .expect("messages are present");
    assert!(
        messages
            .iter()
            .any(|message| message["content"] == "first message")
    );
    assert!(
        messages
            .iter()
            .any(|message| message["content"] == "second message")
    );
    send_recorded_response(&request).await;
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains('⏱'))
        .await;
    application.stop().await;
    super::support::wait_for_session_unlock(home.path()).await;
    let settings = build_settings(
        home.path().to_owned(),
        vec!["--session".to_owned(), "0".to_owned()],
    )
    .expect("the continued session can be resumed");
    let application = run_test_application(settings);
    application.send_message("third message");
    let request = receive_request(&mut requests).await;
    let messages = request.body["messages"]
        .as_array()
        .expect("messages are present");
    assert!(
        messages
            .iter()
            .any(|message| message["content"] == "first message")
    );
    assert!(
        messages
            .iter()
            .any(|message| message["content"] == "second message")
    );
    assert!(
        messages
            .iter()
            .any(|message| message["content"] == "third message")
    );
}

#[tokio::test]
async fn user_resumes_session_with_interrupted_retries() {
    use super::support::{read_history, run_test_application_with_size};
    use std::io::Write;

    let (address, mut requests) = RecordedProvider::new().start().await;
    let home = create_home(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": address, "default_model": "model", "models": [{"name": "model"}]}}
    }));
    let settings = build_settings(home.path().to_owned(), Vec::new()).expect("settings are valid");
    let application = run_test_application(settings);
    application.send_message("first request");
    let _request = receive_request(&mut requests).await;
    application.stop().await;
    super::support::wait_for_session_unlock(home.path()).await;
    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .open(saved_session_path(home.path()))
        .expect("the session is writable");
    for record in [
        serde_json::json!({"retry": {"partial_response": {"content": "earlier partial", "thinking": ""}, "error": "earlier retry error", "cost": null}}),
        serde_json::json!({"failure": {"partial_response": null, "error": "earlier failure", "cost": null}}),
        serde_json::json!({"user_message": {"content": "second request", "provider": "llama", "model": "model"}}),
        serde_json::json!({"retry": {"partial_response": {"content": "discarded partial", "thinking": ""}, "error": "successful retry error", "cost": null}}),
        serde_json::json!({"response": {"content": "completed response", "thinking": "", "tool_calls": [], "provider_items": [], "statistics": {"prompt_tokens": 1, "cached_tokens": 0, "completion_tokens": 1, "usage_available": true, "response_time": null, "cost": null}}}),
        serde_json::json!({"user_message": {"content": "third request", "provider": "llama", "model": "model"}}),
        serde_json::json!({"retry": {"partial_response": {"content": "pending partial", "thinking": ""}, "error": "pending retry error", "cost": null}}),
    ] {
        writeln!(file, "{record}").expect("the session transition is written");
    }
    drop(file);
    let settings = build_settings(
        home.path().to_owned(),
        ["--session", "0"].map(str::to_owned),
    )
    .expect("the session can be resumed");
    let mut application = run_test_application_with_size(settings, 160, 80);
    let screen = application
        .wait_for_screen(|screen| read_history(screen).contains("pending retry error"))
        .await;
    let history = read_history(&screen);
    assert!(history.contains("earlier partial"));
    assert!(history.contains("earlier retry error"));
    assert!(history.contains("successful retry error"));
    assert!(history.contains("completed response"));
    assert!(history.contains("pending partial"));
    assert!(!history.contains("discarded partial"));
    application.send_message("continue");
    let request = receive_request(&mut requests).await;
    let messages = request.body["messages"].to_string();
    assert!(messages.contains("completed response"));
    assert!(!messages.contains("pending partial"));
    assert!(!messages.contains("retry error"));
}

#[tokio::test]
async fn user_selects_older_session() {
    let (address, mut requests) = RecordedProvider::new().start().await;
    let home = create_home(
        serde_json::json!({"default_provider":"llama", "providers":{"llama":{"address":address, "default_model":"model", "models":[{"name":"model"}]}}}),
    );
    for message in ["first message", "second message"] {
        let settings =
            build_settings(home.path().to_owned(), Vec::new()).expect("settings are valid");
        let mut application = run_test_application(settings);
        application.send_message(message);
        let request = receive_request(&mut requests).await;
        send_recorded_response(&request).await;
        application
            .wait_for_screen(|screen| read_bottom_line(screen).contains('⏱'))
            .await;
        application.stop().await;
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    let settings = build_settings(
        home.path().to_owned(),
        vec!["--session".to_owned(), "1".to_owned()],
    )
    .expect("settings are valid");
    let mut application = run_test_application(settings);
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("llama model"))
        .await;
    for _ in 0..20 {
        application.press_key(KeyCode::PageUp);
    }
    application
        .wait_for_screen(|screen| read_screen(screen).contains("first message"))
        .await;
    application.send_message("updated message");
    let request = receive_request(&mut requests).await;
    send_recorded_response(&request).await;
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains('⏱'))
        .await;
    application.stop().await;
    super::support::wait_for_session_unlock(home.path()).await;
    let settings = build_settings(
        home.path().to_owned(),
        vec!["--session".to_owned(), "0".to_owned()],
    )
    .expect("settings are valid");
    let mut application = run_test_application(settings);
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("llama model"))
        .await;
    for _ in 0..20 {
        application.press_key(KeyCode::PageUp);
    }
    application
        .wait_for_screen(|screen| read_screen(screen).contains("first message"))
        .await;
    application.send_message("verify");
    let request = receive_request(&mut requests).await;
    assert!(
        request.body["messages"]
            .as_array()
            .expect("messages are present")
            .iter()
            .any(|message| message["content"] == "updated message")
    );
}

#[tokio::test]
async fn user_resumes_project_session_with_its_prompt_model_and_tool_results() {
    let (address, mut requests) = RecordedProvider::new().start().await;
    let home = create_home(
        serde_json::json!({"default_provider":"llama", "providers":{"llama":{"address":address, "default_model":"model", "models":[{"name":"model"}, {"name":"another"}]}}}),
    );
    let settings = build_settings(home.path().to_owned(), Vec::new()).expect("settings are valid");
    let mut application = run_test_application(settings);
    application.press_control_key(' ');
    application
        .wait_for_screen(|screen| {
            read_screen(screen).starts_with("╰─ blank ")
                && read_bottom_line(screen).contains("another")
        })
        .await;
    application.send_message("Read tests/features/fixtures/tools/user_reads_file/greeting.txt using the read tool and show its exact contents.");
    let request = receive_request(&mut requests).await;
    super::support::send_scenario_response(&request, "user_reads_file", 1).await;
    let request = receive_request(&mut requests).await;
    super::support::send_scenario_response(&request, "user_reads_file", 2).await;
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains('⏱'))
        .await;
    application.stop().await;
    super::support::wait_for_session_unlock(home.path()).await;
    let other_project = home.path().join("other-project");
    std::fs::create_dir(&other_project).expect("the other project exists");
    let mut process = tokio::process::Command::new(env!("CARGO_BIN_EXE_shodan"))
        .env("HOME", home.path())
        .current_dir(&other_project)
        .args(["--prompt", "other project message"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .expect("Shodan starts");
    let request = receive_request(&mut requests).await;
    send_recorded_response(&request).await;
    assert!(process.wait().await.expect("Shodan exits").success());
    let project_directory = std::env::current_dir().expect("the project directory exists");
    for directory in [&project_directory, &other_project] {
        let directory = home.path().join(".shodan/sessions").join(
            directory
                .strip_prefix("/")
                .expect("project path is absolute"),
        );
        assert_eq!(
            std::fs::read_dir(directory)
                .expect("the project sessions exist")
                .filter(|entry| entry.as_ref().is_ok_and(|entry| entry
                    .path()
                    .extension()
                    .is_some_and(|extension| extension == "jsonl")))
                .count(),
            1
        );
    }
    let settings = build_settings(
        home.path().to_owned(),
        vec!["--session".to_owned(), "0".to_owned()],
    )
    .expect("settings are valid");
    let mut application = run_test_application(settings);
    application
        .wait_for_screen(|screen| {
            read_screen(screen).starts_with("╰─ blank ")
                && read_bottom_line(screen).contains("another")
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
            .any(|message| message["tool_calls"].is_array())
    );
    assert!(messages.iter().any(|message| {
        message["role"] == "tool"
            && message["content"]
                .as_str()
                .is_some_and(|text| text.contains("Hello, Shodan!"))
    }));
    assert_eq!(request.body["model"], "another");
    let mut process = tokio::process::Command::new(env!("CARGO_BIN_EXE_shodan"))
        .env("HOME", home.path())
        .current_dir(&other_project)
        .args(["--session", "0", "--prompt", "other continuation"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .expect("Shodan starts");
    let request = receive_request(&mut requests).await;
    assert_eq!(
        request.body["messages"][1]["content"],
        "other project message"
    );
    send_recorded_response(&request).await;
    assert!(process.wait().await.expect("Shodan exits").success());
}

#[tokio::test]
async fn user_selects_unavailable_session() {
    let (address, _requests) = RecordedProvider::new().start().await;
    let home = create_home(
        serde_json::json!({"default_provider":"llama", "providers":{"llama":{"address":address, "default_model":"model", "models":[{"name":"model"}]}}}),
    );
    let error = build_settings(
        home.path().to_owned(),
        vec!["--session".to_owned(), "8".to_owned()],
    )
    .err()
    .expect("the unavailable session returns an error");
    assert!(error.to_string().contains("session 8"));
}

#[tokio::test]
async fn user_resumes_active_session() {
    let (address, mut requests) = RecordedProvider::new().start().await;
    let home = create_home(
        serde_json::json!({"default_provider":"llama", "providers":{"llama":{"address":address, "default_model":"model", "models":[{"name":"model"}]}}}),
    );
    let mut first_process = tokio::process::Command::new(env!("CARGO_BIN_EXE_shodan"))
        .current_dir(home.path())
        .env("HOME", home.path())
        .args(["--prompt", "first message"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .expect("Shodan starts");
    let first_request = receive_request(&mut requests).await;
    let output = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        tokio::process::Command::new(env!("CARGO_BIN_EXE_shodan"))
            .current_dir(home.path())
            .env("HOME", home.path())
            .args(["--session", "0", "--prompt", "second message"])
            .output(),
    )
    .await
    .expect("the locked session is rejected promptly")
    .expect("Shodan starts");
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("locked by another Shodan process"));
    send_recorded_response(&first_request).await;
    assert!(first_process.wait().await.expect("Shodan exits").success());
    let mut resumed = tokio::process::Command::new(env!("CARGO_BIN_EXE_shodan"))
        .current_dir(home.path())
        .env("HOME", home.path())
        .args(["--session", "0", "--prompt", "continue"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .expect("Shodan resumes");
    let request = receive_request(&mut requests).await;
    send_recorded_response(&request).await;
    assert!(resumed.wait().await.expect("Shodan exits").success());
}
