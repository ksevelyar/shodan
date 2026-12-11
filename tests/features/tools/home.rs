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
            "../fixtures/list_current_directory/llama/v1-chat-completions/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/list_current_directory/llama/v1-chat-completions/0002.response.txt"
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
        .find(|description| description["function"]["name"] == "ls")
        .expect("the request describes ls");
    assert!(
        !schema["function"]["parameters"]["required"]
            .as_array()
            .is_some_and(|required| required.iter().any(|field| field == "path"))
    );
    crate::features::support::send_response(&mut request).await;
    let mut request = receive_request(&mut requests).await;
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
    crate::features::support::send_response(&mut request).await;
}

#[tokio::test]
async fn user_lists_home_directory() {
    let home = prepare_home();
    let (arguments, output) = run_recorded_tool(
        home.path(),
        [
            include_str!(
                "../fixtures/list_home_directory/llama/v1-chat-completions/0001.response.txt"
            ),
            include_str!(
                "../fixtures/list_home_directory/llama/v1-chat-completions/0002.response.txt"
            ),
        ],
        "ls",
        "Use ls exactly once with path \"~\" to list my home directory. Report the result.",
    )
    .await;
    assert_eq!(arguments["path"], "~");
    assert!(output.lines().any(|entry| entry == "shodan-feature/"));
}

fn capture_terminal_output(
    mut reader: Box<dyn std::io::Read + Send>,
) -> tokio::sync::mpsc::UnboundedReceiver<Vec<u8>> {
    let (sender, receiver) = tokio::sync::mpsc::unbounded_channel();
    std::thread::spawn(move || {
        let mut buffer = [0; 4096];
        while let Ok(size) = reader.read(&mut buffer) {
            if size == 0 || sender.send(buffer[..size].to_vec()).is_err() {
                break;
            }
        }
    });
    receiver
}

async fn wait_for_terminal_text(
    receiver: &mut tokio::sync::mpsc::UnboundedReceiver<Vec<u8>>,
    output: &mut Vec<u8>,
    expected: &str,
) {
    let escapes =
        regex::Regex::new(r"\x1b\[[0-?]*[ -/]*[@-~]").expect("terminal escapes are valid");
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let text = String::from_utf8_lossy(output);
            if escapes.replace_all(&text, "").contains(expected) {
                break;
            }
            output.extend(receiver.recv().await.expect("terminal remains open"));
        }
    })
    .await
    .expect("the expected terminal text is visible");
}

#[tokio::test]
async fn user_reads_file_in_home_directory() {
    use std::io::Write;

    let home = prepare_home();
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "../fixtures/read_file_in_home_directory/llama/v1-chat-completions/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/read_file_in_home_directory/llama/v1-chat-completions/0002.response.txt"
        ))
        .start_paused()
        .await;
    build_app_snapshot(home.path())
        .build_llama(&address)
        .write()
        .expect("the application snapshot can be written");
    let terminal = portable_pty::native_pty_system()
        .openpty(portable_pty::PtySize {
            rows: 24,
            cols: 120,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("the terminal opens");
    let mut command = portable_pty::CommandBuilder::new(env!("CARGO_BIN_EXE_shdn"));
    command.env("HOME", home.path());
    command.env("TERM", "xterm-256color");
    command.args(["--tools", "read"]);
    let mut process = terminal
        .slave
        .spawn_command(command)
        .expect("Shodan starts");
    let reader = terminal
        .master
        .try_clone_reader()
        .expect("terminal output is readable");
    let mut writer = terminal
        .master
        .take_writer()
        .expect("terminal input is writable");
    let mut receiver = capture_terminal_output(reader);
    let mut output = Vec::new();
    wait_for_terminal_text(
        &mut receiver,
        &mut output,
        "llama Inkling-2-Mini-UD-IQ3_XXS",
    )
    .await;
    writer
        .write_all(b"Use read exactly once to read the file \"~/shodan-feature/notes.txt\". Report its contents.\r")
        .expect("the user sends a message");
    writer.flush().expect("the terminal input is sent");
    let mut request = receive_request(&mut requests).await;
    crate::features::support::send_response(&mut request).await;
    let request = receive_request(&mut requests).await;
    let messages = request.body["messages"]
        .as_array()
        .expect("the conversation contains messages");
    let call = messages
        .iter()
        .filter_map(|message| message["tool_calls"].as_array())
        .flatten()
        .find(|call| call["function"]["name"] == "read")
        .expect("the model calls read");
    let arguments: serde_json::Value = serde_json::from_str(
        call["function"]["arguments"]
            .as_str()
            .expect("arguments are text"),
    )
    .expect("arguments are JSON");
    assert_eq!(arguments["path"], "~/shodan-feature/notes.txt");
    let result = messages
        .iter()
        .find(|message| message["role"] == "tool" && message["tool_call_id"] == call["id"])
        .expect("the model receives the file contents");
    assert!(
        result["content"]
            .as_str()
            .expect("the result is text")
            .contains("original marker")
    );
    wait_for_terminal_text(
        &mut receiver,
        &mut output,
        "read ~/shodan-feature/notes.txt",
    )
    .await;
    assert!(
        !output
            .windows(b"original marker".len())
            .any(|window| window == b"original marker")
    );
    writer.write_all(&[3]).expect("the user exits");
    writer.flush().expect("the terminal input is sent");
    assert!(process.wait().expect("Shodan exits").success());
}

#[tokio::test]
async fn user_finds_files_in_home_directory() {
    use std::io::Write;

    let home = tempfile::tempdir().expect("the home directory can be created");
    let directory = home.path().join("shodan-feature");
    std::fs::create_dir(&directory).expect("the directory can be created");
    std::fs::write(directory.join("notes.txt"), "").expect("the file can be created");
    let (address, mut provider) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "../fixtures/find_files_in_home_directory/llama/v1-chat-completions/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/find_files_in_home_directory/llama/v1-chat-completions/0002.response.txt"
        ))
        .start()
        .await;
    build_app_snapshot(home.path())
        .build_llama(&address)
        .write()
        .expect("the application snapshot can be written");
    let terminal = portable_pty::native_pty_system()
        .openpty(portable_pty::PtySize {
            rows: 24,
            cols: 120,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("the terminal opens");
    let mut command = portable_pty::CommandBuilder::new(env!("CARGO_BIN_EXE_shdn"));
    command.env("HOME", home.path());
    command.env("TERM", "xterm-256color");
    command.args(["--tools", "find"]);
    let mut process = terminal
        .slave
        .spawn_command(command)
        .expect("Shodan starts");
    let reader = terminal
        .master
        .try_clone_reader()
        .expect("terminal output is readable");
    let mut writer = terminal
        .master
        .take_writer()
        .expect("terminal input is writable");
    let mut receiver = capture_terminal_output(reader);
    let mut terminal_output = Vec::new();
    wait_for_terminal_text(
        &mut receiver,
        &mut terminal_output,
        "llama Inkling-2-Mini-UD-IQ3_XXS",
    )
    .await;
    writer
        .write_all(b"Find *.txt in ~/shodan-feature.\r")
        .expect("the user sends a message");
    writer.flush().expect("the terminal input is sent");
    receive_request(&mut provider).await;
    let request = receive_request(&mut provider).await;
    let messages = request.body["messages"]
        .as_array()
        .expect("the conversation contains messages");
    let call = messages
        .iter()
        .filter_map(|message| message["tool_calls"].as_array())
        .flatten()
        .find(|call| call["function"]["name"] == "find")
        .expect("the model calls find");
    let arguments: serde_json::Value = serde_json::from_str(
        call["function"]["arguments"]
            .as_str()
            .expect("the arguments are text"),
    )
    .expect("the arguments are JSON");
    assert_eq!(arguments["path"], "~/shodan-feature");
    let result = messages
        .iter()
        .find(|message| message["role"] == "tool" && message["tool_call_id"] == call["id"])
        .expect("the model receives the results");
    assert!(
        result["content"]
            .as_str()
            .expect("the result is text")
            .contains("notes.txt")
    );
    wait_for_terminal_text(&mut receiver, &mut terminal_output, "notes.txt").await;
    writer.write_all(&[3]).expect("the user exits");
    writer.flush().expect("the terminal input is sent");
    assert!(process.wait().expect("Shodan exits").success());
}

#[tokio::test]
async fn user_searches_in_home_directory() {
    let home = prepare_home();
    let (arguments, output) =
        run_recorded_tool(home.path(), [include_str!("../fixtures/search_in_home_directory/llama/v1-chat-completions/0001.response.txt"), include_str!("../fixtures/search_in_home_directory/llama/v1-chat-completions/0002.response.txt")], "grep", "Use grep exactly once with path \"~/shodan-feature/notes.txt\" and pattern \"marker\". Report the result.").await;
    assert_eq!(arguments["path"], "~/shodan-feature/notes.txt");
    assert!(output.contains("original marker"), "{output}");
}

#[tokio::test]
async fn user_edits_file_in_home_directory() {
    let home = prepare_home();
    let (arguments, output) =
        run_recorded_tool(home.path(), [include_str!("../fixtures/edit_file_in_home_directory/llama/v1-chat-completions/0001.response.txt"), include_str!("../fixtures/edit_file_in_home_directory/llama/v1-chat-completions/0002.response.txt")], "edit", "Use edit exactly once on \"~/shodan-feature/notes.txt\" to replace \"original marker\" with \"updated marker\". Report the result.").await;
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
        run_recorded_tool(home.path(), [include_str!("../fixtures/write_file_in_home_directory/llama/v1-chat-completions/0001.response.txt"), include_str!("../fixtures/write_file_in_home_directory/llama/v1-chat-completions/0002.response.txt")], "write", "Use write exactly once to write \"hello home\" to \"~/shodan-feature/written.txt\". Report the result.").await;
    assert_eq!(arguments["path"], "~/shodan-feature/written.txt");
    assert!(output.contains("Successfully wrote"), "{output}");
    assert_eq!(
        std::fs::read_to_string(home.path().join("shodan-feature/written.txt"))
            .expect("the file can be read"),
        "hello home"
    );
}
