use std::{process::Stdio, time::Duration};

use serde_json::{Value, json};
use tokio::{process::Command, time::timeout};

use super::support::{RecordedProvider, build_app_snapshot, receive_request};

#[tokio::test]
async fn user_benchmarks_prompt() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!("fixtures/llama/read_file/0001.response.txt"))
        .with_response(include_str!("fixtures/llama/read_file/0002.response.txt"))
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_llama(&address)
        .write()
        .expect("the application snapshot can be written");
    let workspace = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/features/fixtures/assets/workspace/project"
    );
    let process = Command::new(env!("CARGO_BIN_EXE_shdn"))
        .env("HOME", home.path())
        .args([
            "--working-directory",
            workspace,
            "--tools",
            "read",
            "--benchmark",
            "--prompt",
            "Read greeting.txt using the read tool and show its exact contents.",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .expect("Shodan starts");
    let output = timeout(Duration::from_secs(10), process.wait_with_output())
        .await
        .expect("Shodan exits")
        .expect("Shodan output is available");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    receive_request(&mut requests).await;
    let request = receive_request(&mut requests).await;
    let messages = request.body["input"]
        .as_array()
        .expect("messages are available");
    assert!(messages.iter().any(|message| {
        message["type"] == "function_call_output"
            && message["output"]
                .as_str()
                .is_some_and(|content| content.contains("Hello, Shodan!"))
    }));
    let result: Value =
        serde_json::from_slice(&output.stdout).expect("stdout contains one JSON object");
    let duration = result["duration"].as_f64().expect("duration is available");
    let provider_duration = result["provider_duration"]
        .as_f64()
        .expect("provider duration is available");
    let output_tokens_per_second = result["output_tokens_per_second"]
        .as_f64()
        .expect("output token rate is available");
    assert!(duration >= provider_duration);
    assert!(provider_duration > 0.0);
    assert_eq!(
        output_tokens_per_second,
        (1260.0 / provider_duration).round() / 10.0
    );
    let output_text = std::str::from_utf8(&output.stdout).expect("output is UTF-8");
    let rate = output_text
        .split("\"output_tokens_per_second\":")
        .nth(1)
        .expect("rate is present")
        .split(',')
        .next()
        .expect("rate ends");
    assert_eq!(rate.split('.').nth(1).map(str::len), Some(1));
    assert_eq!(
        result,
        json!({
            "status": "completed",
            "final_message": "The exact contents are:\n\n```\nHello, Shodan!\n```\n\n(i.e. the single line `Hello, Shodan!` followed by a trailing newline.)",
            "duration": duration,
            "provider_duration": provider_duration,
            "tool_calls": 1,
            "input_tokens": 641,
            "output_tokens": 126,
            "cached_tokens": 347,
            "output_tokens_per_second": output_tokens_per_second,
            "peak_context_tokens": 419
        })
    );
}

#[tokio::test]
async fn user_sees_benchmark_measurements_when_run_fails() {
    let (address, _requests) = RecordedProvider::build_llama()
        .with_error_response(
            axum::http::StatusCode::BAD_REQUEST,
            include_str!("fixtures/openai/model-error.json"),
        )
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_llama(&address)
        .write()
        .expect("the application snapshot can be written");
    let process = Command::new(env!("CARGO_BIN_EXE_shdn"))
        .env("HOME", home.path())
        .args(["--benchmark", "--prompt", "Say hello."])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .expect("Shodan starts");
    let output = timeout(Duration::from_secs(10), process.wait_with_output())
        .await
        .expect("Shodan exits")
        .expect("Shodan output is available");
    assert!(!output.status.success());
    let result: Value =
        serde_json::from_slice(&output.stdout).expect("stdout contains one JSON object");
    assert_eq!(result["status"], "failed");
    assert!(
        result["error"]
            .as_str()
            .is_some_and(|error| error.contains("Bad Request"))
    );
    assert!(result["final_message"].is_null());
    assert_eq!(result["tool_calls"], 0);
    assert!(result["duration"].as_f64().is_some());
    assert!(result["provider_duration"].as_f64().is_some());
    assert!(result["input_tokens"].is_null());
    assert!(result["output_tokens"].is_null());
    assert!(result["cached_tokens"].is_null());
    assert!(result["peak_context_tokens"].is_null());
    assert!(result["output_tokens_per_second"].is_null());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("Bad Request"), "{error}");
}

#[tokio::test]
async fn user_sees_benchmark_measurements_when_recording_fails() {
    let (address, _provider) = RecordedProvider::build_llama().start().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_llama(&address)
        .write()
        .expect("the application snapshot can be written");
    std::fs::write(home.path().join(".shodan/recordings"), "file")
        .expect("the recording path can be occupied");
    let process = Command::new(env!("CARGO_BIN_EXE_shdn"))
        .env("HOME", home.path())
        .current_dir(home.path())
        .args(["--record", "--benchmark", "--prompt", "Say hello."])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .expect("Shodan starts");
    let output = timeout(Duration::from_secs(10), process.wait_with_output())
        .await
        .expect("Shodan exits")
        .expect("Shodan output is available");
    assert!(!output.status.success());
    let result: Value =
        serde_json::from_slice(&output.stdout).expect("stdout contains a benchmark");
    assert_eq!(result["status"], "failed");
    assert!(
        result["error"]
            .as_str()
            .expect("the error is present")
            .contains("recording")
    );
    assert!(result["duration"].as_f64().is_some());
    assert!(String::from_utf8_lossy(&output.stderr).contains("recording"));
}
