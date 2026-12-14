use crate::features::support::{build_app_snapshot, build_test_app};
use std::fs;

use serde_json::json;

use super::super::support::{RecordedProvider, read_bottom_line, read_screen, receive_request};

#[tokio::test]
async fn user_cycles_through_configured_models() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "../fixtures/watch_model_thinking/llama/v1-responses/0001.response.txt"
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
    let mut application = build_test_app(application_home.path()).run();
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("Inkling-2-Mini-UD-IQ3_XXS"))
        .await;
    application.press_control_key(' ');
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("Qwen3.8-27B-UD-IQ4_XS"))
        .await;
    application.send_message("Hello");
    let mut request = receive_request(&mut requests).await;
    assert_eq!(request.body["model"], "Qwen3.8-27B-UD-IQ4_XS");
    crate::features::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_screen(screen).contains("Hello! How can I help you today?"))
        .await;
    application.press_control_key(' ');
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("Inkling-2-Mini-UD-IQ3_XXS"))
        .await;
}

#[tokio::test]
async fn user_selects_model_by_hotkey() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "../fixtures/watch_model_thinking/llama/v1-responses/0001.response.txt"
        ))
        .start_paused()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": address, "default_model": "Inkling-2-Mini-UD-IQ3_XXS", "models": [
            {"name": "Inkling-2-Mini-UD-IQ3_XXS", "hotkey": "ctrl+1"},
            {"name": "Qwen3.8-27B-UD-IQ4_XS", "hotkey": "ctrl+i"}
        ]}}
    }))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path()).run();
    application.press_control_key('i');
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("Qwen3.8-27B-UD-IQ4_XS"))
        .await;
    application.send_message("Hello");
    let mut request = receive_request(&mut requests).await;
    assert_eq!(request.body["model"], "Qwen3.8-27B-UD-IQ4_XS");
    crate::features::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_screen(screen).contains("Hello! How can I help you today?"))
        .await;
}

#[tokio::test]
async fn user_cycles_models_while_response_is_in_progress() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "../fixtures/watch_model_thinking/llama/v1-responses/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/watch_model_thinking/llama/v1-responses/0001.response.txt"
        ))
        .start_paused()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": address, "default_model": "Inkling-2-Mini-UD-IQ3_XXS", "models": [
            {"name": "Inkling-2-Mini-UD-IQ3_XXS", "hotkey": "ctrl+1"},
            {"name": "Qwen3.8-27B-UD-IQ4_XS", "hotkey": "ctrl+2"}
        ]}}
    }))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path()).run();
    application.send_message("Hello");
    let mut request = receive_request(&mut requests).await;
    assert_eq!(request.body["model"], "Inkling-2-Mini-UD-IQ3_XXS");
    application.press_control_key(' ');
    crate::features::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("Qwen3.8-27B-UD-IQ4_XS"))
        .await;
    application.send_message("Hello again");
    let mut request = receive_request(&mut requests).await;
    assert_eq!(request.body["model"], "Qwen3.8-27B-UD-IQ4_XS");
    crate::features::support::send_response(&mut request).await;
}

#[tokio::test]
async fn user_selects_model_from_another_provider() {
    let (llama_address, mut llama_requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "../fixtures/watch_model_thinking/llama/v1-responses/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/watch_model_thinking/llama/v1-responses/0001.response.txt"
        ))
        .start_paused()
        .await;
    let (openai_address, mut openai_requests) = RecordedProvider::build_openai()
        .with_response(include_str!("../fixtures/openai/thinking.txt"))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {
            "llama": {"address": llama_address, "default_model": "Inkling-2-Mini-UD-IQ3_XXS", "models": [{"name": "Inkling-2-Mini-UD-IQ3_XXS", "hotkey": "ctrl+3"}]},
            "openai": {"address": openai_address, "default_model": "gpt-6.1-terra", "models": [{"name": "gpt-6.1-terra", "hotkey": "ctrl+1"}]}
        }
    }))
        .write()
        .expect("the application snapshot can be written");
    fs::create_dir_all(home.path().join(".shodan/openai"))
        .expect("the OpenAI directory can be created");
    fs::write(home.path().join(".shodan/openai/authentication.json"), serde_json::json!({
        "type": "oauth", "access": "recorded-access", "refresh": "recorded-refresh", "expires": 4_102_444_800_000_u64,
        "clientId": "recorded-client", "scopes": ["chatgpt.tokens.use.direct"]
    }).to_string()).expect("credentials can be written");
    let mut application = build_test_app(home.path()).run();
    application.send_message("Hello");
    let mut request = receive_request(&mut llama_requests).await;
    crate::features::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_screen(screen).contains("Hello! How can I help you today?"))
        .await;
    application.press_control_key('1');
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("openai gpt-6.1-terra"))
        .await;
    application.send_message("Follow up");
    let mut request = receive_request(&mut openai_requests).await;
    assert_eq!(request.body["model"], "gpt-6.1-terra");
    let input = request.body["input"].to_string();
    assert!(input.contains("Hello! How can I help you today?"));
    assert!(input.contains("Follow up"));
    assert!(!input.contains("reasoning_text"));
    crate::features::support::send_response(&mut request).await;
    application.press_control_key('3');
    application
        .wait_for_screen(|screen| {
            read_bottom_line(screen).contains("llama Inkling-2-Mini-UD-IQ3_XXS")
        })
        .await;
    application.send_message("Back to llama");
    let mut request = receive_request(&mut llama_requests).await;
    assert_eq!(request.body["model"], "Inkling-2-Mini-UD-IQ3_XXS");
    assert!(request.body["input"].to_string().contains("Follow up"));
    assert!(request.body["input"].to_string().contains("Back to llama"));
    assert!(
        request.body["input"]
            .as_array()
            .expect("input is an array")
            .iter()
            .any(|item| item["role"] == "assistant" && item["type"] == "message")
    );
    assert!(
        request.body["input"]
            .as_array()
            .expect("input is an array")
            .iter()
            .all(|item| item["type"] != "reasoning")
    );
    crate::features::support::send_response(&mut request).await;
}

#[tokio::test]
async fn user_selects_model_while_response_is_in_progress() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "../fixtures/read_file/llama/v1-responses/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/read_file/llama/v1-responses/0002.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/watch_model_thinking/llama/v1-responses/0001.response.txt"
        ))
        .start_paused()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": address, "default_model": "Inkling-2-Mini-UD-IQ3_XXS", "models": [
            {"name": "Inkling-2-Mini-UD-IQ3_XXS", "hotkey": "ctrl+1"},
            {"name": "Qwen3.8-27B-UD-IQ4_XS", "hotkey": "ctrl+2"}
        ]}}
    }))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path()).run();
    application.send_message("Read tests/features/fixtures/tools/user_reads_file/greeting.txt using the read tool and show its exact contents.");
    let mut request = receive_request(&mut requests).await;
    assert_eq!(request.body["model"], "Inkling-2-Mini-UD-IQ3_XXS");
    application.press_control_key('2');
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("Qwen3.8-27B-UD-IQ4_XS"))
        .await;
    crate::features::support::send_response(&mut request).await;
    let mut request = receive_request(&mut requests).await;
    assert_eq!(request.body["model"], "Inkling-2-Mini-UD-IQ3_XXS");
    crate::features::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains('⌛'))
        .await;
    application.send_message("Hello again");
    let mut request = receive_request(&mut requests).await;
    assert_eq!(request.body["model"], "Qwen3.8-27B-UD-IQ4_XS");
    crate::features::support::send_response(&mut request).await;
}

#[tokio::test]
async fn user_resumes_session_after_sending_message_to_another_provider() {
    let (llama_address, _llama_requests) = RecordedProvider::build_llama().start().await;
    let (openai_address, _openai_requests) = RecordedProvider::build_openai().start().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    let session = super::super::support::get_project_session_path("26-01-01_00-00-00-000.jsonl");
    super::super::support::build_app_snapshot(home.path())
        .build_configuration(json!({
            "default_provider": "llama",
            "providers": {
                "llama": {"address": llama_address, "default_model": "Inkling-2-Mini-UD-IQ3_XXS", "models": [{"name": "Inkling-2-Mini-UD-IQ3_XXS", "hotkey": "ctrl+3"}]},
                "openai": {"address": openai_address, "default_model": "gpt-6.1-terra", "models": [{"name": "gpt-6.1-terra", "hotkey": "ctrl+1"}]}
            }
        }))
        .build_file(session, include_str!("../fixtures/sessions/user_resumes_session_after_sending_message_to_another_provider.jsonl"))
        .write()
        .expect("the application snapshot can be written");
    let mut resumed = super::super::support::build_test_app(home.path())
        .with_arguments(&["--session", "0"])
        .run();
    resumed
        .wait_for_screen(|screen| {
            read_bottom_line(screen).contains("openai gpt-6.1-terra")
                && read_screen(screen).contains("Follow up")
        })
        .await;
}

fn create_configuration(default_provider: &str) -> (std::path::PathBuf, String) {
    let home = std::env::temp_dir().join(format!("shodan-home-{}", uuid::Uuid::new_v4()));
    let directory = home.join(".shodan");
    std::fs::create_dir_all(&directory).expect("the configuration directory can be created");
    let configuration = json!({
        "default_provider": default_provider,
        "providers": {
            "llama": {"address": "http://127.0.0.1:8080", "default_model": "Inkling-2-Mini-UD-IQ3_XXS", "models": [{"name": "Inkling-2-Mini-UD-IQ3_XXS", "thinking_level": "low"}]},
            "openai": {"default_model": "gpt-6.1-terra", "models": [{"name": "gpt-6.1-terra", "thinking_level": "high"}, {"name": "gpt-6-luna", "thinking_level": "max"}]}
        }
    }).to_string();
    std::fs::write(directory.join("settings.json"), &configuration)
        .expect("the configuration can be written");
    (home, configuration)
}

fn assert_preserved(home: &std::path::Path, configuration: &str) {
    let actual = std::fs::read_to_string(home.join(".shodan/settings.json"))
        .expect("the configuration is readable");
    assert_eq!(actual, configuration);
}

#[tokio::test]
async fn user_selects_provider() {
    let (home, configuration) = create_configuration("llama");
    let mut application = build_test_app(&home)
        .with_arguments(&["--provider", "openai"])
        .run();
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("openai gpt-6.1-terra high"))
        .await;
    assert_preserved(&home, &configuration);
    application.stop().await;
    std::fs::remove_dir_all(home).expect("the home directory can be removed");
}

#[tokio::test]
async fn user_selects_model() {
    let (home, configuration) = create_configuration("llama");
    let mut application = build_test_app(&home)
        .with_arguments(&["--provider", "openai"])
        .with_arguments(&["--model", "gpt-6-luna"])
        .run();
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("openai gpt-6-luna max"))
        .await;
    assert_preserved(&home, &configuration);
    application.stop().await;
    std::fs::remove_dir_all(home).expect("the home directory can be removed");
}

#[tokio::test]
async fn user_cycles_through_configured_openai_models() {
    let (home, configuration) = create_configuration("openai");
    let mut application = build_test_app(&home).run();
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("openai gpt-6.1-terra high"))
        .await;
    application.press_control_key(' ');
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("openai gpt-6-luna max"))
        .await;
    application.press_control_key(' ');
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("openai gpt-6.1-terra high"))
        .await;
    assert_preserved(&home, &configuration);
    application.stop().await;
    std::fs::remove_dir_all(home).expect("the home directory can be removed");
}

fn assert_selection_error(provider: Option<&str>, model: Option<&str>, expected: &str) {
    let (home, configuration) = create_configuration("llama");
    let arguments = provider
        .into_iter()
        .flat_map(|value| ["--provider", value])
        .chain(model.into_iter().flat_map(|value| ["--model", value]))
        .map(str::to_owned);
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
        .arg("--state")
        .arg(home.join(".shodan"))
        .args(arguments)
        .output()
        .expect("Shodan starts");
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("Configuration"));
    assert!(error.contains(expected), "{error}");
    assert_preserved(&home, &configuration);
    std::fs::remove_dir_all(home).expect("the home directory can be removed");
}

#[test]
fn user_selects_unavailable_provider() {
    assert_selection_error(Some("unavailable"), None, "unavailable");
}

#[test]
fn user_selects_unavailable_model() {
    assert_selection_error(Some("openai"), Some("missing-model"), "missing-model");
}
