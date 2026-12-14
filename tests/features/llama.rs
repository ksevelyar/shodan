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
            "fixtures/connect_to_configured_server/llama/v1-responses/0001.response.txt"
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
                    "default_model": "Inkling-2-Mini-UD-IQ3_XXS",
                    "models": [
                        {
                            "name": "Inkling-2-Mini-UD-IQ3_XXS",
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
    assert_eq!(request.body["model"], "Inkling-2-Mini-UD-IQ3_XXS");
    crate::features::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Hello!"))
        .await;
}

#[tokio::test]
async fn user_resumes_conversation_with_tool_result() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/resume_conversation_with_tool_result/llama/v1-responses/0001.response.txt"
        ))
        .with_response(include_str!(
            "fixtures/resume_conversation_with_tool_result/llama/v1-responses/0002.response.txt"
        ))
        .with_response(include_str!(
            "fixtures/resume_conversation_with_tool_result/llama/v1-responses/0003.response.txt"
        ))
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
            "--tools",
            "read",
            "--prompt",
            "Use read to open tests/features/fixtures/tools/user_reads_file/greeting.txt and report its exact contents.",
        ])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .expect("Shodan starts");
    receive_request(&mut requests).await;
    receive_request(&mut requests).await;
    let output = process.wait_with_output().await.expect("Shodan exits");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let process = tokio::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
        .env("HOME", home.path())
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
            "fixtures/abort_running_command/llama/v1-responses/0001.response.txt"
        ))
        .with_response(include_str!(
            "fixtures/abort_running_command/llama/v1-responses/0002.response.txt"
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
                    "default_model": "Inkling-2-Mini-UD-IQ3_XXS",
                    "models": [
                        {
                            "name": "Inkling-2-Mini-UD-IQ3_XXS",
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
        .wait_for_screen(|screen| read_bottom_line(screen).contains("Inkling-2-Mini-UD-IQ3_XXS"))
        .await;
    application.send_message("Run the command sleep 30 using the bash tool.");
    let request = receive_request_or_error(&mut requests, &mut application).await;
    assert_eq!(request.body["model"], "Inkling-2-Mini-UD-IQ3_XXS");
    wait_for_tool_process_start("sleep 30").await;
    application.press_key(KeyCode::Esc);
    let interruption = "The tool call was interrupted. Side effects are unknown.";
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
