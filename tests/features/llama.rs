use crate::features::support::{build_app_snapshot, build_test_app};
use crossterm::event::KeyCode;

use super::support::{
    RecordedProvider, read_bottom_line, read_history, read_screen, receive_request,
    receive_request_or_error, wait_for_tool_process_death, wait_for_tool_process_start,
};

#[tokio::test]
async fn user_connects_to_configured_server() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!("fixtures/llama/chat/inkling-hello-low.txt"))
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
        .wait_for_screen(|screen| read_history(screen).contains("Hello! How can I help you today?"))
        .await;
}

#[tokio::test]
async fn user_aborts_running_command() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/abort_running_command/llama/v1-chat-completions/0001.response.txt"
        ))
        .with_response(include_str!(
            "fixtures/abort_running_command/llama/v1-chat-completions/0002.response.txt"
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
    let messages = second_request.body["messages"]
        .as_array()
        .expect("the conversation is an array");
    assert!(messages.iter().any(|message| message["role"] == "user"
        && message["content"] == "Run the command sleep 30 using the bash tool."));
    let call = messages
        .iter()
        .flat_map(|message| message["tool_calls"].as_array().into_iter().flatten())
        .find(|call| call["function"]["name"] == "bash")
        .expect("the model receives the interrupted command");
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(
            call["function"]["arguments"]
                .as_str()
                .expect("the command arguments are text")
        )
        .expect("the command arguments are valid")["command"],
        "sleep 30 && echo done"
    );
    assert!(messages.iter().any(|message| {
        message["role"] == "tool"
            && message["tool_call_id"] == call["id"]
            && message["content"] == interruption
    }));
    application
        .wait_for_screen(|screen| read_screen(screen).contains("Hello"))
        .await;
}
