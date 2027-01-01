use crate::features::support::build_app_snapshot;
use std::path::{Path, PathBuf};

use super::support::{CapturedRequest, RecordedProvider, receive_request};
use serde_json::json;

pub(super) fn get_session_recording_directory(
    home_directory: &Path,
    working_directory: &Path,
) -> PathBuf {
    let mut directories = std::fs::read_dir(home_directory.join(".shodan/recordings"))
        .expect("the recording directory exists")
        .map(|entry| entry.expect("the recording entry exists").path())
        .collect::<Vec<_>>();
    assert_eq!(directories.len(), 1);
    let directory = directories.pop().expect("the session recording exists");
    let identifier = directory
        .file_name()
        .expect("the session has a name")
        .to_str()
        .expect("the session name is text");
    uuid::Uuid::parse_str(identifier).expect("the recording name is a session identifier");
    let working_directory = working_directory
        .strip_prefix("/")
        .expect("the working directory is absolute");
    let session_directory = home_directory
        .join(".shodan/sessions")
        .join(working_directory);
    let session = std::fs::read_dir(session_directory)
        .expect("the session directory exists")
        .map(|entry| entry.expect("the session entry exists").path())
        .find(|path| {
            path.extension()
                .is_some_and(|extension| extension == "jsonl")
        })
        .expect("the saved session exists");
    let contents = std::fs::read_to_string(session).expect("the session can be read");
    let system_message: serde_json::Value =
        serde_json::from_str(contents.lines().next().expect("the system message exists"))
            .expect("the system message is valid");
    assert_eq!(
        system_message["system_message"]["session_identifier"],
        identifier
    );
    directory
}

fn assert_recorded_exchange(
    directory: &Path,
    sequence: &str,
    request: &CapturedRequest,
    response: &str,
) {
    let recorded_request = std::fs::read(directory.join(format!("{sequence}.request.json")))
        .expect("the request recording exists");
    assert_eq!(recorded_request, request.raw_body);
    assert_eq!(
        std::fs::read_to_string(directory.join(format!("{sequence}.response.txt")))
            .expect("the response recording exists"),
        response
    );
}

#[tokio::test]
async fn user_records_openai_requests_and_responses() {
    let workspace = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/features/fixtures/assets/workspace/project"
    );
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_response(include_str!(
            "fixtures/openai/read_source_file/0001.response.txt"
        ))
        .with_response(include_str!(
            "fixtures/openai/read_source_file/0002.response.txt"
        ))
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    super::support::build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let process = tokio::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
        .current_dir(home.path())
        .env("HOME", home.path())
        .args([
            "--working-directory",
            workspace,
            "--provider",
            "openai",
            "--record",
            "--prompt",
            "Read a source file",
        ])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("Shodan starts");
    let first_request = receive_request(&mut requests).await;
    let first_response = include_str!("fixtures/openai/read_source_file/0001.response.txt");
    let second_request = receive_request(&mut requests).await;
    let second_response = include_str!("fixtures/openai/read_source_file/0002.response.txt");
    assert!(
        process
            .wait_with_output()
            .await
            .expect("Shodan exits")
            .status
            .success()
    );
    let directory = get_session_recording_directory(home.path(), Path::new(workspace))
        .join("openai/v1-responses");
    assert_recorded_exchange(&directory, "0001", &first_request, first_response);
    assert_recorded_exchange(&directory, "0002", &second_request, second_response);
}

#[tokio::test]
async fn user_records_session_in_custom_state_directory() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/watch_model_thinking/0001.response.txt"
        ))
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    let state = home.path().join("custom-state");
    build_app_snapshot(home.path())
        .build_llama(&address)
        .write()
        .expect("the application snapshot can be written");
    std::fs::rename(home.path().join(".shodan"), &state).expect("the state directory can be moved");
    let process = tokio::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
        .current_dir(home.path())
        .env("HOME", home.path())
        .arg("--state")
        .arg(&state)
        .args(["--record", "--prompt", "Say hello."])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("Shodan starts");
    let request = receive_request(&mut requests).await;
    let response = include_str!("fixtures/llama/watch_model_thinking/0001.response.txt");
    let output = process.wait_with_output().await.expect("Shodan exits");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let recording = std::fs::read_dir(state.join("recordings"))
        .expect("the recordings are stored in the custom state directory")
        .next()
        .expect("the recording exists")
        .expect("the directory is readable")
        .path();
    assert_recorded_exchange(
        &recording.join("llama/v1-responses"),
        "0001",
        &request,
        response,
    );
    assert!(state.join("sessions").exists());
    assert!(!home.path().join(".shodan").exists());
    assert!(!home.path().join("recordings").exists());
}

#[tokio::test]
async fn user_records_llama_request_and_response() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/watch_model_thinking/0001.response.txt"
        ))
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(json!({"default_provider": "llama", "providers": {"llama": {
            "address": address, "default_model": "Qwen3.8-27B-UD-IQ4_XS",
            "models": [{"name": "Qwen3.8-27B-UD-IQ4_XS", "thinking_level": "low"}]
        }}}))
        .write()
        .expect("the application snapshot can be written");
    let process = tokio::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
        .current_dir(home.path())
        .env("HOME", home.path())
        .args(["--record", "--prompt", "Say hello."])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("Shodan starts");
    let request = receive_request(&mut requests).await;
    let response = include_str!("fixtures/llama/watch_model_thinking/0001.response.txt");
    assert!(
        process
            .wait_with_output()
            .await
            .expect("Shodan exits")
            .status
            .success()
    );
    let directory =
        get_session_recording_directory(home.path(), home.path()).join("llama/v1-responses");
    assert_recorded_exchange(&directory, "0001", &request, response);
}

#[tokio::test]
async fn user_resumes_recorded_session() {
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_response(include_str!("fixtures/openai/chat.txt"))
        .with_response(include_str!("fixtures/openai/chat.txt"))
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    super::support::build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let response = include_str!("fixtures/openai/chat.txt");
    let first_process = tokio::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
        .current_dir(home.path())
        .env("HOME", home.path())
        .args(["--provider", "openai", "--record", "--prompt", "Greet me"])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("Shodan starts");
    let first_request = receive_request(&mut requests).await;
    assert!(
        first_process
            .wait_with_output()
            .await
            .expect("Shodan exits")
            .status
            .success()
    );
    let directory =
        get_session_recording_directory(home.path(), home.path()).join("openai/v1-responses");
    assert_recorded_exchange(&directory, "0001", &first_request, response);
    let second_process = tokio::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
        .current_dir(home.path())
        .env("HOME", home.path())
        .args(["--session", "0", "--record", "--prompt", "Greet me again"])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("Shodan resumes");
    let second_request = receive_request(&mut requests).await;
    assert!(
        second_process
            .wait_with_output()
            .await
            .expect("Shodan exits")
            .status
            .success()
    );
    assert_eq!(
        get_session_recording_directory(home.path(), home.path()).join("openai/v1-responses"),
        directory
    );
    assert_recorded_exchange(&directory, "0001", &first_request, response);
    assert_recorded_exchange(&directory, "0002", &second_request, response);
}

#[tokio::test]
async fn user_records_provider_error_response() {
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_error_response(
            axum::http::StatusCode::BAD_REQUEST,
            include_str!("fixtures/openai/model-error.json"),
        )
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    super::support::build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let process = tokio::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
        .current_dir(home.path())
        .env("HOME", home.path())
        .args(["--provider", "openai", "--record", "--prompt", "Greet me"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("Shodan starts");
    let mut request = receive_request(&mut requests).await;
    crate::features::support::send_response(&mut request).await;
    let output = process.wait_with_output().await.expect("Shodan exits");
    assert!(!output.status.success());
    let directory =
        get_session_recording_directory(home.path(), home.path()).join("openai/v1-responses");
    assert_recorded_exchange(
        &directory,
        "0001",
        &request,
        include_str!("fixtures/openai/model-error.json"),
    );
}
