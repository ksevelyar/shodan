# Feature tests

Each feature test corresponds to a user scenario in `doc/features`. See `doc/contributing.md` for the project rules.

## Replay provider interactions

Provider responses used by tests must be recorded from real providers. Shodan saves requests and responses with `--record` under `~/.shodan/recordings/<session-id>/<provider>/<api>/` in request order. Keep the matching responses for an interaction together under `tests/features/fixtures/<interaction>/<provider>/<api>/`.

Start a `RecordedProvider` for the appropriate API. Use `start()` for llama chat completions and `start_openai()` for OpenAI responses. Tests can inspect a request before releasing a recorded response:

```rust
let (address, mut requests) = RecordedProvider::new().start_openai().await;
let request = receive_request(&mut requests).await;
send_response_bytes(&request, include_str!("fixtures/example/openai/v1-responses/0001.response.txt")).await;
```

For automatic streaming, chain `mock_stream(model, path)` before starting the provider. Multiple streams for the same model are sent in the order they are configured. Manual responses are useful when a test needs to inspect requests or control response timing between events.

## Replay MCP interactions

With `--record`, Shodan saves each MCP connection as a JSONL transcript under the session's `mcp/<server>/` directory. Each line contains a direction and a complete protocol message. Keep the transcript and any provider responses from the same interaction in the same fixture directory.

```rust
let transcript = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
    .join("tests/features/fixtures/akira_blockout/mcp/blender/character_blockout.jsonl");
let server = MockedMcp::new(&transcript);
configure_blender_server(home.path(), server.command());
```

`MockedMcp` launches a fresh replay for each connection. It compares client messages in transcript order, maps request identifiers to the current connection, returns recorded server messages, and rejects unexpected messages or a connection that ends before the transcript is complete. Tests that only initialize and discover tools use a real transcript of such a connection, such as `BLENDER_TOOLS_TRANSCRIPT`; they do not truncate a longer replay. MCP child-process errors are not directly returned to the test, so tests must assert the expected connection, tool results, and application behavior.

Use matching provider responses and MCP transcripts from the same recorded interaction. Do not edit recordings, except for explicitly approved fixture-path substitutions needed to relocate test inputs. When replaying a recording with built-in file tools, make the referenced input files available in the test's working directory.
