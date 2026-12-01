use std::path::{Path, PathBuf};

use super::support::{
    CapturedRequest, RecordedProvider, TestHome, create_home, receive_request, send_response_bytes,
};
use serde_json::json;

pub(super) fn get_session_recording_directory(home_directory: &Path) -> PathBuf {
    let mut directories = std::fs::read_dir(home_directory.join("recordings"))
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
    let parts: Vec<_> = identifier.split(['-', '_']).collect();
    assert_eq!(
        parts.iter().map(|part| part.len()).collect::<Vec<_>>(),
        [2, 2, 2, 2, 2, 2, 3]
    );
    assert!(
        parts
            .iter()
            .all(|part| part.bytes().all(|byte| byte.is_ascii_digit()))
    );
    let working_directory = home_directory
        .strip_prefix("/")
        .expect("the working directory is absolute");
    let session_file = home_directory
        .join(".shodan/sessions")
        .join(working_directory)
        .join(format!(
            "{session_identifier}.jsonl",
            session_identifier = directory
                .file_name()
                .expect("the session has a name")
                .to_string_lossy()
        ));
    assert!(
        session_file.exists(),
        "recordings belong to the saved session"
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

fn create_openai_recording_home(address: &str) -> TestHome {
    let home = create_home(
        json!({"default_provider": "openai", "providers": {"openai": {
            "address": address, "authentication_address": address,
            "default_model": "gpt-6.1-terra", "models": [{"name": "gpt-6.1-terra"}]
        }}}),
    );
    std::fs::write(home.path().join(".shodan/openai.json"), json!({
        "type": "oauth", "access": "recorded-access", "refresh": "recorded-refresh",
        "expires": 4_102_444_800_000_u64, "clientId": "recorded-client", "scopes": ["chatgpt.tokens.use.direct"]
    }).to_string()).expect("the credentials can be written");
    home
}

#[tokio::test]
async fn user_records_openai_requests_and_responses() {
    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = create_openai_recording_home(&address);
    let process = tokio::process::Command::new(env!("CARGO_BIN_EXE_shodan"))
        .current_dir(home.path())
        .env("HOME", home.path())
        .args([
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
    let first_response =
        include_str!("fixtures/openai/tools/user_reads_source_file/response-1.txt");
    send_response_bytes(&first_request, first_response).await;
    let second_request = receive_request(&mut requests).await;
    let second_response =
        include_str!("fixtures/openai/tools/user_reads_source_file/response-2.txt");
    send_response_bytes(&second_request, second_response).await;
    assert!(
        process
            .wait_with_output()
            .await
            .expect("Shodan exits")
            .status
            .success()
    );
    let directory = get_session_recording_directory(home.path()).join("openai/v1-responses");
    assert_recorded_exchange(&directory, "0001", &first_request, first_response);
    assert_recorded_exchange(&directory, "0002", &second_request, second_response);
}

#[tokio::test]
async fn user_records_llama_request_and_response() {
    let (address, mut requests) = RecordedProvider::new().start().await;
    let home = create_home(json!({"default_provider": "llama", "providers": {"llama": {
        "address": address, "default_model": "Qwen3.8-27B-UD-IQ4_XS",
        "models": [{"name": "Qwen3.8-27B-UD-IQ4_XS", "thinking_level": "low"}]
    }}}));
    let process = tokio::process::Command::new(env!("CARGO_BIN_EXE_shodan"))
        .current_dir(home.path())
        .env("HOME", home.path())
        .args(["--record", "--prompt", "Say hello."])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("Shodan starts");
    let request = receive_request(&mut requests).await;
    let response = include_str!("fixtures/llama/chat/qwen-hello-low.txt");
    send_response_bytes(&request, response).await;
    assert!(
        process
            .wait_with_output()
            .await
            .expect("Shodan exits")
            .status
            .success()
    );
    let directory =
        get_session_recording_directory(home.path()).join("llama.cpp/v1-chat-completions");
    assert_recorded_exchange(&directory, "0001", &request, response);
}

#[tokio::test]
async fn user_resumes_recorded_session() {
    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = create_openai_recording_home(&address);
    let response = include_str!("fixtures/openai/chat.txt");
    let first_process = tokio::process::Command::new(env!("CARGO_BIN_EXE_shodan"))
        .current_dir(home.path())
        .env("HOME", home.path())
        .args(["--provider", "openai", "--record", "--prompt", "Greet me"])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("Shodan starts");
    let first_request = receive_request(&mut requests).await;
    send_response_bytes(&first_request, response).await;
    assert!(
        first_process
            .wait_with_output()
            .await
            .expect("Shodan exits")
            .status
            .success()
    );
    let directory = get_session_recording_directory(home.path()).join("openai/v1-responses");
    assert_recorded_exchange(&directory, "0001", &first_request, response);
    let second_process = tokio::process::Command::new(env!("CARGO_BIN_EXE_shodan"))
        .current_dir(home.path())
        .env("HOME", home.path())
        .args(["--session", "0", "--record", "--prompt", "Greet me again"])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("Shodan resumes");
    let second_request = receive_request(&mut requests).await;
    send_response_bytes(&second_request, response).await;
    assert!(
        second_process
            .wait_with_output()
            .await
            .expect("Shodan exits")
            .status
            .success()
    );
    assert_eq!(
        get_session_recording_directory(home.path()).join("openai/v1-responses"),
        directory
    );
    assert_recorded_exchange(&directory, "0001", &first_request, response);
    assert_recorded_exchange(&directory, "0002", &second_request, response);
}

#[tokio::test]
async fn user_records_provider_error_response() {
    let (address, mut requests) = RecordedProvider::new()
        .with_error_response()
        .start_openai()
        .await;
    let home = create_openai_recording_home(&address);
    let process = tokio::process::Command::new(env!("CARGO_BIN_EXE_shodan"))
        .current_dir(home.path())
        .env("HOME", home.path())
        .args(["--provider", "openai", "--record", "--prompt", "Greet me"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("Shodan starts");
    let request = receive_request(&mut requests).await;
    let output = process.wait_with_output().await.expect("Shodan exits");
    assert!(!output.status.success());
    let directory = get_session_recording_directory(home.path()).join("openai/v1-responses");
    assert_recorded_exchange(
        &directory,
        "0001",
        &request,
        include_str!("fixtures/openai/model-error.json"),
    );
}
