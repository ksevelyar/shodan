use super::support::{
    RecordedProvider, build_app_snapshot, build_test_app, read_bottom_line, read_history,
    receive_request, send_response,
};
use serde_json::{Value, json};

fn configuration(address: &str) -> Value {
    json!({
        "default_provider": "llama",
        "providers": {
            "llama": {"address": "http://127.0.0.1:8080", "default_model": "inkling2-code", "models": [{"name": "inkling2-code"}]},
            "strata": {"address": address, "default_model": "muse-glimmer-1.5", "models": [{"name": "muse-glimmer-1.5", "thinking_level": "low", "hotkey": "ctrl+1"}]}
        }
    })
}

#[tokio::test]
async fn user_chats_with_strata_model() {
    let response = include_str!("fixtures/strata/chat/0001.response.txt");
    let end = response
        .find("event: response.output_text.done")
        .expect("the response streams text");
    let (address, mut provider) = RecordedProvider::build_strata()
        .with_partial_response(response, [0..end, end..response.len()])
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(configuration(&address))
        .write()
        .expect("settings can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--provider", "strata"])
        .run();
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("strata muse-glimmer-1.5"))
        .await;
    application.send_message("Say hello briefly.");
    let mut request = receive_request(&mut provider).await;
    assert_eq!(request.body["model"], "muse-glimmer-1.5");
    assert_eq!(request.body["stream"], true);
    assert_eq!(request.body["reasoning"]["effort"], "low");
    send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Hello!"))
        .await;
    send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("131k"))
        .await;
}

#[tokio::test]
async fn user_continues_conversation_after_strata_has_reasoned() {
    let (address, mut provider) = RecordedProvider::build_strata()
        .with_response(include_str!("fixtures/strata/chat/0001.response.txt"))
        .with_response(include_str!("fixtures/strata/chat/0002.response.txt"))
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(configuration(&address))
        .write()
        .expect("settings can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--provider", "strata"])
        .run();
    application.send_message("Say hello briefly.");
    receive_request(&mut provider).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Hello!"))
        .await;
    application.send_message("Say hello once more.");
    let request = receive_request(&mut provider).await;
    assert!(
        request.body["input"]
            .as_array()
            .expect("input is an array")
            .iter()
            .any(|item| item["type"] == "reasoning"
                && item["content"][0]["type"] == "reasoning_text")
    );
    application
        .wait_for_screen(|screen| read_history(screen).contains("Hello again!"))
        .await;
}

#[tokio::test]
async fn user_switches_to_strata_model_with_hotkey() {
    let (address, mut provider) = RecordedProvider::build_strata()
        .with_response(include_str!("fixtures/strata/chat/0001.response.txt"))
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(configuration(&address))
        .write()
        .expect("settings can be written");
    let mut application = build_test_app(home.path()).run();
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("llama inkling2-code"))
        .await;
    application.press_control_key('1');
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("strata muse-glimmer-1.5"))
        .await;
    application.send_message("Say hello briefly.");
    assert_eq!(
        receive_request(&mut provider).await.body["model"],
        "muse-glimmer-1.5"
    );
    application
        .wait_for_screen(|screen| read_history(screen).contains("Hello!"))
        .await;
}

#[tokio::test]
async fn user_sees_strata_request_error() {
    let (address, mut provider) = RecordedProvider::build_strata()
        .with_error_response(
            axum::http::StatusCode::NOT_FOUND,
            include_str!("fixtures/strata/error/0001.response.txt"),
        )
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    let mut settings = configuration(&address);
    settings["providers"]["strata"]["default_model"] = json!("inkling-2-mini-sq-10");
    settings["providers"]["strata"]["models"] = json!([{"name": "inkling-2-mini-sq-10"}]);
    build_app_snapshot(home.path())
        .build_configuration(settings)
        .write()
        .expect("settings can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--provider", "strata"])
        .run();
    application.send_message("Say hello.");
    receive_request(&mut provider).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("not loaded"))
        .await;
}
