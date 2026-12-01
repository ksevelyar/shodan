# Architecture and technical debt

This document describes the current implementation and identifies candidates for refactoring against [module boundaries](architecture.md#module-boundaries). A first-level module is a module declared in `src/lib.rs`. `src/main.rs` is the binary entry point; `src/lib.rs` declares the library's modules. Nested modules are described within their first-level module.

A facade here is the interface available to other first-level modules, including crate-visible functions and types. Rust visibility outside the library is a separate concern. Facade functions without a current cross-module caller are listed in the inventory rather than represented by an invented connection. Calls between functions within the same first-level module are outside the diagrams.

## Module inventory

### `application`

- **Responsibility:** assemble application state and run the selected application mode.
- **Jobs:** create a session and event channel, connect enabled MCP servers, start interactive or single-prompt execution, start login, interpret interface actions, and restore the terminal.
- **Facade:** `build`, `run`, `handle_action`, `connect_mcp_servers`, `Application`, and `ApplicationError`; it also re-exports `Events`, `Interface`, and `TerminalMode`.
- **Coupling:** owns a `Session`, request task, event sender, mode, tool queue, MCP server definitions, and named MCP connections. Calls `chats`, `events`, `interface`, `mcp`, `sessions`, and the nested `providers::openai` module. Other modules share its error type, while `chats` and `events` access application state.

### `chats`

- **Responsibility:** lifecycle of a response.
- **Jobs:** submit and abort responses, apply background events, sequence tool calls, and persist conversation changes through the session.
- **Facade:** `send_message`, `abort_response`, and `apply_event`.
- **Coupling:** directly changes `Application` and `Session` fields; calls `providers`, `tools`, `mcp`, and `sessions` operations. Uses `sessions::Message` to update the conversation.

### `events`

- **Responsibility:** background event vocabulary and application event loops.
- **Jobs:** receive provider, tool, and login events; coordinate terminal input, drawing, and application actions; drive single-prompt completion.
- **Facade:** `Event`, `Events`, `EventSender`, `run_single_prompt_loop`, and `run_interactive_loop`.
- **Coupling:** loops depend on `Application`, `chats`, and `interface`; events carry `ApplicationError`, `ToolCall`, and `ToolOutput`. Providers and chats send events over a Tokio channel; the loops consume them.

### `interface`

- **Responsibility:** terminal presentation and input.
- **Jobs:** manage terminal setup and restoration, render conversation and status, interpret input and selection, and copy text to the clipboard.
- **Facade:** `TerminalMode`, `Interface`, `Action`, `InterfaceInput`, `build_interface`, `restore_terminal`, `draw`, `take_input`, `reset_view`, `finish_login`, `prepend_response`, `wait_for_input`, `handle_input`, `is_selection_dragging`, `advance_selection_scroll`, and `copy_to_clipboard`.
- **Coupling:** renders `Session`, `Message`, `ToolCall`, and `ToolOutput`, reads provider and model details, and returns `ApplicationError`. `application` and `events` drive its facade; OpenAI login uses its clipboard function. Nested `input`, `markdown`, `edit`, and `theme` modules implement input editing, text formatting, edit-result formatting, and styling.

### `mcp`

- **Responsibility:** connections to Model Context Protocol servers and tool routing.
- **Jobs:** start server processes, discover and validate tools, expose sorted definitions, route calls, and record protocol traffic.
- **Facade:** `Servers`, `Servers::{connect, describe_tools, select_tool}`, and `SelectedTool::call`.
- **Coupling:** `application` owns the server collection and supplies configuration; `chats` requests definitions and selects tools. Connections depend on external child processes and the Model Context Protocol client library.

### `models`

- **Responsibility:** model configuration and thinking levels.
- **Jobs:** represent model names and optional thinking levels; convert a thinking level to its provider value.
- **Facade:** `Model`, `ThinkingLevel`, and `ThinkingLevel::as_provider_value`.
- **Coupling:** `settings`, `providers`, and `sessions` share model types; `providers` and `interface` call the conversion method.

### `providers`

- **Responsibility:** provider selection, connection, response streaming, and provider-specific integration.
- **Jobs:** build clients, dispatch model requests, translate messages and streamed responses, record responses, and perform OpenAI authentication.
- **Facade:** `build`, `stream_response`, `Provider`, `ProviderSettings`, `ProviderSelection`, `ProviderConnection`, `Provider::get_name`, `Provider::get_openai_authentication_address`, and `ProviderSelection::get_name`. Its `llama` and `openai` nested modules are also crate-visible; other first-level modules call their default-definition and login functions directly.
- **Coupling:** consumes `Message`, model and tool types, emits `Event` through a channel, and uses `ApplicationError`. OpenAI login calls `settings` and `interface`. `settings` uses nested provider definitions, while `application` starts nested OpenAI login. Nested `llama` and `openai` implement their respective protocols.

### `sessions`

- **Responsibility:** own the current session's conversation history, selected prompt, provider and model, statistics, and persistence.
- **Jobs:** construct and save sessions, restore selections, start sessions when prompts change, manage model selection, and track messages, turns, and statistics.
- **Facade:** `Message`, `Session`, `Statistics`, `SelectedSession`, and session methods for construction, persistence, prompt selection, and model selection.
- **Coupling:** owns providers, messages, and the prompt catalogue; builds providers and initial history using `system_prompts`; returns `ApplicationError`. `application`, `chats`, `events`, and `interface` access session state; `providers` and `interface` consume `Message`; `settings` reads saved selections and validates a model through session methods. Messages contain tool types and provider-specific JSON items. Nested `storage` reads and writes session snapshots.

### `settings`

- **Responsibility:** application configuration and startup selection.
- **Jobs:** parse arguments, create and read configuration, load the prompt catalogue, validate proxy settings, select a provider and model, and maintain provider configuration and device identity.
- **Facade:** `ApplicationSettings`, `Mode`, `McpServer`, `build_settings`, `load_settings`, `get_device_identifier`, `add_provider`, and `ApplicationSettings::with_clipboard_command`. `ProxySettings` and its methods support configuration inside the module.
- **Coupling:** constructs provider settings using model and provider types, obtains defaults from nested provider modules, loads `system_prompts`, and calls `Session` to resolve saved selections and validate a model. OpenAI login calls settings functions. Configuration is stored in the user's home directory.

### `system_prompts`

- **Responsibility:** load and validate named system prompts and provide ordered selection.
- **Jobs:** parse prompt metadata and instructions, validate tool and MCP server names, construct blank, and assemble system messages with project instructions.
- **Facade:** `SystemPrompt`, `SystemPrompts`, and their loading, selection, and message construction methods.
- **Coupling:** uses MCP server definitions from `settings`, built-in tool names from `tools`, and `ApplicationError`. `settings` loads the catalogue; `sessions` owns it and exposes the selected prompt.

### `tools`

- **Responsibility:** built-in tool definitions and execution.
- **Jobs:** advertise tools, check availability, execute commands and file operations, and represent tool calls and results.
- **Facade:** `ToolCall`, `ToolOutput`, `ToolOutput::content`, `get_builtin_names`, `is_builtin`, `describe_tools`, `execute`, `run_bash_command`, `list_directory`, and `read_file`.
- **Coupling:** `chats` controls dispatch; `events`, `interface`, and `providers` share tool types. Public convenience functions return `ApplicationError`. Nested `bash`, `edit`, `find`, `grep`, `ls`, `read`, `search`, and `write` implement the individual operations and shared file searching.

## Connections

Edges point from the dependent or caller to the module it uses. The overview includes both function calls and shared types or state; it does not imply that all dependencies are direct calls. Nested-module dependencies are attributed to their first-level module. `main` is shown separately as the entry point.

```mermaid
flowchart LR
    main --> application
    main --> settings
    main --> interface
    application --> chats
    application --> events
    application --> interface
    application --> mcp
    application --> providers
    application --> sessions
    application --> settings
    application --> tools
    chats --> application
    chats --> events
    chats --> mcp
    chats --> providers
    chats --> sessions
    chats --> settings
    chats --> tools
    events --> application
    events --> chats
    events --> interface
    events --> sessions
    events --> tools
    interface --> application
    interface --> models
    interface --> providers
    interface --> sessions
    interface --> tools
    providers --> application
    providers --> events
    providers --> interface
    providers --> models
    providers --> sessions
    providers --> settings
    providers --> tools
    sessions --> application
    sessions --> models
    sessions --> providers
    sessions --> system_prompts
    sessions --> tools
    settings --> application
    settings --> models
    settings --> providers
    settings --> sessions
    settings --> system_prompts
    system_prompts --> application
    system_prompts --> settings
    system_prompts --> tools
    tools --> application
```

### Calls between module interfaces

Each solid arrow is a direct call across a first-level boundary, labelled with the called functions or methods. A grouped label represents separate calls. Calls into nested provider modules are named explicitly because they bypass the first-level provider facade. Shared types and asynchronous event delivery are shown separately below.

```mermaid
flowchart LR
    main -->|run| application
    main -->|build_settings| settings
    application -->|send_message, abort_response| chats
    application -->|run_single_prompt_loop, run_interactive_loop| events
    application -->|build_interface, restore_terminal, take_input, reset_view, prepend_response| interface
    application -->|Servers::connect| mcp
    application -->|openai::perform_login, Provider::get_openai_authentication_address| providers
    application -->|Session::build, cycle_prompt, select_model, save| sessions
    events -->|handle_action, connect_mcp_servers| application
    events -->|apply_event| chats
    events -->|draw, wait_for_input, handle_input, finish_login, is_selection_dragging, advance_selection_scroll| interface
```

```mermaid
flowchart LR
    chats -->|stream_response| providers
    chats -->|describe_tools, execute| tools
    chats -->|Servers::describe_tools, select_tool, SelectedTool::call| mcp
    chats -->|Session::save, get_prompt, get_selected_model, clear_messages| sessions
    sessions -->|build, Provider::get_name, ProviderSelection::get_name| providers
    sessions -->|get_position, get_blank_position, get_next_position, get, get_system_message| system_prompts
    settings -->|SystemPrompts::load, get_position| system_prompts
    system_prompts -->|is_builtin, get_builtin_names| tools
    settings -->|Session::select_saved_session, SelectedSession::get_selection, Session::select_model_position| sessions
    settings -->|llama::get_default_definition, openai::get_default_definition, ProviderSelection::get_name| providers
    providers -->|get_device_identifier, add_provider| settings
    providers -->|copy_to_clipboard| interface
    providers -->|ThinkingLevel::as_provider_value| models
    providers -->|ToolOutput::content| tools
    interface -->|Session::get_prompt, get_selected_model| sessions
    interface -->|Provider::get_name| providers
    interface -->|ThinkingLevel::as_provider_value| models
    interface -->|ToolOutput::content| tools
```

`application::build` is called by `application::run` within the same module. The `settings::ApplicationSettings` builder methods and the public convenience functions `tools::{run_bash_command, list_directory, read_file}` are available to library consumers and have no cross-first-level-module calls in `src`. `settings::load_settings` is called within `settings`; `ProxySettings` methods are likewise used there. Inherent methods shown as `Session::method`, `Provider::method`, or `Connection::method` are called on instances unless they are constructors or associated selection functions.

### Shared state, types, and events

Dashed arrows show a module using another module's types or state, rather than a function call. Dotted arrows show asynchronous event delivery; the arrow points from producer to the event vocabulary and channel owner. Event loops receive those events and call `chats::apply_event`, as shown above.

```mermaid
flowchart LR
    chats -. "Application fields" .-> application
    events -. "Application and ApplicationError" .-> application
    interface -. "Session, Statistics, Message" .-> sessions
    interface -. "ToolCall and ToolOutput" .-> tools
    chats -. "Message" .-> sessions
    events -. "Message" .-> sessions
    sessions -. "Provider and ProviderSettings" .-> providers
    sessions -. "ToolCall and ToolOutput" .-> tools
    settings -. "ProviderSettings and ProviderSelection" .-> providers
    providers -. "Message" .-> sessions
    providers -. "Model and ThinkingLevel" .-> models
    providers -. "ToolCall and ToolOutput" .-> tools
    events -. "ToolCall and ToolOutput" .-> tools
    chats -. "Mode" .-> settings
    application -. "McpServer" .-> settings
    sessions -. "SystemPrompt and SystemPrompts" .-> system_prompts
    settings -. "SystemPrompts" .-> system_prompts
    system_prompts -. "McpServer" .-> settings
    chats -. "event channel" .-> events
    providers -. "event channel" .-> events
    application -. "login events and channel" .-> events
```

The shared-type diagram highlights the principal state and data contracts; the overview includes additional type dependencies such as `ApplicationError` and model configuration.

## Refactoring candidates

These are observations and possible directions, not approved changes. Priorities indicate a suggested order for investigation rather than measured impact.

### 1. Shared application and session state — high

`Application` exposes crate-visible fields, and `Session` exposes mutable fields used directly by `application`, `chats`, and `events`. For example, `chats::send_message` updates turn state, messages, errors, and request state across both structures. Changes to response lifecycle invariants can therefore require coordinated edits across modules. Investigate concentrating each state transition behind the owning module's interface while preserving event and cancellation behavior.

### 2. Provider internals crossed by other modules — high

`application::run_interactive` calls `providers::openai::perform_login`, and `settings` calls default-definition functions in both nested provider modules. Adding or reorganizing a provider can require changes in callers that know its internal module structure. Investigate exposing the needed login and definition operations through the first-level `providers` interface.

### 3. Cyclic responsibilities around startup and persistence — medium

`settings::build_settings` calls session selection methods, while `Session::build` constructs a provider and `sessions` depends on provider settings. `settings` loads `system_prompts`, which depends on MCP server definitions in `settings`. OpenAI login also calls `settings` to update provider configuration. These paths couple configuration, saved sessions, and provider setup in both directions, making their change boundaries harder to reason about. Investigate a clearer owner for startup selection and for provider configuration updates.

### 4. Presentation coupled to conversation and session representation — medium

`interface::draw` receives a `Session`, and rendering inspects messages, tool results, provider, and selected model details. Changes in those representations can require corresponding rendering changes. Investigate whether an explicit presentation contract would reduce coupling without duplicating state unnecessarily.

### 5. Conversation orchestration spans several boundaries — medium

`chats` manages response state, provider requests, built-in tool policy, MCP tool dispatch, and session persistence. Its model messages also retain provider-specific JSON items. These responsibilities make the conversation flow sensitive to changes in multiple integrations. Investigate separating orchestration from integration-specific translation and tool routing, guided by actual change needs. MCP connection setup is awaited in the event loop during prompt switching and login, so slow servers delay rendering and input.

### 6. Error ownership crosses module boundaries — lower

`providers`, `sessions`, `settings`, `interface`, and public tool helpers depend on `application::ApplicationError`. This makes the application module part of their error contracts even when they perform lower-level work. Investigate whether errors should remain centralized or move closer to their owning responsibilities, taking conversion and complexity costs into account.
