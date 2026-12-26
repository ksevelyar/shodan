use crate::features::support::{build_app_snapshot, build_test_app};
use crossterm::event::KeyCode;

use super::support::{
    RecordedProvider, read_bottom_line, read_history, read_screen, receive_request,
    receive_request_or_error, wait_for_tool_process_death, wait_for_tool_process_start,
};

#[tokio::test]
async fn user_connects_to_configured_server() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/connect_to_configured_server/0001.response.txt"
        ))
        .start_paused()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_configuration(serde_json::json!({
            "default_provider": "llama",
            "providers": {
                "llama": {
                    "address": address,
                    "default_model": "inkling2-code",
                    "models": [
                        {
                            "name": "inkling2-code",
                            "thinking_level": "low"
                        }
                    ]
                }
            }
        }))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path()).run();
    application.send_message("Hello");
    let mut request = receive_request(&mut requests).await;
    assert_eq!(request.body["model"], "inkling2-code");
    crate::features::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Hello!"))
        .await;
}

#[tokio::test]
async fn user_continues_after_llama_thinking() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/watch_model_thinking/0001.response.txt"
        ))
        .with_response(include_str!(
            "fixtures/llama/watch_model_thinking/0001.response.txt"
        ))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_llama(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--provider", "llama"])
        .run();
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("inkling2-code"))
        .await;
    application.send_message("Say hello.");
    let mut request = receive_request(&mut requests).await;
    crate::features::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Hello! How can I help you today?"))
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
    crate::features::support::send_response(&mut request).await;
}

#[tokio::test]
async fn user_resumes_conversation_with_tool_result() {
    let workspace = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/features/fixtures/assets/workspace/project"
    );
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!("fixtures/llama/read_file/0001.response.txt"))
        .with_response(include_str!("fixtures/llama/read_file/0002.response.txt"))
        .with_response(include_str!("fixtures/llama/read_file/0003.response.txt"))
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_llama(&address)
        .write()
        .expect("the application snapshot can be written");
    let process = tokio::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
        .env("HOME", home.path())
        .args([
            "--working-directory",
            workspace,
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
    let first_request = receive_request(&mut requests).await;
    let tool_request = receive_request(&mut requests).await;
    assert_eq!(first_request.body["tools"], tool_request.body["tools"]);
    let output = process.wait_with_output().await.expect("Shodan exits");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let process = tokio::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
        .env("HOME", home.path())
        .args([
            "--working-directory",
            workspace,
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
    assert_eq!(first_request.body["tools"], request.body["tools"]);
    let input = request.body["input"]
        .as_array()
        .expect("history is present");
    assert!(
        input
            .iter()
            .any(|item| item["type"] == "function_call" && item["name"] == "read")
    );
    assert!(
        input
            .iter()
            .any(|item| item["type"] == "function_call_output"
                && item["output"] == "Hello, Shodan!\n")
    );
    assert!(
        input
            .iter()
            .any(|item| item["type"] == "message" && item["role"] == "assistant")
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
async fn user_aborts_running_command() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/abort_running_command/0001.response.txt"
        ))
        .with_response(include_str!(
            "fixtures/llama/abort_running_command/0002.response.txt"
        ))
        .start()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_configuration(serde_json::json!({
            "default_provider": "llama",
            "providers": {
                "llama": {
                    "address": address,
                    "default_model": "inkling2-code",
                    "models": [
                        {
                            "name": "inkling2-code",
                            "thinking_level": "low"
                        },
                        {
                            "name": "Qwen3.8-27B-UD-IQ4_XS",
                            "thinking_level": "low"
                        }
                    ]
                }
            }
        }))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .with_arguments(&["--tools", "bash"])
        .run();
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("inkling2-code"))
        .await;
    application.send_message("Run the command sleep 30 using the bash tool.");
    let request = receive_request_or_error(&mut requests, &mut application).await;
    assert_eq!(request.body["model"], "inkling2-code");
    wait_for_tool_process_start("sleep 30").await;
    application.press_key(KeyCode::Esc);
    let interruption = "Error: The tool call was interrupted. Side effects are unknown.";
    let screen = application
        .wait_for_screen(|screen| read_history(screen).contains(interruption))
        .await;
    assert!(!read_history(&screen).contains("Request was aborted"));
    wait_for_tool_process_death("sleep 30").await;
    application.send_message("Ignore the previous request. Say hello.");
    let second_request = receive_request_or_error(&mut requests, &mut application).await;
    let messages = second_request.body["input"]
        .as_array()
        .expect("the conversation is an array");
    assert!(messages.iter().any(|message| message["role"] == "user"
        && message["content"] == "Run the command sleep 30 using the bash tool."));
    let call = messages
        .iter()
        .find(|call| call["type"] == "function_call" && call["name"] == "bash")
        .expect("the model receives the interrupted command");
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(
            call["arguments"]
                .as_str()
                .expect("the command arguments are text")
        )
        .expect("the command arguments are valid")["command"],
        "sleep 30 && echo done"
    );
    assert!(messages.iter().any(|message| {
        message["type"] == "function_call_output"
            && message["call_id"] == call["call_id"]
            && message["output"] == interruption
    }));
    application
        .wait_for_screen(|screen| read_screen(screen).contains("Hello"))
        .await;
}
