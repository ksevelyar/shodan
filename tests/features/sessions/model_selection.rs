use std::fs;

use serde_json::json;
use shodan::settings::build_settings;

use super::super::support::{
    CapturedRequest, RecordedProvider, create_home, read_bottom_line, read_screen, receive_request,
    run_test_application, send_response_bytes,
};

async fn send_recorded_chat_response(request: &CapturedRequest, fixture_name: &str) {
    let fixture_path = format!("tests/features/fixtures/llama/chat/{fixture_name}");
    let response =
        fs::read_to_string(&fixture_path).expect("the scenario has a recorded provider response");
    send_response_bytes(request, &response).await;
}

#[tokio::test]
async fn user_cycles_through_configured_models() {
    let (address, mut requests) = RecordedProvider::new().start().await;
    let home = create_home(serde_json::json!({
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
    }));
    let settings =
        build_settings(home.path().to_owned(), Vec::new()).expect("the settings can be built");
    let mut application = run_test_application(settings);
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("Inkling-2-Mini-UD-IQ3_XXS"))
        .await;
    application.press_control_key(' ');
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("Qwen3.8-27B-UD-IQ4_XS"))
        .await;
    application.send_message("Hello");
    let request = receive_request(&mut requests).await;
    assert_eq!(request.body["model"], "Qwen3.8-27B-UD-IQ4_XS");
    send_recorded_chat_response(&request, "qwen-hello-low.txt").await;
    application
        .wait_for_screen(|screen| read_screen(screen).contains("Hello! How can I help you today?"))
        .await;
    application.press_control_key(' ');
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("Inkling-2-Mini-UD-IQ3_XXS"))
        .await;
}

#[tokio::test]
async fn user_selects_model_by_slot() {
    let (address, mut requests) = RecordedProvider::new().start().await;
    let home = create_home(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": address, "default_model": "Inkling-2-Mini-UD-IQ3_XXS", "models": [
            {"name": "Inkling-2-Mini-UD-IQ3_XXS", "slot": 1},
            {"name": "Qwen3.8-27B-UD-IQ4_XS", "slot": 2}
        ]}}
    }));
    let settings = build_settings(home.path().to_owned(), Vec::new()).expect("settings are valid");
    let mut application = run_test_application(settings);
    application.press_control_key('2');
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("Qwen3.8-27B-UD-IQ4_XS"))
        .await;
    application.send_message("Hello");
    let request = receive_request(&mut requests).await;
    assert_eq!(request.body["model"], "Qwen3.8-27B-UD-IQ4_XS");
    send_recorded_chat_response(&request, "qwen-hello-low.txt").await;
    application
        .wait_for_screen(|screen| read_screen(screen).contains("Hello! How can I help you today?"))
        .await;
}

#[tokio::test]
async fn user_cycles_models_while_response_is_in_progress() {
    let (address, mut requests) = RecordedProvider::new().start().await;
    let home = create_home(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": address, "default_model": "Inkling-2-Mini-UD-IQ3_XXS", "models": [
            {"name": "Inkling-2-Mini-UD-IQ3_XXS", "slot": 1},
            {"name": "Qwen3.8-27B-UD-IQ4_XS", "slot": 2}
        ]}}
    }));
    let settings = build_settings(home.path().to_owned(), Vec::new()).expect("settings are valid");
    let mut application = run_test_application(settings);
    application.send_message("Hello");
    let request = receive_request(&mut requests).await;
    assert_eq!(request.body["model"], "Inkling-2-Mini-UD-IQ3_XXS");
    application.press_control_key(' ');
    send_recorded_chat_response(&request, "inkling-hello-low.txt").await;
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("Qwen3.8-27B-UD-IQ4_XS"))
        .await;
    application.send_message("Hello again");
    let request = receive_request(&mut requests).await;
    assert_eq!(request.body["model"], "Qwen3.8-27B-UD-IQ4_XS");
    send_recorded_chat_response(&request, "qwen-hello-low.txt").await;
}

#[tokio::test]
async fn user_selects_model_from_another_provider() {
    let (llama_address, mut llama_requests) = RecordedProvider::new().start().await;
    let (openai_address, mut openai_requests) = RecordedProvider::new().start_openai().await;
    let home = create_home(serde_json::json!({
        "default_provider": "llama",
        "providers": {
            "llama": {"address": llama_address, "default_model": "Inkling-2-Mini-UD-IQ3_XXS", "models": [{"name": "Inkling-2-Mini-UD-IQ3_XXS", "slot": 3}]},
            "openai": {"address": openai_address, "default_model": "gpt-6.1-terra", "models": [{"name": "gpt-6.1-terra", "slot": 1}]}
        }
    }));
    fs::write(home.path().join(".shodan/openai.json"), serde_json::json!({
        "type": "oauth", "access": "recorded-access", "refresh": "recorded-refresh", "expires": 4_102_444_800_000_u64,
        "clientId": "recorded-client", "scopes": ["chatgpt.tokens.use.direct"]
    }).to_string()).expect("credentials can be written");
    let settings = build_settings(home.path().to_owned(), Vec::new()).expect("settings are valid");
    let mut application = run_test_application(settings);
    application.send_message("Hello");
    let request = receive_request(&mut llama_requests).await;
    send_recorded_chat_response(&request, "inkling-hello-low.txt").await;
    application
        .wait_for_screen(|screen| read_screen(screen).contains("Hello! How can I help you today?"))
        .await;
    application.press_control_key('1');
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("openai gpt-6.1-terra"))
        .await;
    application.send_message("Follow up");
    let request = receive_request(&mut openai_requests).await;
    assert_eq!(request.body["model"], "gpt-6.1-terra");
    let input = request.body["input"].to_string();
    assert!(input.contains("Hello! How can I help you today?"));
    assert!(input.contains("Follow up"));
    send_response_bytes(&request, include_str!("../fixtures/openai/chat.txt")).await;
    application.press_control_key('3');
    application
        .wait_for_screen(|screen| {
            read_bottom_line(screen).contains("llama Inkling-2-Mini-UD-IQ3_XXS")
        })
        .await;
    application.send_message("Back to llama");
    let request = receive_request(&mut llama_requests).await;
    assert_eq!(request.body["model"], "Inkling-2-Mini-UD-IQ3_XXS");
    assert!(request.body["messages"].to_string().contains("Follow up"));
    assert!(
        request.body["messages"]
            .to_string()
            .contains("Back to llama")
    );
    send_recorded_chat_response(&request, "inkling-hello-low.txt").await;
}

#[tokio::test]
async fn user_selects_model_while_response_is_in_progress() {
    let (address, mut requests) = RecordedProvider::new().start().await;
    let home = create_home(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": address, "default_model": "Inkling-2-Mini-UD-IQ3_XXS", "models": [
            {"name": "Inkling-2-Mini-UD-IQ3_XXS", "slot": 1},
            {"name": "Qwen3.8-27B-UD-IQ4_XS", "slot": 2}
        ]}}
    }));
    let settings = build_settings(home.path().to_owned(), Vec::new()).expect("settings are valid");
    let mut application = run_test_application(settings);
    application.send_message("Read tests/features/fixtures/tools/user_reads_file/greeting.txt using the read tool and show its exact contents.");
    let request = receive_request(&mut requests).await;
    assert_eq!(request.body["model"], "Inkling-2-Mini-UD-IQ3_XXS");
    application.press_control_key('2');
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("Qwen3.8-27B-UD-IQ4_XS"))
        .await;
    super::super::support::send_scenario_response(&request, "user_reads_file", 1).await;
    let request = receive_request(&mut requests).await;
    assert_eq!(request.body["model"], "Inkling-2-Mini-UD-IQ3_XXS");
    super::super::support::send_scenario_response(&request, "user_reads_file", 2).await;
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains('⏱'))
        .await;
    application.send_message("Hello again");
    let request = receive_request(&mut requests).await;
    assert_eq!(request.body["model"], "Qwen3.8-27B-UD-IQ4_XS");
    send_recorded_chat_response(&request, "qwen-hello-low.txt").await;
}

#[tokio::test]
async fn user_resumes_session_after_sending_message_to_another_provider() {
    let (llama_address, mut llama_requests) = RecordedProvider::new().start().await;
    let (openai_address, mut openai_requests) = RecordedProvider::new().start_openai().await;
    let home = create_home(json!({
        "default_provider": "llama",
        "providers": {
            "llama": {"address": llama_address, "default_model": "Inkling-2-Mini-UD-IQ3_XXS", "models": [{"name": "Inkling-2-Mini-UD-IQ3_XXS", "slot": 3}]},
            "openai": {"address": openai_address, "default_model": "gpt-6.1-terra", "models": [{"name": "gpt-6.1-terra", "slot": 1}]}
        }
    }));
    fs::write(home.path().join(".shodan/openai.json"), json!({
        "type": "oauth", "access": "recorded-access", "refresh": "recorded-refresh", "expires": 4_102_444_800_000_u64,
        "clientId": "recorded-client", "scopes": ["chatgpt.tokens.use.direct"]
    }).to_string()).expect("credentials can be written");
    let settings = build_settings(home.path().to_owned(), Vec::new()).expect("settings are valid");
    let mut application = run_test_application(settings);
    application.send_message("Hello");
    let request = receive_request(&mut llama_requests).await;
    send_recorded_chat_response(&request, "inkling-hello-low.txt").await;
    application
        .wait_for_screen(|screen| read_screen(screen).contains("Hello! How can I help you today?"))
        .await;
    application.press_control_key('1');
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("openai gpt-6.1-terra"))
        .await;
    application.send_message("Follow up");
    let request = receive_request(&mut openai_requests).await;
    assert_eq!(request.body["model"], "gpt-6.1-terra");
    send_response_bytes(&request, include_str!("../fixtures/openai/chat.txt")).await;
    application
        .wait_for_screen(|screen| read_screen(screen).contains("Follow up"))
        .await;
    application.stop().await;
    super::super::support::wait_for_session_unlock(home.path()).await;
    let settings = build_settings(
        home.path().to_owned(),
        vec!["--session".to_owned(), "0".to_owned()],
    )
    .expect("session can be resumed");
    let mut resumed = run_test_application(settings);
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
    let mut application = run_test_application(
        build_settings(home.clone(), ["--provider", "openai"].map(str::to_owned))
            .expect("the settings can be built"),
    );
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
    let mut application = run_test_application(
        build_settings(
            home.clone(),
            ["--provider", "openai", "--model", "gpt-6-luna"].map(str::to_owned),
        )
        .expect("the settings can be built"),
    );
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
    let mut application = run_test_application(
        build_settings(home.clone(), Vec::new()).expect("the settings can be built"),
    );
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
    let result = build_settings(home.clone(), arguments);
    let Err(error) = result else {
        panic!("the unavailable selection must fail")
    };
    assert!(matches!(
        error,
        shodan::application::ApplicationError::Configuration(_)
    ));
    assert!(error.to_string().contains(expected), "{error}");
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
