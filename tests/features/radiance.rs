use super::support::{
    RecordedProvider, build_app_snapshot, build_test_app, read_bottom_line, read_history,
    receive_request, send_response,
};
use serde_json::{Value, json};

fn configuration(address: &str, model: &str) -> Value {
    json!({
        "default_provider": "llama",
        "providers": {
            "llama": {"address": "http://127.0.0.1:8080", "default_model": "inkling2-code", "models": [{"name": "inkling2-code"}]},
            "radiance": {"address": address, "default_model": model, "models": [{"name": model, "thinking_level": "low"}]}
        }
    })
}

#[tokio::test]
async fn user_chats_with_radiance_model() {
    let response = include_str!("fixtures/radiance/hello.response.txt");
    let end = response
        .find("event: response.output_text.done")
        .expect("the response streams text");
    let (address, mut requests) = RecordedProvider::build_radiance()
        .with_partial_response(response, [0..end, end..response.len()])
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(configuration(&address, "inkling2-code"))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--provider", "radiance", "--model", "inkling2-code"])
        .run();
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("radiance inkling2-code"))
        .await;
    application.send_message("Say hello briefly.");
    let mut request = receive_request(&mut requests).await;
    assert_eq!(request.body["model"], "inkling2-code");
    assert_eq!(request.body["stream"], true);
    assert_eq!(request.body["reasoning"]["effort"], "low");
    send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Hello!"))
        .await;
    send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("CX0%/131k"))
        .await;
}

#[tokio::test]
async fn user_switches_to_radiance_model_with_hotkey() {
    let (address, mut requests) = RecordedProvider::build_radiance()
        .with_response(include_str!("fixtures/radiance/hello.response.txt"))
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    let mut settings = configuration(&address, "qwen4-code");
    settings["providers"]["radiance"]["models"] = json!([
        {"name": "qwen4-code"},
        {"name": "inkling2-code", "thinking_level": "low", "hotkey": "ctrl+1"}
    ]);
    build_app_snapshot(home.path())
        .build_configuration(settings)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path()).run();
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("llama inkling2-code"))
        .await;
    application.press_control_key('1');
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("radiance inkling2-code"))
        .await;
    application.send_message("Say hello briefly.");
    let request = receive_request(&mut requests).await;
    assert_eq!(request.body["model"], "inkling2-code");
    application
        .wait_for_screen(|screen| read_history(screen).contains("Hello!"))
        .await;
}

#[tokio::test]
async fn user_continues_after_radiance_thinking() {
    let response = include_str!("fixtures/radiance/hello.response.txt");
    let (address, mut requests) = RecordedProvider::build_radiance()
        .with_response(response)
        .with_response(response)
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(configuration(&address, "inkling2-code"))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--provider", "radiance"])
        .run();
    application.send_message("Say hello briefly.");
    let mut request = receive_request(&mut requests).await;
    send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Hello!"))
        .await;
    application.send_message("Again.");
    let mut request = receive_request(&mut requests).await;
    assert!(
        request.body["input"]
            .as_array()
            .expect("input is an array")
            .iter()
            .any(|item| item["type"] == "reasoning"
                && item["content"][0]["type"] == "reasoning_text")
    );
    send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_history(screen).matches("Hello!").count() == 2)
        .await;
}

#[tokio::test]
async fn user_resumes_radiance_conversation_with_tool_result() {
    let (address, mut requests) = RecordedProvider::build_radiance()
        .with_response(include_str!("fixtures/radiance/0001.response.txt"))
        .with_response(include_str!("fixtures/radiance/0002.response.txt"))
        .with_response(include_str!("fixtures/radiance/0003.response.txt"))
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(configuration(&address, "inkling2-code"))
        .write()
        .expect("the application snapshot can be written");
    std::fs::write(home.path().join("greeting.txt"), "Hello, Shodan!\n").expect("greeting exists");
    let process = tokio::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
        .env("HOME", home.path())
        .current_dir(home.path())
        .args([
            "--provider",
            "radiance",
            "--tools",
            "read",
            "--prompt",
            "Use read to open greeting.txt and report its exact contents.",
        ])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .expect("Shodan starts");
    receive_request(&mut requests).await;
    let request = receive_request(&mut requests).await;
    assert!(
        request.body["input"]
            .as_array()
            .expect("input is an array")
            .iter()
            .any(|item| item["type"] == "function_call_output"
                && item["output"] == "Hello, Shodan!\n")
    );
    let output = process.wait_with_output().await.expect("Shodan exits");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let process = tokio::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
        .env("HOME", home.path())
        .current_dir(home.path())
        .args([
            "--session",
            "0",
            "--prompt",
            "What exact file content did you read earlier?",
        ])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .expect("Shodan resumes");
    let request = receive_request(&mut requests).await;
    assert!(
        request.body["input"]
            .as_array()
            .expect("input is an array")
            .iter()
            .any(|item| item["type"] == "function_call_output"
                && item["output"] == "Hello, Shodan!\n")
    );
    let output = process.wait_with_output().await.expect("Shodan exits");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("Hello, Shodan!"));
}

#[tokio::test]
async fn user_sees_radiance_request_error() {
    let (address, mut requests) = RecordedProvider::build_radiance()
        .with_error_response(
            axum::http::StatusCode::NOT_FOUND,
            include_str!("fixtures/radiance/model-error.json"),
        )
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(configuration(&address, "missing"))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--provider", "radiance"])
        .run();
    application.send_message("Hello");
    receive_request(&mut requests).await;
    application
        .wait_for_screen(|screen| {
            read_history(screen).contains("no model 'missing' is served here")
        })
        .await;
}
