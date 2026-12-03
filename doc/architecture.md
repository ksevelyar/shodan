# Architecture
economy of complexity is main goal, each moving part should be justified

## Module boundaries

`main.rs` is a small orchestrator that assembles and starts the application. Application logic belongs in modules.

Each first-level module groups a cohesive area of responsibility and provides a clear interface to other first-level modules. A module may implement behavior itself or delegate to nested modules.

First-level modules communicate through each other's interfaces rather than depending on internal modules. These interfaces are module facades.

## First-level modules

### `application`

- **Responsibility:** assemble application state, connect MCP servers, run the selected mode, interpret actions and application events, and restore the terminal.
- **Facade:** `build`, `run`, `handle_action`, `apply_event`, `connect_mcp_servers`, `apply_pending_model_selection`, `Application`, and `ApplicationError`; it also re-exports `Events`, `Interface`, and `TerminalMode`.
- **Issues:** `chats` directly changes response task state. `ApplicationError` is also used by lower-level modules, coupling their error contracts to the application.

### `chats`

- **Responsibility:** submit and abort responses, apply chat events, sequence tool calls, and coordinate persistence.
- **Facade:** `send_message`, `abort_response`, and `apply_event`.
- **Issues:** response transitions span `Application` and `Session`: `chats` changes task state, increments the session turn on abort, and directly updates streamed messages. It also coordinates provider requests, built-in tools, and MCP tools, making the flow sensitive to changes in multiple integrations.

### `events`

- **Responsibility:** define background events and drive interactive and single-prompt event loops.
- **Facade:** `Event`, `Events`, `EventSender`, `run_single_prompt_loop`, and `run_interactive_loop`.
- **Issues:** MCP connection setup is awaited in the interactive loop after login and during prompt switching, so slow servers delay rendering and input.

### `interface`

- **Responsibility:** manage the terminal, render conversation and status, interpret input and selection, and copy text to the clipboard.
- **Facade:** `TerminalMode`, `Interface`, `Action`, `InterfaceInput`, `build_interface`, `restore_terminal`, `draw`, `take_input`, `edit_input`, `queue_input`, `take_queued_input`, `restore_queued_input`, `scroll_to_bottom`, `reset_view`, `finish_login`, `prepend_response`, `wait_for_input`, `handle_input`, `is_selection_dragging`, `advance_selection_scroll`, and `copy_to_clipboard`.
- **Issues:** rendering inspects session messages, tool results, providers, and models. Representation changes may require rendering changes; a presentation contract would need to justify any duplicated state.

### `mcp`

- **Responsibility:** connect MCP servers, discover and validate tools, route calls, and record protocol traffic.
- **Facade:** `Servers`, `Servers::{connect, describe_tools, select_tool}`, and `SelectedTool::call`.

### `models`

- **Responsibility:** represent model configuration and thinking levels.
- **Facade:** `Model`, `ThinkingLevel`, and `ThinkingLevel::as_provider_value`.

### `providers`

- **Responsibility:** build providers, stream responses, translate protocol data, record responses, and perform OpenAI authentication.
- **Facade:** `build`, `stream_response`, `perform_openai_login`, `default_llama_definition`, `default_openai_definition`, `ProviderError`, `Provider`, `ProviderSettings`, `ProviderSelection`, `ProviderConnection`, `Provider::get_name`, `Provider::get_openai_authentication_address`, and `ProviderSelection::get_name`.
- **Issues:** Responses API output items are stored in session messages and reused in later requests, while `sessions` inspects their JSON to remove unfinished tool calls. Provider-specific interpretation spans both modules; changes must preserve session continuation and cancellation behavior.

### `sessions`

- **Responsibility:** own conversation history, prompt and model selection, statistics, and persistence.
- **Facade:** `Message`, `Session`, `Statistics`, `SelectedSession`, and session methods for construction, conversation transitions, persistence, prompt selection, and model selection.
- **Issues:** some history and turn updates remain in `chats`; request preparation, tool-result recording, and response completion are owned by `Session`. Changes to these transitions must preserve save order, retries, and cancellation.

### `settings`

- **Responsibility:** parse arguments and configuration, load prompts, select startup settings, and maintain provider configuration and device identity.
- **Facade:** `ApplicationSettings`, `Mode`, `McpServer`, `build_settings`, `load_settings`, `get_device_identifier`, `add_provider`, and `ApplicationSettings` builder methods.
- **Issues:** startup dependencies are cyclic: `settings` calls session selection methods while `sessions` builds providers from provider settings; `settings` loads prompts that use MCP server definitions from `settings`. OpenAI login also updates provider configuration through `settings`.

### `system_prompts`

- **Responsibility:** load and validate named prompts, provide ordered selection, and construct system messages with project instructions.
- **Facade:** `SystemPrompt`, `SystemPrompts`, and their loading, selection, and message construction methods.

### `tools`

- **Responsibility:** define and execute built-in tools and represent their calls and results.
- **Facade:** `ToolCall`, `ToolOutput`, `ToolOutput::content`, `Tools`, `Tools::execute`, `get_builtin_names`, `is_builtin`, `describe_tools`, `run_bash_command`, `list_directory`, and `read_file`.
