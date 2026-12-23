use crate::features::support::{build_app_snapshot, build_test_app};

use super::super::super::support::{
    RecordedProvider, read_bottom_line, read_history, read_login_authorization_url,
    read_login_redirect,
};

#[tokio::test]
async fn user_combines_login_with_session() {
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": "http://127.0.0.1:8080", "default_model": "model", "models": [{"name": "model"}]}}
    }))
        .write()
        .expect("the application snapshot can be written");
    for arguments in [
        ["login", "openai", "--session", "0"],
        ["--session", "0", "login", "openai"],
    ] {
        let output = tokio::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
            .arg("--state")
            .arg(home.path().join(".shodan"))
            .args(arguments)
            .output()
            .await
            .expect("Shodan starts");
        assert!(!output.status.success());
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(error.contains("login cannot be combined with --session"));
    }
}

#[tokio::test]
async fn user_configures_clipboard_command() {
    let home = tempfile::tempdir().expect("the test home can be created");
    let clipboard_path = home.path().join("clipboard");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": "http://127.0.0.1:8080", "default_model": "model", "models": [{"name": "model"}]}},
        "clipboard_command": ["sh", "-c", "cat > \"$1\"", "clipboard", clipboard_path]
    }))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["login", "openai"])
        .run();
    let screen = application
        .wait_for_screen(|screen| read_history(screen).contains("copied to your clipboard"))
        .await;
    let authorization_url = std::fs::read_to_string(clipboard_path)
        .expect("the command received the authorization URL");
    let url = reqwest::Url::parse(&authorization_url).expect("the copied URL is valid");
    assert_eq!(url.host_str(), Some("auth.openai.com"));
    assert_eq!(url, read_login_authorization_url(&screen));
}

#[tokio::test]
async fn user_continues_with_refreshed_credentials() {
    let (address, _requests) = RecordedProvider::build_openai()
        .with_response(include_str!("../../fixtures/openai/chat.txt"))
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let path = home.path().join(".shodan/openai/authentication.json");
    let mut credential: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).expect("the credentials can be read"))
            .expect("the credentials are valid");
    credential["expires"] = serde_json::json!(0);
    std::fs::write(&path, credential.to_string()).expect("the expired credentials can be written");
    let mut application = build_test_app(home.path()).run();
    application.send_message("Greet me");
    application
        .wait_for_screen(|screen| read_history(screen).contains("Hello, world!"))
        .await;
    let credential: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).expect("the credentials can be read"))
            .expect("the credentials are valid");
    let recorded: serde_json::Value = serde_json::from_str(include_str!(
        "../../fixtures/openai/authentication/refresh.json"
    ))
    .expect("the recorded response is valid");
    assert_eq!(credential["access"], recorded["access_token"]);
    assert_eq!(credential["refresh"], recorded["refresh_token"]);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(path)
                .expect("the credentials exist")
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
    }
}

#[tokio::test]
async fn user_sees_authentication_error() {
    let (address, _provider) = RecordedProvider::build_openai().start().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let path = home.path().join(".shodan/openai/authentication.json");
    let mut credential: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).expect("the credentials can be read"))
            .expect("the credentials are valid");
    credential["expires"] = serde_json::json!(0);
    credential["clientId"] = serde_json::json!("invalid-client");
    std::fs::write(path, credential.to_string()).expect("the expired credentials can be written");
    let mut application = build_test_app(home.path()).run();
    application.send_message("Hello");
    application
        .wait_for_screen(|screen| {
            super::super::super::support::read_screen(screen).contains("shdn login openai")
        })
        .await;
}

#[tokio::test]
async fn user_sees_invalid_openai_identity() {
    let (address, _provider) = RecordedProvider::build_openai().start().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    std::fs::remove_file(home.path().join(".shodan/openai/authentication.json"))
        .expect("the credentials can be removed");
    let mut application = build_test_app(home.path())
        .with_arguments(&["login", "openai"])
        .build_clipboard_command(vec!["true".to_owned()])
        .run();
    let screen = application
        .wait_for_screen(|screen| read_history(screen).contains("auth.openai.com"))
        .await;
    let redirect = read_login_redirect(&screen);
    application.send_message(&format!(
        "{redirect}&code=recorded-code&client_id=recorded-client"
    ));
    application
        .wait_for_screen(|screen| read_history(screen).contains("Invalid OpenAI identity"))
        .await;
}

#[tokio::test]
async fn user_starts_openai_login_again() {
    let home_directory = std::env::temp_dir().join(format!("shodan-home-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&home_directory).expect("the home directory can be created");
    let original_settings = serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": "http://127.0.0.1:8080", "default_model": "model", "models": [{"name": "model"}]}},
        "clipboard_command": ["true"]
    });
    build_app_snapshot(&home_directory)
        .build_configuration(original_settings.clone())
        .write()
        .expect("the application snapshot can be written");
    let path = home_directory.join(".shodan/settings.json");
    let mut identifiers = Vec::new();
    for _ in 0..2 {
        let mut application = build_test_app(&home_directory)
            .with_arguments(&["login", "openai"])
            .build_clipboard_command(vec!["true".to_owned()])
            .run();
        let screen = application
            .wait_for_screen(|screen| read_history(screen).contains("auth.openai.com"))
            .await;
        let authorization_url = read_login_authorization_url(&screen);
        let identifier = authorization_url
            .query_pairs()
            .find(|(name, _)| name == "ext_agent_host_id")
            .expect("the authorization URL identifies the installation")
            .1
            .into_owned();
        identifiers.push(identifier);
        let redirect = read_login_redirect(&screen);
        application.send_message(&format!("{redirect}&error=access_denied"));
        application
            .wait_for_screen(|screen| read_history(screen).contains("access_denied"))
            .await;
        drop(application);
    }
    let saved_settings: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).expect("the settings can be read"))
            .expect("the settings are valid JSON");
    let identifier = std::fs::read_to_string(home_directory.join(".shodan/openai/host-id"))
        .expect("the host identifier is saved");
    let identifier = identifier.trim();
    uuid::Uuid::parse_str(identifier).expect("the device identifier is a UUID");
    assert_eq!(identifiers[0], format!("urn:uuid:{identifier}"));
    assert_eq!(identifiers[1], identifiers[0]);
    assert_eq!(saved_settings, original_settings);
    std::fs::remove_dir_all(home_directory).expect("the home directory can be removed");
}

#[tokio::test]
async fn user_cancels_login() {
    let home = tempfile::tempdir().expect("the test home can be created");
    let mut application = build_test_app(home.path())
        .with_arguments(&["login", "openai"])
        .build_clipboard_command(vec!["true".to_owned()])
        .run();
    let screen = application
        .wait_for_screen(|screen| read_history(screen).contains("auth.openai.com"))
        .await;
    let callback = read_login_redirect(&screen);
    let port = callback
        .port_or_known_default()
        .expect("the callback has a port");
    application.press_key(crossterm::event::KeyCode::Esc);
    application
        .wait_for_screen(|screen| {
            !read_history(screen).contains("auth.openai.com")
                && read_bottom_line(screen).contains("openai gpt-6.1-terra")
        })
        .await;
    let listener = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            if let Ok(listener) = tokio::net::TcpListener::bind(("127.0.0.1", port)).await {
                break listener;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the login callback stops");
    assert!(
        !home
            .path()
            .join(".shodan/openai/authentication.json")
            .exists()
    );
    drop(listener);
    application.stop().await;
}

#[tokio::test]
async fn user_sees_login_error() {
    let home_directory = std::env::temp_dir().join(format!("shodan-home-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&home_directory).expect("the home directory can be created");
    let mut application = build_test_app(&home_directory)
        .with_arguments(&["login", "openai"])
        .build_clipboard_command(vec!["true".to_owned()])
        .run();
    let screen = application
        .wait_for_screen(|screen| read_history(screen).contains("auth.openai.com"))
        .await;
    let redirect = read_login_redirect(&screen);
    application.send_message(&format!("{redirect}&error=access_denied"));
    application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains("ChatGPT authorization failed: access_denied")
        })
        .await;
    drop(application);
    std::fs::remove_dir_all(home_directory).expect("the home directory can be removed");
}

#[tokio::test]
async fn user_continues_login_after_invalid_redirect_url() {
    let home_directory = std::env::temp_dir().join(format!("shodan-home-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&home_directory).expect("the home directory can be created");
    let mut application = build_test_app(&home_directory)
        .with_arguments(&["login", "openai"])
        .build_clipboard_command(vec!["true".to_owned()])
        .run();
    let screen = application
        .wait_for_screen(|screen| read_history(screen).contains("auth.openai.com"))
        .await;
    let redirect = read_login_redirect(&screen);
    application.send_message("invalid");
    application
        .wait_for_screen(|screen| read_history(screen).contains("Paste the full callback URL"))
        .await;
    let mut wrong_port = redirect.clone();
    let port = wrong_port
        .port_or_known_default()
        .expect("the callback has a port");
    wrong_port
        .set_port(Some(if port == 1 { 2 } else { 1 }))
        .expect("the callback port can be changed");
    application.send_message(wrong_port.as_str());
    application
        .wait_for_screen(|screen| read_history(screen).contains("The redirect URL must start"))
        .await;
    application.send_message(&format!("{redirect}&error=access_denied"));
    application
        .wait_for_screen(|screen| {
            read_history(screen).contains("authorization failed: access_denied")
        })
        .await;
    drop(application);
    std::fs::remove_dir_all(home_directory).expect("the home directory can be removed");
}

#[tokio::test]
async fn user_receives_callback_after_invalid_redirect_url() {
    let home_directory = std::env::temp_dir().join(format!("shodan-home-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&home_directory).expect("the home directory can be created");
    let mut application = build_test_app(&home_directory)
        .with_arguments(&["login", "openai"])
        .build_clipboard_command(vec!["true".to_owned()])
        .run();
    let screen = application
        .wait_for_screen(|screen| read_history(screen).contains("auth.openai.com"))
        .await;
    let redirect = read_login_redirect(&screen);
    application.send_message("invalid");
    application
        .wait_for_screen(|screen| read_history(screen).contains("Paste the full callback URL"))
        .await;
    reqwest::Client::builder()
        .no_proxy()
        .build()
        .expect("the callback client can be built")
        .get(format!("{redirect}&error=access_denied"))
        .send()
        .await
        .expect("the browser reaches the callback");
    application
        .wait_for_screen(|screen| {
            read_history(screen).contains("authorization failed: access_denied")
        })
        .await;
    drop(application);
    std::fs::remove_dir_all(home_directory).expect("the home directory can be removed");
}

#[tokio::test]
async fn user_starts_openai_login_with_initial_model() {
    let home_directory = std::env::temp_dir().join(format!("shodan-home-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&home_directory).expect("the home directory can be created");
    let mut application = build_test_app(&home_directory)
        .with_arguments(&["login", "openai"])
        .build_clipboard_command(vec!["true".to_owned()])
        .run();
    application
        .wait_for_screen(|screen| {
            read_history(screen).contains("auth.openai.com")
                && read_bottom_line(screen).contains("openai gpt-6.1-terra high")
        })
        .await;
    drop(application);
    std::fs::remove_dir_all(home_directory).expect("the home directory can be removed");
}

#[tokio::test]
async fn user_starts_openai_login_with_configured_model() {
    let home_directory = std::env::temp_dir().join(format!("shodan-home-{}", uuid::Uuid::new_v4()));
    let configuration_directory = home_directory.join(".shodan");
    std::fs::create_dir_all(&configuration_directory)
        .expect("the configuration directory can be created");
    let configuration = serde_json::json!({
        "default_provider": "llama",
        "providers": {
            "llama": {
                "address": "http://127.0.0.1:8080",
                "default_model": "inkling2-code",
                "models": [{"name": "inkling2-code", "thinking_level": "low"}]
            },
            "openai": {
                "default_model": "gpt-6-luna",
                "models": [{"name": "gpt-6-luna", "thinking_level": "max"}]
            }
        }
    });
    std::fs::write(
        configuration_directory.join("settings.json"),
        configuration.to_string(),
    )
    .expect("the provider configuration can be written");
    let mut application = build_test_app(&home_directory)
        .with_arguments(&["login", "openai"])
        .build_clipboard_command(vec!["true".to_owned()])
        .run();
    application
        .wait_for_screen(|screen| {
            read_history(screen).contains("auth.openai.com")
                && read_bottom_line(screen).contains("openai gpt-6-luna max")
        })
        .await;
    drop(application);
    std::fs::remove_dir_all(home_directory).expect("the home directory can be removed");
}
