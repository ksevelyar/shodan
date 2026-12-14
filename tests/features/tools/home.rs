use std::{path::Path, process::Stdio};

use crate::features::support::{
    RecordedProvider, build_app_snapshot, build_test_app, read_tool_history, receive_request,
};

async fn run_recorded_tool(
    home: &Path,
    responses: [&str; 2],
    tool: &str,
    prompt: &str,
) -> (serde_json::Value, String) {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(responses[0])
        .with_response(responses[1])
        .start()
        .await;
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
    let _request = receive_request(&mut requests).await;
    let request = receive_request(&mut requests).await;
    let messages = request.body["input"]
        .as_array()
        .expect("the conversation contains messages");
    let call = messages
        .iter()
        .filter(|message| message["type"] == "function_call")
        .find(|call| call["name"] == tool)
        .expect("the model called the requested tool");
    let arguments =
        serde_json::from_str(call["arguments"].as_str().expect("the arguments are text"))
            .expect("the arguments are JSON");
    let output = messages
        .iter()
        .find(|message| {
            message["type"] == "function_call_output" && message["call_id"] == call["call_id"]
        })
        .expect("the conversation contains the tool result")["output"]
        .as_str()
        .expect("the tool result is text")
        .to_owned();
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
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "../fixtures/llama/list_current_directory/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/llama/list_current_directory/0002.response.txt"
        ))
        .start_paused()
        .await;
    build_app_snapshot(home.path())
        .build_llama(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--tools", "ls"])
        .with_terminal_size(120, 60)
        .run();
    application.send_message("Use the ls tool exactly once with empty arguments {} to list the current directory. Then report the result.");
    let mut request = receive_request(&mut requests).await;
    let schema = request.body["tools"]
        .as_array()
        .expect("the request contains tools")
        .iter()
        .find(|description| description["name"] == "ls")
        .expect("the request describes ls");
    assert!(
        !schema["parameters"]["required"]
            .as_array()
            .is_some_and(|required| required.iter().any(|field| field == "path"))
    );
    crate::features::support::send_response(&mut request).await;
    let mut request = receive_request(&mut requests).await;
    let messages = request.body["input"]
        .as_array()
        .expect("the conversation contains messages");
    let call = messages
        .iter()
        .filter(|message| message["type"] == "function_call")
        .find(|call| call["name"] == "ls")
        .expect("the model called ls");
    assert_eq!(call["arguments"], "{}");
    application
        .wait_for_screen(|screen| {
            let history = read_tool_history(screen);
            history.lines().any(|line| line.trim() == "ls") && history.contains("Cargo.toml")
        })
        .await;
    crate::features::support::send_response(&mut request).await;
}

#[tokio::test]
async fn user_lists_home_directory() {
    let home = prepare_home();
    let (arguments, output) = run_recorded_tool(
        home.path(),
        [
            include_str!("../fixtures/llama/list_home_directory/0001.response.txt"),
            include_str!("../fixtures/llama/list_home_directory/0002.response.txt"),
        ],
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
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "../fixtures/llama/read_file_in_home_directory/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/llama/read_file_in_home_directory/0002.response.txt"
        ))
        .start_paused()
        .await;
    build_app_snapshot(home.path())
        .build_llama(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_environment("HOME", Some(home.path().as_os_str()))
        .with_arguments(&["--tools", "read"])
        .run();
    application.send_message("Use read exactly once to read the file \"~/shodan-feature/notes.txt\". Report its contents.");
    let mut request = receive_request(&mut requests).await;
    crate::features::support::send_response(&mut request).await;
    let request = receive_request(&mut requests).await;
    let messages = request.body["input"]
        .as_array()
        .expect("the conversation contains messages");
    let call = messages
        .iter()
        .filter(|message| message["type"] == "function_call")
        .find(|call| call["name"] == "read")
        .expect("the model calls read");
    let arguments: serde_json::Value =
        serde_json::from_str(call["arguments"].as_str().expect("arguments are text"))
            .expect("arguments are JSON");
    assert_eq!(arguments["path"], "~/shodan-feature/notes.txt");
    let result = messages
        .iter()
        .find(|message| {
            message["type"] == "function_call_output" && message["call_id"] == call["call_id"]
        })
        .expect("the model receives the file contents");
    assert!(
        result["output"]
            .as_str()
            .expect("the result is text")
            .contains("original marker")
    );
    let screen = application
        .wait_for_screen(|screen| {
            read_tool_history(screen).contains("read ~/shodan-feature/notes.txt")
        })
        .await;
    assert!(!crate::features::support::read_screen(&screen).contains("original marker"));
}

#[tokio::test]
async fn user_finds_files_in_home_directory() {
    let home = tempfile::tempdir().expect("the home directory can be created");
    let directory = home.path().join("shodan-feature");
    std::fs::create_dir(&directory).expect("the directory can be created");
    std::fs::write(directory.join("notes.txt"), "").expect("the file can be created");
    let (address, mut provider) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "../fixtures/llama/find_files_in_home_directory/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/llama/find_files_in_home_directory/0002.response.txt"
        ))
        .start()
        .await;
    build_app_snapshot(home.path())
        .build_llama(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_environment("HOME", Some(home.path().as_os_str()))
        .with_arguments(&["--tools", "find"])
        .run();
    application.send_message("Find *.txt in ~/shodan-feature.");
    receive_request(&mut provider).await;
    let request = receive_request(&mut provider).await;
    let messages = request.body["input"]
        .as_array()
        .expect("the conversation contains messages");
    let call = messages
        .iter()
        .filter(|message| message["type"] == "function_call")
        .find(|call| call["name"] == "find")
        .expect("the model calls find");
    let arguments: serde_json::Value =
        serde_json::from_str(call["arguments"].as_str().expect("the arguments are text"))
            .expect("the arguments are JSON");
    assert_eq!(arguments["path"], "~/shodan-feature");
    let result = messages
        .iter()
        .find(|message| {
            message["type"] == "function_call_output" && message["call_id"] == call["call_id"]
        })
        .expect("the model receives the results");
    assert!(
        result["output"]
            .as_str()
            .expect("the result is text")
            .contains("notes.txt")
    );
    application
        .wait_for_screen(|screen| read_tool_history(screen).contains("notes.txt"))
        .await;
}

#[tokio::test]
async fn user_searches_in_home_directory() {
    let home = prepare_home();
    let (arguments, output) =
        run_recorded_tool(home.path(), [include_str!("../fixtures/llama/search_in_home_directory/0001.response.txt"), include_str!("../fixtures/llama/search_in_home_directory/0002.response.txt")], "grep", "Use grep exactly once with path \"~/shodan-feature/notes.txt\" and pattern \"marker\". Report the result.").await;
    assert_eq!(arguments["path"], "~/shodan-feature/notes.txt");
    assert!(output.contains("original marker"), "{output}");
}

#[tokio::test]
async fn user_edits_file_in_home_directory() {
    let home = prepare_home();
    let (arguments, output) =
        run_recorded_tool(home.path(), [include_str!("../fixtures/llama/edit_file_in_home_directory/0001.response.txt"), include_str!("../fixtures/llama/edit_file_in_home_directory/0002.response.txt")], "edit", "Use edit exactly once on \"~/shodan-feature/notes.txt\" to replace \"original marker\" with \"updated marker\". Report the result.").await;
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
        run_recorded_tool(home.path(), [include_str!("../fixtures/llama/write_file_in_home_directory/0001.response.txt"), include_str!("../fixtures/llama/write_file_in_home_directory/0002.response.txt")], "write", "Use write exactly once to write \"hello home\" to \"~/shodan-feature/written.txt\". Report the result.").await;
    assert_eq!(arguments["path"], "~/shodan-feature/written.txt");
    assert!(output.contains("Successfully wrote"), "{output}");
    assert_eq!(
        std::fs::read_to_string(home.path().join("shodan-feature/written.txt"))
            .expect("the file can be read"),
        "hello home"
    );
}
