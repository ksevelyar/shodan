use crate::features::support::{build_app_snapshot, build_test_app};
mod model_selection;

use super::support::{RecordedProvider, read_bottom_line, read_screen, receive_request};
use crossterm::event::KeyCode;

#[tokio::test]
async fn user_resumes_session_with_saved_tool_definitions() {
    let (address, mut provider) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/watch_model_thinking/0001.response.txt"
        ))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    let mut records: Vec<serde_json::Value> =
        include_str!("fixtures/llama/session-original-prompt.jsonl")
            .lines()
            .map(|line| serde_json::from_str(line).expect("the session record is valid"))
            .collect();
    records[0]["system_message"]["tool_definitions"][0]["function"]["description"] =
        serde_json::json!("Previously saved read description");
    let session = records
        .iter()
        .map(|record| serde_json::to_string(record).expect("the record can be serialized"))
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    build_app_snapshot(home.path())
        .build_llama(&address)
        .build_file(
            super::support::get_project_session_path("26-01-01_00-00-00-000.jsonl"),
            session,
        )
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--session", "0"])
        .run();
    application
        .wait_for_screen(super::support::is_mcp_status_hidden)
        .await;
    application.send_message("Continue");
    let request = receive_request(&mut provider).await;
    assert_eq!(request.body["tools"][0]["name"], "read");
    assert_eq!(
        request.body["tools"][0]["description"],
        "Previously saved read description"
    );
}

#[tokio::test]
async fn user_resumes_session_in_selected_working_directory() {
    let (address, _provider) = RecordedProvider::build_llama().start().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    let project = tempfile::tempdir().expect("the project directory can be created");
    let session_path = std::path::Path::new(".shodan/sessions")
        .join(
            project
                .path()
                .strip_prefix("/")
                .expect("the project path is absolute"),
        )
        .join("26-01-01_00-00-00-000.jsonl");
    build_app_snapshot(home.path())
        .build_llama(&address)
        .build_file(
            session_path,
            include_str!("fixtures/llama/session-resume.jsonl"),
        )
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&[
            "--working-directory",
            project.path().to_str().expect("the project path is UTF-8"),
            "--session",
            "0",
        ])
        .run();
    application
        .wait_for_screen(|screen| read_screen(screen).contains("User collects debris"))
        .await;
}

#[tokio::test]
async fn user_resumes_session_with_mcp_image_result() {
    use super::support::{
        BLENDER_TOOLS_TRANSCRIPT, MockedMcp, configure_blender_server, read_history,
        recorded_mcp_image,
    };

    let (address, mut requests) = RecordedProvider::build_openai()
        .with_response(include_str!("fixtures/openai/chat.txt"))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/features/fixtures");
    let recorded_image =
        recorded_mcp_image(&fixtures.join("openai/akira_blockout/mcp-blender.jsonl"));
    let session = include_str!("fixtures/openai/akira_blockout/session.jsonl");
    let call_id = session
        .lines()
        .map(|line| {
            serde_json::from_str::<serde_json::Value>(line).expect("the saved entry is valid")
        })
        .find_map(|entry| {
            entry["response"]["tool_calls"]
                .as_array()?
                .iter()
                .find(|call| call["name"] == "blender_get_screenshot_of_area_as_image")?["id"]
                .as_str()
                .map(str::to_owned)
        })
        .expect("the saved screenshot call has an identifier");
    super::support::build_app_snapshot(home.path())
        .build_openai(&address)
        .build_file(
            super::support::get_project_session_path("26-01-01_00-00-00-000.jsonl"),
            session,
        )
        .write()
        .expect("the application snapshot can be written");
    let transcript = std::path::Path::new(BLENDER_TOOLS_TRANSCRIPT);
    configure_blender_server(home.path(), MockedMcp::new(transcript).command());
    let mut application = super::support::build_test_app(home.path())
        .with_arguments(&["--session", "0"])
        .with_terminal_size(160, 80)
        .run();
    application.press_control_end();
    application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains("633x619") && history.contains("akira_preview.png")
        })
        .await;
    application
        .wait_for_screen(super::support::is_mcp_status_hidden)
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
        .expect("the result contains an image");
    assert_eq!(parts.len(), 1);
    assert_eq!(parts[0]["type"], "input_image");
    assert_eq!(
        parts[0]["image_url"],
        format!("data:image/png;base64,{recorded_image}")
    );
    assert!(
        input
            .iter()
            .any(|item| item["role"] == "user" && item["content"] == "Describe the preview again.")
    );
}

#[tokio::test]
async fn user_resumes_session() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/watch_model_thinking/0001.response.txt"
        ))
        .start_paused()
        .await;
    let session_path = super::support::get_project_session_path("26-01-01_00-00-00-000.jsonl");
    let saved_session = include_str!("fixtures/llama/session-resume.jsonl");
    let home = tempfile::tempdir().expect("the test home can be created");
    super::support::build_app_snapshot(home.path())
        .build_llama(&address)
        .build_file(&session_path, saved_session)
        .write()
        .expect("the application snapshot can be written");
    let mut application = super::support::build_test_app(home.path())
        .with_arguments(&["--session", "0"])
        .run();
    application
        .wait_for_screen(|screen| read_screen(screen).contains("restart the game."))
        .await;
    application.send_message("second message");
    let request = receive_request(&mut requests).await;
    let messages = request.body["input"]
        .as_array()
        .expect("messages are present");
    let saved_response: serde_json::Value = serde_json::from_str(
        saved_session
            .lines()
            .nth(2)
            .expect("the saved response exists"),
    )
    .expect("the saved response is valid");
    assert_eq!(
        messages[0]["content"],
        super::support::ASTEROIDS_PLAN_PROMPT
    );
    let assistant_message = messages
        .iter()
        .find(|item| item["type"] == "message" && item["role"] == "assistant")
        .expect("the assistant message is present");
    assert_eq!(
        assistant_message["content"][0]["text"],
        saved_response["response"]["content"]
    );
    assert_eq!(
        messages.last().expect("the new message is present")["content"],
        "second message"
    );
    let contents = std::fs::read_to_string(application.get_home_directory().join(session_path))
        .expect("the resumed session can be read");
    assert!(contents.starts_with(saved_session));
    let last_record: serde_json::Value =
        serde_json::from_str(contents.lines().last().expect("the session has records"))
            .expect("the last record is valid");
    assert_eq!(
        last_record["user_message"]["content"][0]["text"],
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

    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/start_session_and_scroll_through_long_response/0001.response.txt"
        ))
        .with_response(include_str!(
            "fixtures/llama/start_session_and_scroll_through_long_response/0001.response.txt"
        ))
        .with_response(include_str!(
            "fixtures/llama/start_session_and_scroll_through_long_response/0001.response.txt"
        ))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": address, "default_model": "model", "models": [{"name": "model"}]}}
    }))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path()).run();
    application.send_message("first message");
    let mut request = receive_request(&mut requests).await;
    crate::features::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains('⌛'))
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
    let mut application = build_test_app(home.path())
        .with_arguments(&["--session", "0"])
        .run();
    application.send_message("second message");
    let mut request = receive_request(&mut requests).await;
    let messages = request.body["input"]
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
    crate::features::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains('⌛'))
        .await;
    application.stop().await;
    super::support::wait_for_session_unlock(home.path()).await;
    let application = build_test_app(home.path())
        .with_arguments(&["--session", "0"])
        .run();
    application.send_message("third message");
    let request = receive_request(&mut requests).await;
    let messages = request.body["input"]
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
    use super::support::read_history;

    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/watch_model_thinking/0001.response.txt"
        ))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    let session = super::support::get_project_session_path("26-01-01_00-00-00-000.jsonl");
    super::support::build_app_snapshot(home.path())
        .build_llama(&address)
        .build_file(
            session,
            include_str!("fixtures/llama/session-interrupted-retries.jsonl"),
        )
        .write()
        .expect("the application snapshot can be written");
    let mut application = super::support::build_test_app(home.path())
        .with_arguments(&["--session", "0"])
        .with_terminal_size(160, 80)
        .run();
    let screen = application
        .wait_for_screen(|screen| read_history(screen).contains("pending retry error"))
        .await;
    let history = read_history(&screen);
    assert!(history.contains("earlier partial"));
    assert!(history.contains("earlier retry error"));
    assert!(history.contains("successful retry error"));
    assert!(history.contains("Hello! How can I help you today?"));
    assert!(history.contains("pending partial"));
    assert!(history.contains("discarded partial"));
    application.send_message("continue");
    let request = receive_request(&mut requests).await;
    let messages = request.body["input"].to_string();
    assert!(messages.contains("Hello! How can I help you today?"));
    assert!(!messages.contains("pending partial"));
    assert!(!messages.contains("retry error"));
}

#[tokio::test]
async fn user_selects_older_session() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/start_session_and_scroll_through_long_response/0001.response.txt"
        ))
        .with_response(include_str!(
            "fixtures/llama/start_session_and_scroll_through_long_response/0001.response.txt"
        ))
        .with_response(include_str!(
            "fixtures/llama/start_session_and_scroll_through_long_response/0001.response.txt"
        ))
        .with_response(include_str!(
            "fixtures/llama/start_session_and_scroll_through_long_response/0001.response.txt"
        ))
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({"default_provider":"llama", "providers":{"llama":{"address":address, "default_model":"model", "models":[{"name":"model"}]}}}))
        .write()
        .expect("the application snapshot can be written");
    for message in ["first message", "second message"] {
        let mut application = build_test_app(home.path()).run();
        application.send_message(message);
        let _request = receive_request(&mut requests).await;
        application
            .wait_for_screen(|screen| read_bottom_line(screen).contains('⌛'))
            .await;
        application.stop().await;
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    let mut application = build_test_app(home.path())
        .with_arguments(&["--session", "1"])
        .run();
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
    let _request = receive_request(&mut requests).await;
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains('⌛'))
        .await;
    application.stop().await;
    super::support::wait_for_session_unlock(home.path()).await;
    let mut application = build_test_app(home.path())
        .with_arguments(&["--session", "0"])
        .run();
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
        request.body["input"]
            .as_array()
            .expect("messages are present")
            .iter()
            .any(|message| message["content"] == "updated message")
    );
}

fn assert_project_session_count(home: &std::path::Path, project: &std::path::Path) {
    let directory = home
        .join(".shodan/sessions")
        .join(project.strip_prefix("/").expect("project path is absolute"));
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

#[tokio::test]
async fn user_resumes_project_session_with_its_prompt_model_and_tool_results() {
    let workspace = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/features/fixtures/assets/workspace/project"
    );
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!("fixtures/llama/read_file/0001.response.txt"))
        .with_response(include_str!("fixtures/llama/read_file/0002.response.txt"))
        .with_response(include_str!(
            "fixtures/llama/start_session_and_scroll_through_long_response/0001.response.txt"
        ))
        .with_response(include_str!(
            "fixtures/llama/start_session_and_scroll_through_long_response/0001.response.txt"
        ))
        .with_response(include_str!(
            "fixtures/llama/start_session_and_scroll_through_long_response/0001.response.txt"
        ))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({"default_provider":"llama", "providers":{"llama":{"address":address, "default_model":"model", "models":[{"name":"model"}, {"name":"another", "hotkey":"ctrl+1"}]}}}))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--working-directory", workspace, "--tools", "read"])
        .run();
    application.press_control_key('1');
    application
        .wait_for_screen(|screen| {
            read_screen(screen).starts_with("╰─ blank ")
                && read_bottom_line(screen).contains("another")
        })
        .await;
    application.send_message("Read greeting.txt using the read tool and show its exact contents.");
    let mut request = receive_request(&mut requests).await;
    crate::features::support::send_response(&mut request).await;
    let mut request = receive_request(&mut requests).await;
    crate::features::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains('⌛'))
        .await;
    application.stop().await;
    super::support::wait_for_session_unlock(home.path()).await;
    let other_project = home.path().join("other-project");
    std::fs::create_dir(&other_project).expect("the other project exists");
    let mut process = tokio::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
        .env("HOME", home.path())
        .current_dir(&other_project)
        .args(["--prompt", "other project message"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .expect("Shodan starts");
    let mut request = receive_request(&mut requests).await;
    crate::features::support::send_response(&mut request).await;
    assert!(process.wait().await.expect("Shodan exits").success());
    let project_directory = std::path::PathBuf::from(workspace);
    for directory in [&project_directory, &other_project] {
        assert_project_session_count(home.path(), directory);
    }
    let mut application = build_test_app(home.path())
        .with_arguments(&["--working-directory", workspace, "--session", "0"])
        .run();
    application
        .wait_for_screen(|screen| {
            read_screen(screen).starts_with("╰─ blank ")
                && read_bottom_line(screen).contains("another")
        })
        .await;
    application.send_message("Continue");
    let request = receive_request(&mut requests).await;
    let messages = request.body["input"]
        .as_array()
        .expect("messages are present");
    assert!(
        messages
            .iter()
            .any(|message| message["type"] == "function_call")
    );
    assert!(messages.iter().any(|message| {
        message["type"] == "function_call_output"
            && message["output"]
                .as_str()
                .is_some_and(|text| text.contains("Hello, Shodan!"))
    }));
    assert_eq!(request.body["model"], "another");
    let mut process = tokio::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
        .env("HOME", home.path())
        .current_dir(&other_project)
        .args(["--session", "0", "--prompt", "other continuation"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .expect("Shodan starts");
    let mut request = receive_request(&mut requests).await;
    assert_eq!(request.body["input"][0]["content"], "other project message");
    crate::features::support::send_response(&mut request).await;
    assert!(process.wait().await.expect("Shodan exits").success());
}

#[tokio::test]
async fn user_selects_unavailable_session() {
    let (address, _requests) = RecordedProvider::build_llama().start().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({"default_provider":"llama", "providers":{"llama":{"address":address, "default_model":"model", "models":[{"name":"model"}]}}}))
        .write()
        .expect("the application snapshot can be written");
    let output = tokio::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
        .arg("--state")
        .arg(home.path().join(".shodan"))
        .args(["--session", "8"])
        .output()
        .await
        .expect("Shodan starts");
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("session 8"));
}

#[tokio::test]
async fn user_resumes_active_session() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/start_session_and_scroll_through_long_response/0001.response.txt"
        ))
        .with_response(include_str!(
            "fixtures/llama/start_session_and_scroll_through_long_response/0001.response.txt"
        ))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({"default_provider":"llama", "providers":{"llama":{"address":address, "default_model":"model", "models":[{"name":"model"}]}}}))
        .write()
        .expect("the application snapshot can be written");
    let mut first_process = tokio::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
        .current_dir(home.path())
        .env("HOME", home.path())
        .args(["--prompt", "first message"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .expect("Shodan starts");
    let mut first_request = receive_request(&mut requests).await;
    let output = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        tokio::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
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
    crate::features::support::send_response(&mut first_request).await;
    assert!(first_process.wait().await.expect("Shodan exits").success());
    let mut resumed = tokio::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
        .current_dir(home.path())
        .env("HOME", home.path())
        .args(["--session", "0", "--prompt", "continue"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .expect("Shodan resumes");
    let mut request = receive_request(&mut requests).await;
    crate::features::support::send_response(&mut request).await;
    assert!(resumed.wait().await.expect("Shodan exits").success());
}

#[tokio::test]
async fn user_starts_session_in_local_time() {
    let (address, _requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/start_session_and_scroll_through_long_response/0001.response.txt"
        ))
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_llama(&address)
        .write()
        .expect("the application snapshot can be written");
    let offset = time::UtcOffset::from_hms(9, 0, 0).expect("the offset is valid");
    let format =
        time::macros::format_description!("[year repr:last_two]-[month]-[day]_[hour]-[minute]");
    let started = time::OffsetDateTime::now_utc();
    let before = started
        .to_offset(offset)
        .format(format)
        .expect("the time can be formatted");
    let mut process = tokio::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
        .env("HOME", home.path())
        .env("TZ", "UTC-9")
        .args(["--prompt", "Hello"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .expect("Shodan starts");
    assert!(process.wait().await.expect("Shodan exits").success());
    let finished = time::OffsetDateTime::now_utc();
    let after = finished
        .to_offset(offset)
        .format(format)
        .expect("the time can be formatted");
    let directory = home
        .path()
        .join(super::support::get_project_session_path(""));
    let session = std::fs::read_dir(directory)
        .expect("the session directory exists")
        .map(|entry| entry.expect("the session entry exists").path())
        .find(|path| {
            path.extension()
                .is_some_and(|extension| extension == "jsonl")
        })
        .expect("the session file exists");
    let name = session
        .file_name()
        .expect("the filename exists")
        .to_string_lossy();
    assert!(
        name.starts_with(&before) || name.starts_with(&after),
        "{name} does not match local time {before} or {after}"
    );
    let contents = std::fs::read_to_string(&session).expect("the session can be read");
    for line in contents.lines() {
        let record: serde_json::Value = serde_json::from_str(line).expect("the record is valid");
        let timestamp = record
            .as_object()
            .expect("the record is an object")
            .values()
            .next()
            .expect("the record has a type")["timestamp"]
            .as_str()
            .expect("the timestamp is text");
        let timestamp =
            time::OffsetDateTime::parse(timestamp, &time::format_description::well_known::Rfc3339)
                .expect("the timestamp is valid");
        assert_eq!(timestamp.offset(), time::UtcOffset::UTC);
        assert!((started..=finished).contains(&timestamp));
    }
}
