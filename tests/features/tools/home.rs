use std::{path::Path, process::Stdio};

use crate::features::support::{
    RecordedProvider, build_app_snapshot, build_test_app, read_tool_history, receive_request,
    send_scenario_response,
};

async fn run_recorded_tool(
    home: &Path,
    scenario: &str,
    tool: &str,
    prompt: &str,
) -> (serde_json::Value, String) {
    let (address, mut requests) = RecordedProvider::new().start().await;
    build_app_snapshot(home)
        .build_llama(&address)
        .write()
        .expect("the application snapshot can be written");
    let process = tokio::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
        .env("HOME", home)
        .args(["--provider", "llama", "--tools", tool, "--prompt", prompt])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("Shodan starts");
    let request = receive_request(&mut requests).await;
    send_scenario_response(&request, scenario, 1).await;
    let request = receive_request(&mut requests).await;
    let messages = request.body["messages"]
        .as_array()
        .expect("the conversation contains messages");
    let call = messages
        .iter()
        .filter_map(|message| message["tool_calls"].as_array())
        .flatten()
        .find(|call| call["function"]["name"] == tool)
        .expect("the model called the requested tool");
    let arguments = serde_json::from_str(
        call["function"]["arguments"]
            .as_str()
            .expect("the arguments are text"),
    )
    .expect("the arguments are JSON");
    let output = messages
        .iter()
        .find(|message| message["role"] == "tool" && message["tool_call_id"] == call["id"])
        .expect("the conversation contains the tool result")["content"]
        .as_str()
        .expect("the tool result is text")
        .to_owned();
    send_scenario_response(&request, scenario, 2).await;
    let result = process.wait_with_output().await.expect("Shodan exits");
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    (arguments, output)
}

fn prepare_home() -> tempfile::TempDir {
    let home = tempfile::tempdir().expect("the home directory can be created");
    let directory = home.path().join("shodan-feature");
    std::fs::create_dir(&directory).expect("the directory can be created");
    std::fs::write(directory.join("notes.txt"), "original marker\n")
        .expect("the file can be created");
    home
}

#[tokio::test]
async fn user_lists_current_directory() {
    let home = tempfile::tempdir().expect("the home directory can be created");
    let (address, mut requests) = RecordedProvider::new().start().await;
    build_app_snapshot(home.path())
        .build_llama(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--tools", "ls"])
        .with_terminal_size(120, 60)
        .run();
    application.send_message("Use the ls tool exactly once with empty arguments {} to list the current directory. Then report the result.");
    let request = receive_request(&mut requests).await;
    let schema = request.body["tools"]
        .as_array()
        .expect("the request contains tools")
        .iter()
        .find(|description| description["function"]["name"] == "ls")
        .expect("the request describes ls");
    assert!(
        !schema["function"]["parameters"]["required"]
            .as_array()
            .is_some_and(|required| required.iter().any(|field| field == "path"))
    );
    send_scenario_response(&request, "user_lists_current_directory", 1).await;
    let request = receive_request(&mut requests).await;
    let messages = request.body["messages"]
        .as_array()
        .expect("the conversation contains messages");
    let call = messages
        .iter()
        .filter_map(|message| message["tool_calls"].as_array())
        .flatten()
        .find(|call| call["function"]["name"] == "ls")
        .expect("the model called ls");
    assert_eq!(call["function"]["arguments"], "{}");
    application
        .wait_for_screen(|screen| {
            let history = read_tool_history(screen);
            history.lines().any(|line| line.trim() == "ls") && history.contains("Cargo.toml")
        })
        .await;
    send_scenario_response(&request, "user_lists_current_directory", 2).await;
}

#[tokio::test]
async fn user_lists_home_directory() {
    let home = prepare_home();
    let (arguments, output) = run_recorded_tool(
        home.path(),
        "user_lists_home_directory",
        "ls",
        "Use ls exactly once with path \"~\" to list my home directory. Report the result.",
    )
    .await;
    assert_eq!(arguments["path"], "~");
    assert!(output.lines().any(|entry| entry == "shodan-feature/"));
}

#[tokio::test]
async fn user_reads_file_in_home_directory() {
    let home = prepare_home();
    let (arguments, output) =
        run_recorded_tool(home.path(), "user_reads_file_in_home_directory", "read", "Use read exactly once to read the file \"~/shodan-feature/notes.txt\". Report its contents.").await;
    assert_eq!(arguments["path"], "~/shodan-feature/notes.txt");
    assert!(output.contains("original marker"), "{output}");
}

#[tokio::test]
async fn user_finds_files_in_home_directory() {
    let home = prepare_home();
    let (arguments, output) =
        run_recorded_tool(home.path(), "user_finds_files_in_home_directory", "find", "Use find exactly once with path \"~/shodan-feature\" and pattern \"*.txt\". Report the result.").await;
    assert_eq!(arguments["path"], "~/shodan-feature");
    assert!(output.contains("notes.txt"), "{output}");
}

#[tokio::test]
async fn user_searches_in_home_directory() {
    let home = prepare_home();
    let (arguments, output) =
        run_recorded_tool(home.path(), "user_searches_in_home_directory", "grep", "Use grep exactly once with path \"~/shodan-feature/notes.txt\" and pattern \"marker\". Report the result.").await;
    assert_eq!(arguments["path"], "~/shodan-feature/notes.txt");
    assert!(output.contains("original marker"), "{output}");
}

#[tokio::test]
async fn user_edits_file_in_home_directory() {
    let home = prepare_home();
    let (arguments, output) =
        run_recorded_tool(home.path(), "user_edits_file_in_home_directory", "edit", "Use edit exactly once on \"~/shodan-feature/notes.txt\" to replace \"original marker\" with \"updated marker\". Report the result.").await;
    assert_eq!(arguments["path"], "~/shodan-feature/notes.txt");
    assert!(output.contains("Successfully edited"), "{output}");
    assert_eq!(
        std::fs::read_to_string(home.path().join("shodan-feature/notes.txt"))
            .expect("the file can be read"),
        "updated marker\n"
    );
}

#[tokio::test]
async fn user_writes_file_in_home_directory() {
    let home = prepare_home();
    let (arguments, output) =
        run_recorded_tool(home.path(), "user_writes_file_in_home_directory", "write", "Use write exactly once to write \"hello home\" to \"~/shodan-feature/written.txt\". Report the result.").await;
    assert_eq!(arguments["path"], "~/shodan-feature/written.txt");
    assert!(output.contains("Successfully wrote"), "{output}");
    assert_eq!(
        std::fs::read_to_string(home.path().join("shodan-feature/written.txt"))
            .expect("the file can be read"),
        "hello home"
    );
}
