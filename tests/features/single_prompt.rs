use crate::features::support::build_app_snapshot;
use std::{process::Stdio, time::Duration};

use serde_json::json;
use tokio::{
    process::{Child, Command},
    time::timeout,
};

use super::support::{RecordedProvider, receive_request};

fn start_shodan(home_directory: &std::path::Path, arguments: &[&str]) -> Child {
    Command::new(env!("CARGO_BIN_EXE_shdn"))
        .env("HOME", home_directory)
        .args(arguments)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .expect("Shodan starts")
}

fn start_recorded_prompt(home_directory: &std::path::Path) -> Child {
    Command::new(env!("CARGO_BIN_EXE_shdn"))
        .env("HOME", home_directory)
        .current_dir(home_directory)
        .args(["--record", "--prompt", "Say hello."])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .expect("Shodan starts")
}

async fn collect_output(process: Child) -> std::process::Output {
    timeout(Duration::from_secs(10), process.wait_with_output())
        .await
        .expect("Shodan exits")
        .expect("Shodan output is available")
}

#[tokio::test]
async fn user_submits_prompt() {
    let workspace = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/features/fixtures/assets/workspace/project"
    );
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!("fixtures/llama/read_file/0001.response.txt"))
        .with_response(include_str!("fixtures/llama/read_file/0002.response.txt"))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    super::support::build_app_snapshot(home.path())
        .build_configuration(json!({
            "default_provider": "llama",
            "providers": {
                "llama": {
                    "address": address,
                    "default_model": "Qwen3.8-27B-UD-IQ4_XS",
                    "models": [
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
    let prompt = "Read greeting.txt using the read tool and show its exact contents.";
    let process = start_shodan(
        home.path(),
        &[
            "--working-directory",
            workspace,
            "--tools",
            "read",
            "--prompt",
            prompt,
        ],
    );
    let mut first_request = receive_request(&mut requests).await;
    crate::features::support::send_response(&mut first_request).await;
    let mut second_request = receive_request(&mut requests).await;
    let messages = second_request.body["input"]
        .as_array()
        .expect("messages are available");
    assert!(messages.iter().any(|message| {
        message["type"] == "function_call_output"
            && message["output"]
                .as_str()
                .is_some_and(|content| content.contains("Hello, Shodan!"))
    }));
    crate::features::support::send_response(&mut second_request).await;
    let output = collect_output(process).await;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "The exact contents are:\n\n```\nHello, Shodan!\n```\n\n(i.e. the single line `Hello, Shodan!` followed by a trailing newline.)\n"
    );
}

#[tokio::test]
async fn user_submits_prompt_with_state_directory_and_no_home() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/watch_model_thinking/0001.response.txt"
        ))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test directory can be created");
    build_app_snapshot(home.path())
        .build_llama(&address)
        .write()
        .expect("the application snapshot can be written");
    let process = Command::new(env!("CARGO_BIN_EXE_shdn"))
        .env_remove("HOME")
        .arg("--state")
        .arg(home.path().join(".shodan"))
        .args(["--prompt", "Hello"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .expect("Shodan starts");
    let mut request = receive_request(&mut requests).await;
    super::support::send_response(&mut request).await;
    let output = collect_output(process).await;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_ne!(output.stdout, [] as [u8; 0]);
}

#[tokio::test]
async fn user_submits_prompt_with_unavailable_mcp_server() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/watch_model_thinking/0001.response.txt"
        ))
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": address, "default_model": "model", "models": [{"name": "model"}]}},
        "mcp": {"missing": {"command": ["/nonexistent/mcp-server"]}}
    }))
        .write()
        .expect("the application snapshot can be written");
    let directory = home.path().join(".shodan/system-prompts");
    std::fs::create_dir_all(&directory).expect("prompt directory can be created");
    std::fs::write(
        directory.join("inspect.md"),
        "---\ndefault: true\ntools: [read]\nmcp_servers: [missing]\n---\nInspect\n",
    )
    .expect("prompt can be written");
    let process = start_shodan(home.path(), &["--prompt", "Hello"]);
    let output = collect_output(process).await;
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("missing"));
    assert_eq!(output.stdout, [] as [u8; 0]);
    assert!(requests.try_recv().is_err());
}

#[tokio::test]
async fn user_submits_prompt_while_mcp_server_connects() {
    let (address, mut requests) = RecordedProvider::build_llama()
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
    let gate = home.path().join("release");
    let server = super::support::MockedMcp::new(std::path::Path::new(
        super::support::BLENDER_TOOLS_TRANSCRIPT,
    ));
    let mut command = server.command();
    command.push(gate.display().to_string());
    super::support::configure_blender_server(home.path(), command);
    let process = start_shodan(
        home.path(),
        &[
            "--system-prompt",
            "blank",
            "--tools",
            "",
            "--mcp",
            "blender",
            "--prompt",
            "Hello",
        ],
    );
    let pid_path = gate.with_extension("pid");
    timeout(Duration::from_secs(5), async {
        while !pid_path.exists() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the MCP server starts");
    assert!(
        timeout(Duration::from_millis(100), requests.recv())
            .await
            .is_err()
    );
    std::fs::write(&gate, "ready").expect("connection can be released");
    let mut request = receive_request(&mut requests).await;
    assert!(
        request.body["tools"]
            .as_array()
            .expect("tools exist")
            .iter()
            .any(|tool| {
                tool["name"]
                    .as_str()
                    .is_some_and(|name| name.starts_with("blender_"))
            })
    );
    super::support::send_response(&mut request).await;
    let output = collect_output(process).await;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_ne!(output.stdout, [] as [u8; 0]);
}

#[tokio::test]
async fn user_selects_provider_and_model() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/watch_model_thinking/0001.response.txt"
        ))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(json!({
            "default_provider": "openai",
            "providers": {
                "openai": {
                    "default_model": "openai-model",
                    "models": [
                        {
                            "name": "openai-model",
                            "thinking_level": "high"
                        }
                    ]
                },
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
    let process = start_shodan(
        home.path(),
        &[
            "--provider",
            "llama",
            "--model",
            "Qwen3.8-27B-UD-IQ4_XS",
            "--prompt",
            "Say hello.",
        ],
    );
    let mut request = receive_request(&mut requests).await;
    assert_eq!(request.body["model"], "Qwen3.8-27B-UD-IQ4_XS");
    assert!(
        request.body["input"]
            .as_array()
            .expect("messages are available")
            .iter()
            .any(|message| message["role"] == "user" && message["content"] == "Say hello.")
    );
    crate::features::support::send_response(&mut request).await;
    let output = collect_output(process).await;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "Hello! How can I help you today?\n"
    );
}

#[tokio::test]
async fn user_sees_prompt_error() {
    let (address, _requests) = RecordedProvider::build_llama()
        .with_error_response(
            axum::http::StatusCode::BAD_REQUEST,
            include_str!("fixtures/openai/model-error.json"),
        )
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(json!({
            "default_provider": "llama",
            "providers": {
                "llama": {
                    "address": address,
                    "default_model": "model",
                    "models": [
                        {
                            "name": "model",
                            "thinking_level": "low"
                        }
                    ]
                }
            }
        }))
        .write()
        .expect("the application snapshot can be written");
    let process = start_shodan(home.path(), &["--prompt", "Say hello."]);
    let output = collect_output(process).await;
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("Bad Request"), "{error}");
}

#[tokio::test]
async fn user_combines_prompt_with_login() {
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(json!({
            "default_provider": "llama",
            "providers": {
                "llama": {
                    "address": "http://127.0.0.1:8080",
                    "default_model": "model",
                    "models": [
                        {
                            "name": "model",
                            "thinking_level": "low"
                        }
                    ]
                }
            }
        }))
        .write()
        .expect("the application snapshot can be written");
    let output = collect_output(start_shodan(
        home.path(),
        &["login", "openai", "--prompt", "hello"],
    ))
    .await;
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(
        error.contains("login") && error.contains("--prompt"),
        "{error}"
    );
}

#[tokio::test]
async fn user_records_prompt() {
    let (address, _requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/watch_model_thinking/0001.response.txt"
        ))
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(json!({
            "default_provider": "llama",
            "providers": {
                "llama": {
                    "address": address,
                    "default_model": "Qwen3.8-27B-UD-IQ4_XS",
                    "models": [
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
    let process = start_recorded_prompt(home.path());
    let output = collect_output(process).await;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "Hello! How can I help you today?\n"
    );
    let directory =
        super::responses_recording::get_session_recording_directory(home.path(), home.path())
            .join("llama/v1-responses");
    assert!(directory.join("0001.request.json").exists());
    assert!(directory.join("0001.response.txt").exists());
}

#[tokio::test]
async fn user_sees_recording_error() {
    let (address, _requests) = RecordedProvider::build_llama().start().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(json!({
            "default_provider": "llama",
            "providers": {
                "llama": {
                    "address": address,
                    "default_model": "Qwen3.8-27B-UD-IQ4_XS",
                    "models": [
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
    std::fs::write(home.path().join(".shodan/recordings"), "file")
        .expect("the recording path can be occupied");
    let process = start_recorded_prompt(home.path());
    let output = collect_output(process).await;
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("recording"), "{error}");
    assert!(error.contains("recordings"), "{error}");
}
