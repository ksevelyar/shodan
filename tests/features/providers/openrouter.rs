use crate::features::support::{
    build_app_snapshot, build_test_app, read_bottom_line, read_history,
};
use std::{path::Path, process::Stdio, time::Duration};

use serde_json::{Value, json};
use tokio::{process::Command, time::timeout};

use super::super::support::{RecordedProvider, close_response, receive_request, send_response};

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
    let (address, mut requests) = RecordedProvider::build_openrouter()
        .with_response(include_str!("../fixtures/openrouter/greeting.txt"))
        .start()
        .await;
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

#[tokio::test(start_paused = true)]
async fn user_recovers_from_prematurely_ended_openrouter_response() {
    let response = include_str!("../fixtures/openrouter/greeting.txt");
    let end = response.find("\n\n").expect("the recorded event ends") + 2;
    let (address, mut requests) = RecordedProvider::build_openrouter()
        .with_partial_response(response, std::iter::once(0..end))
        .with_response(response)
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    let mut settings = configuration(&address);
    settings["providers"]["openrouter"]["api_key"] = json!("test-key");
    build_app_snapshot(home.path())
        .build_configuration(settings)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path()).run();
    application.send_message("Say hello.");
    let mut request = receive_request(&mut requests).await;
    let original_input = request.body.clone();
    send_response(&mut request).await;
    close_response(&mut request);
    application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains("OpenRouter response stream ended before completion")
                && history.contains("retry 1 of 5")
        })
        .await;
    tokio::time::advance(Duration::from_secs(4)).await;
    let mut request = receive_request(&mut requests).await;
    assert_eq!(request.body, original_input);
    send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Hello!"))
        .await;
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
    let (address, mut requests) = RecordedProvider::build_openrouter()
        .with_response(include_str!("../fixtures/openrouter/read-call.txt"))
        .with_response(include_str!("../fixtures/openrouter/read-result.txt"))
        .with_response(include_str!("../fixtures/openrouter/read-followup.txt"))
        .start()
        .await;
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
    receive_request(&mut requests).await;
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
    let (address, mut requests) = RecordedProvider::build_openrouter()
        .with_response(include_str!("../fixtures/openrouter/rust-ownership.txt"))
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    let mut settings = configuration(&address);
    settings["providers"]["openrouter"]["api_key"] = json!("test-key");
    build_app_snapshot(home.path())
        .build_configuration(settings)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_terminal_size(160, 30)
        .run();
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("z-ai/glm-5.3-flash"))
        .await;
    application.send_message("Explain Rust ownership, borrowing, lifetimes and error handling with detailed practical examples. Write approximately 2000 words.");
    let request = receive_request(&mut requests).await;
    assert_eq!(request.headers["authorization"], "Bearer test-key");
    application
        .wait_for_screen(|screen| {
            let status = read_bottom_line(screen);
            status.contains("$0.001") && status.contains("CX0%/1048k")
        })
        .await;
}

#[tokio::test]
async fn user_sees_reason_for_incomplete_openrouter_response() {
    let (address, mut requests) = RecordedProvider::build_openrouter()
        .with_response(include_str!(
            "../fixtures/openrouter/incomplete-response.txt"
        ))
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(configuration(&address))
        .write()
        .expect("the application snapshot can be written");
    let process = start_prompt(
        home.path(),
        "Write a detailed explanation of Rust ownership with many examples.",
    );
    receive_request(&mut requests).await;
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
    let (address, _provider) = RecordedProvider::build_openrouter()
        .with_error_response(
            axum::http::StatusCode::UNAUTHORIZED,
            include_str!("../fixtures/openrouter/authentication-error.json"),
        )
        .start()
        .await;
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
async fn user_continues_after_openrouter_thinking() {
    let (address, mut requests) = RecordedProvider::build_openrouter()
        .with_response(include_str!("../fixtures/openrouter/greeting.txt"))
        .with_response(include_str!("../fixtures/openrouter/greeting.txt"))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(json!({
            "default_provider": "openrouter",
            "providers": {"openrouter": {
                "address": address,
                "api_key": "test-key",
                "default_model": "z-ai/glm-5.3-flash",
                "models": [{"name": "z-ai/glm-5.3-flash"}]
            }}
        }))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path()).run();
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("z-ai/glm-5.3-flash"))
        .await;
    application.send_message("Say hello.");
    let mut request = receive_request(&mut requests).await;
    send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Hello!"))
        .await;
    application.send_message("Again");
    let mut request = receive_request(&mut requests).await;
    assert!(
        request.body["input"]
            .as_array()
            .expect("the input is an array")
            .iter()
            .any(|item| item["type"] == "reasoning"
                && item["content"][0]["type"] == "reasoning_text")
    );
    send_response(&mut request).await;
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
