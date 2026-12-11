use super::{
    super::support::read_tool_history,
    super::support::{RecordedProvider, read_bottom_line, read_screen, receive_request_or_error},
};
use crate::features::support::{build_app_snapshot, build_test_app};

async fn list_recorded_directory(scenario: &str, recording: &str) -> String {
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_response(recording)
        .with_response(recording)
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let application = build_test_app(home.path())
        .with_arguments(&["--tools", "ls"])
        .run();
    application.send_message(scenario);
    let mut request = super::super::support::receive_request(&mut requests).await;
    super::super::support::send_response(&mut request).await;
    let request = super::super::support::receive_request(&mut requests).await;
    request.body["input"]
        .as_array()
        .expect("input is an array")
        .iter()
        .find(|item| item["type"] == "function_call_output")
        .expect("the model receives the listing")["output"]
        .as_str()
        .expect("the listing is text")
        .to_owned()
}

#[tokio::test]
async fn user_lists_directory_with_many_entries() {
    let path = std::path::Path::new("target/ls-scenarios/many");
    std::fs::create_dir_all(path).expect("the directory can be created");
    for number in 0..201 {
        std::fs::write(path.join(format!("entry-{number:03}")), "")
            .expect("the file can be created");
    }
    let output = list_recorded_directory(
        "List the directory",
        include_str!(
            "../fixtures/list_directory_with_many_entries/openai/v1-responses/0001.response.txt"
        ),
    )
    .await;
    assert!(output.contains("truncated"));
    let entries: Vec<_> = output
        .lines()
        .filter(|line| line.starts_with("entry-"))
        .collect();
    assert_eq!(entries.len(), 200);
    assert_eq!(entries.first(), Some(&"entry-000"));
    assert_eq!(entries.last(), Some(&"entry-199"));
    std::fs::remove_dir_all(path).expect("the directory can be removed");
}

#[tokio::test]
async fn user_lists_directory_with_long_entry_names() {
    let path = std::path::Path::new("target/ls-scenarios/long");
    std::fs::create_dir_all(path).expect("the directory can be created");
    for number in 0..100 {
        let name = format!("entry-{number:03}-{}", "a".repeat(210));
        std::fs::write(path.join(name), "").expect("the file can be created");
    }
    let output = list_recorded_directory(
        "List the directory",
        include_str!(
            "../fixtures/list_directory_with_long_entry_names/openai/v1-responses/0001.response.txt"
        ),
    )
    .await;
    let (listing, _) = output
        .split_once("\n[results truncated]")
        .expect("the listing is truncated");
    assert!(listing.len() <= 20 * 1024);
    assert!(listing.lines().count() < 100);
    std::fs::remove_dir_all(path).expect("the directory can be removed");
}

#[tokio::test]
async fn user_lists_directory() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "../fixtures/list_directory/llama/v1-chat-completions/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/list_directory/llama/v1-chat-completions/0002.response.txt"
        ))
        .start_paused()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_configuration(
            serde_json::json!({"default_provider":"llama", "providers": {"llama": {
                "address": address, "default_model": "Inkling-2-Mini-UD-IQ3_XXS", "models": [
                    {"name":"Inkling-2-Mini-UD-IQ3_XXS", "thinking_level":"low"},
                    {"name":"Qwen3.8-27B-UD-IQ4_XS", "thinking_level":"low"}
                ]
            }}}),
        )
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .with_arguments(&["--tools", "ls"])
        .run();
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("Inkling-2-Mini-UD-IQ3_XXS"))
        .await;
    application.press_control_key(' ');
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("Qwen3.8-27B-UD-IQ4_XS"))
        .await;
    application.send_message("List all entries in tests/features/fixtures/tools/user_lists_directory, including hidden entries, using the ls tool. Show the exact listing.");
    let mut first_request = receive_request_or_error(&mut requests, &mut application).await;
    crate::features::support::send_response(&mut first_request).await;
    let mut second_request = receive_request_or_error(&mut requests, &mut application).await;
    let messages = second_request.body["messages"]
        .as_array()
        .expect("the conversation is an array");
    let assistant = messages
        .iter()
        .find(|message| message["tool_calls"].is_array())
        .expect("the model requested a tool");
    assert_eq!(assistant["tool_calls"][0]["function"]["name"], "ls");
    let arguments = assistant["tool_calls"][0]["function"]["arguments"]
        .as_str()
        .expect("the tool arguments are text");
    let arguments: serde_json::Value =
        serde_json::from_str(arguments).expect("the tool arguments are JSON");
    let expected_arguments =
        serde_json::json!({"path":"tests/features/fixtures/tools/user_lists_directory"});
    assert_eq!(arguments, expected_arguments);
    let calls = assistant["tool_calls"]
        .as_array()
        .expect("the model returned tool calls");
    let expected_tool_results: &[&str] = &[".settings", "notes.txt", "src/"];
    for call in calls {
        let tool_result = messages
            .iter()
            .find(|message| message["role"] == "tool" && message["tool_call_id"] == call["id"])
            .expect("the conversation contains the result for the tool call");
        let tool_content = tool_result["content"].as_str().expect("the result is text");
        for expected in expected_tool_results {
            assert!(tool_content.contains(expected), "{tool_content}");
        }
    }
    let tool_path = expected_arguments["path"]
        .as_str()
        .expect("the tool path is text");
    application
        .wait_for_screen(|screen| {
            let history = read_tool_history(screen);
            history
                .lines()
                .any(|line| line.trim() == format!("ls {tool_path}"))
                && expected_tool_results
                    .iter()
                    .all(|expected| history.contains(expected))
        })
        .await;
    crate::features::support::send_response(&mut second_request).await;
    let expected_responses: &[&str] = &["Entries shown", ".settings", "notes.txt", "src/"];
    application
        .wait_for_screen(|screen| {
            let screen = read_screen(screen);
            expected_responses
                .iter()
                .all(|expected| screen.contains(expected))
        })
        .await;
}

#[tokio::test]
async fn user_lists_nonexistent_directory() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "../fixtures/list_nonexistent_directory/llama/v1-chat-completions/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/list_nonexistent_directory/llama/v1-chat-completions/0002.response.txt"
        ))
        .start_paused()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_configuration(
            serde_json::json!({"default_provider":"llama", "providers": {"llama": {
                "address": address, "default_model": "Inkling-2-Mini-UD-IQ3_XXS", "models": [
                    {"name":"Inkling-2-Mini-UD-IQ3_XXS", "thinking_level":"low"},
                    {"name":"Qwen3.8-27B-UD-IQ4_XS", "thinking_level":"low"}
                ]
            }}}),
        )
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .with_arguments(&["--tools", "ls"])
        .run();
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("Inkling-2-Mini-UD-IQ3_XXS"))
        .await;
    application.press_control_key(' ');
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("Qwen3.8-27B-UD-IQ4_XS"))
        .await;
    application.send_message(
        "List the directory missing-directory using the ls tool and report the result.",
    );
    let mut first_request = receive_request_or_error(&mut requests, &mut application).await;
    crate::features::support::send_response(&mut first_request).await;
    let mut second_request = receive_request_or_error(&mut requests, &mut application).await;
    let messages = second_request.body["messages"]
        .as_array()
        .expect("the conversation is an array");
    let assistant = messages
        .iter()
        .find(|message| message["tool_calls"].is_array())
        .expect("the model requested a tool");
    assert_eq!(assistant["tool_calls"][0]["function"]["name"], "ls");
    let arguments = assistant["tool_calls"][0]["function"]["arguments"]
        .as_str()
        .expect("the tool arguments are text");
    let arguments: serde_json::Value =
        serde_json::from_str(arguments).expect("the tool arguments are JSON");
    let expected_arguments = serde_json::json!({"path":"missing-directory"});
    assert_eq!(arguments, expected_arguments);
    let calls = assistant["tool_calls"]
        .as_array()
        .expect("the model returned tool calls");
    let expected_tool_results: &[&str] = &["Error:"];
    for call in calls {
        let tool_result = messages
            .iter()
            .find(|message| message["role"] == "tool" && message["tool_call_id"] == call["id"])
            .expect("the conversation contains the result for the tool call");
        let tool_content = tool_result["content"].as_str().expect("the result is text");
        for expected in expected_tool_results {
            assert!(tool_content.contains(expected), "{tool_content}");
        }
    }
    let tool_path = expected_arguments["path"]
        .as_str()
        .expect("the tool path is text");
    application
        .wait_for_screen(|screen| {
            let history = read_tool_history(screen);
            history
                .lines()
                .any(|line| line.trim_start().starts_with("ls") && line.contains(tool_path))
                && expected_tool_results
                    .iter()
                    .all(|expected| history.contains(expected))
        })
        .await;
    crate::features::support::send_response(&mut second_request).await;
    let expected_responses: &[&str] = &["I attempted to list", "failed"];
    application
        .wait_for_screen(|screen| {
            let screen = read_screen(screen);
            expected_responses
                .iter()
                .all(|expected| screen.contains(expected))
        })
        .await;
}
