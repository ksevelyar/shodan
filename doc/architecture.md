# Architecture

## Module boundaries
`main.rs` is a tiny wrapper. Application logic belongs in modules.

Each first-level module groups a cohesive area of responsibility and provides a clear interface to other first-level modules. A module may implement behavior itself or delegate to nested modules.

First-level modules communicate through each other's interfaces rather than depending on internal modules. These interfaces are module facades.

First level modules should make their flow flat, semantic and visible, tell a story.

## First-level modules
### `application.rs`
* Dispatch help, version, or application startup from command-line input.
* Assemble application state.
* Coordinate MCP server connections.
* Run interactive chat, single-prompt execution, or OpenAI login.
* Interpret actions and application events.
* Define background events and drive interactive and single-prompt event loops.

### `chats.rs`
* Submit and abort responses.
* Apply chat events.
* Sequence tool calls.

### `interface.rs`
* Manage and restore the terminal.
* Render the top panel, conversation, input, bottom panel, help screen, and provider login view.
* Interpret input and selection according to the current view.
* Copy text to the clipboard.

### `mcp.rs`
* Connect MCP servers.
* Discover and validate tools.
* Route MCP tool calls to their servers.
* Record MCP requests, responses, and notifications.

### `providers.rs`
Given a conversation and a provider selection, request a response and emit provider-independent events.

Each provider is an adapter behind that boundary. It translates the common input into its provider’s requests and translates the provider’s responses into common events.

The providers module owns provider login operations, including their input and cancellation.

### `sessions.rs`
* Store and restore conversations, including messages, tool results, and errors.
* Track the selected provider, model, system prompt, and tools.
* Track token usage, response time, and cost.

### `settings.rs`
* Parse and validate command-line arguments.
* Resolve the state directory and initial provider and model selection.
* Create, load, and validate configuration for providers, models, proxies, MCP servers, and hotkeys.
* Load system prompts and assemble their instructions with project and workspace guidance.
* Create and read the handoff request.

### `tools.rs`
* Define and execute `bash`, `edit`, `fetch`, `find`, `grep`, `ls`, `read`, and `write`.
* Define tool descriptions and input schemas.
* Represent tool calls and results.
* Process images returned by tools and MCP servers.
