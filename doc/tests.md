# Tests

## Shared helpers
Keep user actions and assertions visible in the test. Put reusable test mechanics in support code rather than hiding a scenario's steps in a helper. Access shared helpers through `tests/features/support.rs`.

For interactive scenarios using the test terminal, use `build_app_snapshot` to prepare configuration and files in a temporary home, then start the application with `build_test_app`:

```rust
let (address, _provider) = RecordedProvider::build_llama()
    .with_response(include_str!("fixtures/watch_model_thinking/llama/v1-responses/0001.response.txt"))
    .start()
    .await;

let home = tempfile::tempdir().expect("the test home can be created");
build_app_snapshot(home.path())
    .build_llama(&address)
    .write()
    .expect("the application snapshot can be written");

let mut application = build_test_app(home.path())
    .with_arguments(&["--tools", "read"])
    .run();

application
    .wait_for_screen(|screen| read_bottom_line(screen).contains("llama"))
    .await;
application.send_message("Hello");
```

`build_test_app` launches the application in a pseudo-terminal and passes the test home's `.shodan` directory as `--state`. Use `with_arguments`, `with_system_prompt`, or `with_terminal_size` to configure the run. Use `with_working_directory` or `with_environment` to configure the child process without changing the test process. Pass `None` to `with_environment` to remove an inherited variable. The returned application provides input operations such as `send_message` and `press_key`, and screen operations such as `wait_for_screen`. For scenarios that interact with an external editor or legacy terminal input, use `send_terminal_input` and `wait_for_terminal_output` for raw terminal bytes. Keep the application alive while the scenario interacts with it; dropping it stops the child process. The child has its own Tokio clock, so advancing time in the test does not advance time in the application. For scenarios controlling provider retry delays, response-stall deadlines, or response duration, start with `with_simulated_time()` and call `application.advance_time(duration).await`. The test's own timeouts remain on the real clock. Wait for the relevant screen or provider request before advancing again; advancing the clock does not wait for application events to be processed.

Some scenarios launch the compiled binary to exercise process behavior, such as command-line output and exit status:

```rust
let output = std::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
    .arg("--help")
    .output()
    .expect("Shodan starts");
assert!(output.status.success());
assert!(String::from_utf8_lossy(&output.stdout).contains("Usage: shdn"));
```

Scenarios that interact with a running process can use `tokio::process::Command` to send requests and collect its output asynchronously.

## Replay provider interactions
Provider responses used by tests must be recorded from real providers.

Build a recorded provider matching the provider used by the test. Declare model responses explicitly, in request order:

```rust
let (address, mut provider) = RecordedProvider::build_openai()
    .with_response(include_str!("fixtures/openai/read_source_file/0001.response.txt"))
    .with_response(include_str!("fixtures/openai/read_source_file/0002.response.txt"))
    .start()
    .await;
```

Use `build_llama()`, `build_openai()`, or `build_openrouter()` to match the provider configured in the application. The llama and OpenRouter mocks provide model metadata. The OpenAI mock handles authentication. By default, the mock sends each model response when its request arrives. Capture requests when the scenario needs to inspect them:

```rust
let request = receive_request(&mut provider).await;
assert_eq!(request.body["model"], "gpt-6.1-terra");
```

Receiving a request does not pause its response. An unexpected model request fails the test. Keep the provider alive until the application stops, even when the test does not inspect requests.

When a scenario depends on a request being in progress, start the provider paused. The test releases each response explicitly:

```rust
let (address, mut provider) = RecordedProvider::build_llama()
    .with_response(include_str!("fixtures/llama/watch_model_thinking/0001.response.txt"))
    .start_paused()
    .await;

application.send_message("Hello");
let mut request = receive_request(&mut provider).await;
application.press_control_key(' ');
send_response(&mut request).await;
```

To control delivery within one response, configure ranges of its recording. Each call to `send_response` releases the next range:

```rust
let response = include_str!("fixtures/openai/chat.txt");
let end = response
    .find("event: response.output_text.done")
    .expect("the response has streamed text");
let (address, mut provider) = RecordedProvider::build_openai()
    .with_partial_response(response, [0..end, end..response.len()])
    .start_paused()
    .await;

application.send_message("Hello");
let mut request = receive_request(&mut provider).await;
send_response(&mut request).await;
application
    .wait_for_screen(|screen| read_history(screen).contains("Hello, world!"))
    .await;
send_response(&mut request).await;
```

Ranges are ordered, contiguous byte ranges beginning at the start of the recording. They may stop before its end when the scenario aborts, closes, or interrupts the response. A response whose ranges stop before the recording ends remains open after the ranges are sent.

For streamed events that do not produce a visible screen change, tests can use `--record` and `application.wait_recording` to coordinate delivery. First release and wait for the complete event to be recorded. Then release a later fragment and wait for it to be recorded before advancing simulated time. With the current sequential recording and SSE parsing, Shodan handles the complete event before reading the later fragment. Waiting for the event's own bytes alone does not establish that it was handled, because bytes are recorded before parsing.

Complete responses, partial responses, and HTTP errors share one request-order sequence. Configure an HTTP error with its status and recorded body:

```rust
.with_error_response(
    StatusCode::BAD_REQUEST,
    include_str!("fixtures/openai/model-error.json"),
)
```

## Replay MCP interactions

```rust
let transcript = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
    .join("tests/features/fixtures/openai/akira_blockout/mcp-blender.jsonl");
let server = MockedMcp::new(&transcript);
configure_blender_server(home.path(), server.command());
```

`MockedMcp` launches a fresh replay for each connection. It compares client messages in transcript order, maps request identifiers to the current connection, returns recorded server messages, and rejects unexpected messages or a connection that ends before the transcript is complete. Tests that only initialize and discover tools use a real transcript of such a connection, such as `BLENDER_TOOLS_TRANSCRIPT`. They do not truncate a longer replay. MCP child-process errors are not directly returned to the test, so tests must assert the expected connection, tool results, and application behavior.
