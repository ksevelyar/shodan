# Architecture

## Module boundaries
`main.rs` is a small orchestrator that assembles and starts the application. Application logic belongs in modules.

Each first-level module groups a cohesive area of responsibility and provides a clear interface to other first-level modules. A module may implement behavior itself or delegate to nested modules.

First-level modules communicate through each other's interfaces rather than depending on internal modules. These interfaces are module facades.

## First-level modules
### `application`
assemble application state, connect MCP servers, run the selected mode, interpret actions and application events, and restore the terminal.

### `chats`
submit and abort responses, apply chat events, sequence tool calls, and coordinate persistence.

### `events`
define background events and drive interactive and single-prompt event loops.

### `interface`
manage the terminal, render conversation and status, interpret input and selection, and copy text to the clipboard.

### `mcp`
connect MCP servers, discover and validate tools, route calls, and record protocol traffic.

### `models`
represent model configuration and thinking levels

### `providers`
manage configured providers and model lookup, build providers, stream responses, translate protocol data, record responses, and perform OpenAI authentication.

### `sessions`
own conversation history, prompt and model selection, statistics, and persistence

### `settings`
parse arguments and configuration, load prompts, select startup settings, and maintain provider configuration and device identity.

### `system_prompts`
load and validate named prompts, provide default and shortcut selection, and construct system messages with project instructions.

### `tools`
define and execute built-in tools and represent their calls and results.
