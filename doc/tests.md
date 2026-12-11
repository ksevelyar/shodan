# Feature tests

## Replay provider interactions

Provider responses used by tests must be recorded from real providers. Shodan saves requests and responses with `--record` under `~/.shodan/recordings/<session-id>/<provider>/<api>/` in request order. Keep the matching responses for an interaction together under `tests/features/fixtures/<interaction>/<provider>/<api>/`.

Build a recorded provider for the provider used by the test. Declare model responses explicitly, in request order:

```rust
let (address, mut provider) = RecordedProvider::build_openai()
    .with_response(include_str!("fixtures/read_source_file/openai/v1-responses/0001.response.txt"))
    .with_response(include_str!("fixtures/read_source_file/openai/v1-responses/0002.response.txt"))
    .start()
    .await;
```

Use `build_llama()`, `build_openai()`, or `build_openrouter()` to match the provider configured in the application. The llama and OpenRouter mocks provide model metadata; the OpenAI mock handles authentication. By default, the mock sends each model response when its request arrives. Capture requests when the scenario needs to inspect them:

```rust
let request = receive_request(&mut provider).await;
assert_eq!(request.body["model"], "gpt-6.1-terra");
```

Receiving a request does not pause its response. An unexpected model request fails the test. Stop the application before dropping the provider, and retain the provider even when the test does not inspect requests.

When a scenario depends on the application being in the middle of a request, start the provider paused. The test releases each response explicitly:

```rust
let (address, mut provider) = RecordedProvider::build_llama()
    .with_response(include_str!("fixtures/llama/chat/inkling-hello-low.txt"))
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

Complete responses, partial responses, and HTTP errors share one request-order sequence. Configure an HTTP error with its status and recorded body:

```rust
.with_error_response(
    StatusCode::BAD_REQUEST,
    include_str!("fixtures/openai/model-error.json"),
)
```

Keep user actions and assertions visible in the test. Put reusable test mechanics in support code rather than hiding a scenario's steps in a helper.

## Replay MCP interactions

With `--record`, Shodan saves each MCP connection as a JSONL transcript under the session's `mcp/<server>/` directory. Each line contains a direction and a complete protocol message. Keep the transcript and any provider responses from the same interaction in the same fixture directory.

```rust
let transcript = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
    .join("tests/features/fixtures/akira_blockout/mcp/blender/character_blockout.jsonl");
let server = MockedMcp::new(&transcript);
configure_blender_server(home.path(), server.command());
```

`MockedMcp` launches a fresh replay for each connection. It compares client messages in transcript order, maps request identifiers to the current connection, returns recorded server messages, and rejects unexpected messages or a connection that ends before the transcript is complete. Tests that only initialize and discover tools use a real transcript of such a connection, such as `BLENDER_TOOLS_TRANSCRIPT`; they do not truncate a longer replay. MCP child-process errors are not directly returned to the test, so tests must assert the expected connection, tool results, and application behavior.
