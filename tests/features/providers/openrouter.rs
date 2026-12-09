use crate::features::support::build_app_snapshot;
use std::{path::Path, process::Stdio, time::Duration};

use serde_json::{Value, json};
use tokio::{process::Command, time::timeout};

use super::super::support::{RecordedProvider, receive_request, send_response_bytes};

fn configuration(address: &str) -> Value {
    json!({
        "default_provider": "openrouter",
        "providers": {"openrouter": {
            "address": address,
            "default_model": "z-ai/glm-5.3-flash",
            "models": [{"name": "z-ai/glm-5.3-flash"}]
        }}
    })
}

fn start_prompt(home: &Path, prompt: &str) -> tokio::process::Child {
    Command::new(env!("CARGO_BIN_EXE_shdn"))
        .env("HOME", home)
        .env("OPENROUTER_API_KEY", "test-key")
        .current_dir(home)
        .args(["--tools", "read", "--prompt", prompt])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .expect("Shodan starts")
}

#[tokio::test]
async fn user_submits_prompt_to_openrouter() {
    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(configuration(&address))
        .write()
        .expect("the application snapshot can be written");
    let process = start_prompt(home.path(), "Say hello.");
    let request = receive_request(&mut requests).await;
    assert_eq!(request.body["model"], "z-ai/glm-5.3-flash");
    assert_eq!(request.body["stream"], true);
    assert_eq!(request.body["store"], false);
    assert_eq!(request.headers["authorization"], "Bearer test-key");
    send_response_bytes(
        &request,
        include_str!("../fixtures/openrouter/greeting.txt"),
    )
    .await;
    let output = timeout(Duration::from_secs(10), process.wait_with_output())
        .await
        .expect("Shodan exits")
        .expect("output is available");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("Hello!"));
}

#[tokio::test]
async fn user_recovers_from_prematurely_ended_openrouter_response() {
    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(configuration(&address))
        .write()
        .expect("the application snapshot can be written");
    let process = start_prompt(home.path(), "Say hello.");
    let request = receive_request(&mut requests).await;
    let original_input = request.body.clone();
    let response = include_str!("../fixtures/openrouter/greeting.txt");
    let end = response.find("\n\n").expect("the recorded event ends") + 2;
    send_response_bytes(&request, &response[..end]).await;
    drop(request);
    let request = receive_request(&mut requests).await;
    assert_eq!(request.body, original_input);
    send_response_bytes(&request, response).await;
    let output = timeout(Duration::from_secs(10), process.wait_with_output())
        .await
        .expect("Shodan exits")
        .expect("output is available");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("Hello!"));
}

fn saved_openrouter_cost(session: &Path) -> f64 {
    std::fs::read_to_string(session)
        .expect("session is readable")
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).expect("session record is valid"))
        .filter_map(|entry| {
            entry["response"]["statistics"]["cost"]
                .as_f64()
                .or_else(|| entry["retry"]["cost"].as_f64())
                .or_else(|| entry["failure"]["cost"].as_f64())
        })
        .sum()
}

#[tokio::test]
async fn user_resumes_openrouter_conversation_with_tool() {
    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(configuration(&address))
        .write()
        .expect("the application snapshot can be written");
    std::fs::write(home.path().join("greeting.txt"), "Hello, Shodan!\n").expect("greeting exists");
    let process = start_prompt(
        home.path(),
        "Read greeting.txt using the read tool and show its exact contents.",
    );
    let request = receive_request(&mut requests).await;
    send_response_bytes(
        &request,
        include_str!("../fixtures/openrouter/read-call.txt"),
    )
    .await;
    let request = receive_request(&mut requests).await;
    let input = request.body["input"]
        .as_array()
        .expect("history is present");
    assert!(input.iter().any(|item| {
        item["type"] == "function_call_output"
            && item["output"]
                .as_str()
                .is_some_and(|text| text.contains("Hello, Shodan!"))
    }));
    send_response_bytes(
        &request,
        include_str!("../fixtures/openrouter/read-result.txt"),
    )
    .await;
    let output = timeout(Duration::from_secs(10), process.wait_with_output())
        .await
        .expect("Shodan exits")
        .expect("output is available");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("Hello, Shodan!"));
    let sessions = home
        .path()
        .join(".shodan/sessions")
        .join(home.path().strip_prefix("/").expect("home is absolute"));
    let session = std::fs::read_dir(sessions)
        .expect("session directory exists")
        .map(|entry| entry.expect("entry exists").path())
        .find(|path| {
            path.extension()
                .is_some_and(|extension| extension == "jsonl")
        })
        .expect("session exists");
    assert!((saved_openrouter_cost(&session) - 0.000_101_967).abs() < 0.000_000_000_1);
    let process = Command::new(env!("CARGO_BIN_EXE_shdn"))
        .env("HOME", home.path())
        .env("OPENROUTER_API_KEY", "test-key")
        .current_dir(home.path())
        .args([
            "--session",
            "0",
            "--prompt",
            "What were the contents of the file?",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .expect("Shodan resumes");
    let request = receive_request(&mut requests).await;
    let input = request.body["input"]
        .as_array()
        .expect("history is present");
    assert!(
        input
            .iter()
            .any(|item| item["type"] == "function_call_output")
    );
    send_response_bytes(
        &request,
        include_str!("../fixtures/openrouter/read-followup.txt"),
    )
    .await;
    let output = timeout(Duration::from_secs(10), process.wait_with_output())
        .await
        .expect("Shodan exits")
        .expect("output is available");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("Hello, Shodan!"));
    assert!((saved_openrouter_cost(&session) - 0.000_163_829).abs() < 0.000_000_000_1);
}

#[cfg(unix)]
#[tokio::test]
async fn user_views_openrouter_billing() {
    use portable_pty::{CommandBuilder, PtySize, native_pty_system};
    use std::io::{Read, Write};

    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(configuration(&address))
        .write()
        .expect("the application snapshot can be written");
    let terminal = native_pty_system()
        .openpty(PtySize {
            rows: 30,
            cols: 160,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("terminal opens");
    let mut command = CommandBuilder::new(env!("CARGO_BIN_EXE_shdn"));
    command.env("HOME", home.path());
    command.env("OPENROUTER_API_KEY", "test-key");
    command.env("TERM", "xterm-256color");
    command.cwd(home.path());
    let mut process = terminal
        .slave
        .spawn_command(command)
        .expect("Shodan starts");
    let mut reader = terminal
        .master
        .try_clone_reader()
        .expect("terminal reader opens");
    let (sender, mut output) = tokio::sync::mpsc::unbounded_channel();
    std::thread::spawn(move || {
        let mut buffer = [0; 4096];
        while let Ok(size) = reader.read(&mut buffer) {
            if size == 0
                || sender
                    .send(String::from_utf8_lossy(&buffer[..size]).into_owned())
                    .is_err()
            {
                break;
            }
        }
    });
    let mut screen = String::new();
    timeout(Duration::from_secs(10), async {
        while !screen.contains("z-ai/glm-5.3-flash") {
            screen.push_str(&output.recv().await.expect("terminal output arrives"));
        }
    })
    .await
    .expect("status appears");
    let mut input = terminal.master.take_writer().expect("terminal input opens");
    input
        .write_all(b"Explain Rust ownership, borrowing, lifetimes and error handling with detailed practical examples. Write approximately 2000 words.\r")
        .expect("prompt is sent");
    input.flush().expect("prompt is flushed");
    let request = receive_request(&mut requests).await;
    send_response_bytes(
        &request,
        include_str!("../fixtures/openrouter/rust-ownership.txt"),
    )
    .await;
    timeout(Duration::from_secs(10), async {
        while !screen.contains("$0.001") {
            screen.push_str(&output.recv().await.expect("terminal output arrives"));
        }
    })
    .await
    .expect("OpenRouter charge appears");
    process.kill().expect("Shodan stops");
    process.wait().expect("Shodan exits");
}

#[tokio::test]
async fn user_sees_reason_for_incomplete_openrouter_response() {
    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(configuration(&address))
        .write()
        .expect("the application snapshot can be written");
    let process = start_prompt(
        home.path(),
        "Write a detailed explanation of Rust ownership with many examples.",
    );
    let request = receive_request(&mut requests).await;
    send_response_bytes(
        &request,
        include_str!("../fixtures/openrouter/incomplete-response.txt"),
    )
    .await;
    let output = timeout(Duration::from_secs(10), process.wait_with_output())
        .await
        .expect("Shodan exits")
        .expect("output is available");
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("max_output_tokens"));
    let sessions = home
        .path()
        .join(".shodan/sessions")
        .join(home.path().strip_prefix("/").expect("home is absolute"));
    let session = std::fs::read_dir(sessions)
        .expect("session directory exists")
        .map(|entry| entry.expect("entry exists").path())
        .find(|path| {
            path.extension()
                .is_some_and(|extension| extension == "jsonl")
        })
        .expect("session exists");
    assert!((saved_openrouter_cost(&session) - 0.000_028_36).abs() < 0.000_000_000_1);
}

#[tokio::test]
async fn user_sees_openrouter_authentication_error() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("server binds");
    let address = format!(
        "http://{}",
        listener.local_addr().expect("server has an address")
    );
    let router = axum::Router::new().route(
        "/v1/responses",
        axum::routing::post(|| async {
            (
                axum::http::StatusCode::UNAUTHORIZED,
                include_str!("../fixtures/openrouter/authentication-error.json"),
            )
        }),
    );
    tokio::spawn(async move {
        axum::serve(listener, router).await.expect("server runs");
    });
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(configuration(&address))
        .write()
        .expect("the application snapshot can be written");
    let output = start_prompt(home.path(), "Say hello.")
        .wait_with_output()
        .await
        .expect("Shodan exits");
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("Missing Authentication header"));
}

#[tokio::test]
async fn user_sees_missing_openrouter_key_error() {
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(configuration("http://127.0.0.1:1"))
        .write()
        .expect("the application snapshot can be written");
    let output = Command::new(env!("CARGO_BIN_EXE_shdn"))
        .env("HOME", home.path())
        .env_remove("OPENROUTER_API_KEY")
        .args(["--prompt", "Say hello."])
        .output()
        .await
        .expect("Shodan exits");
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("OPENROUTER_API_KEY"));
}
