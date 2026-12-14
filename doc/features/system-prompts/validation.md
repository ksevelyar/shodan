# System prompt validation

## Requirements

* User sees an actionable configuration error on startup for invalid prompt files, unknown tools or servers, duplicate built-in tools or MCP server names, multiple defaults, duplicate or invalid hotkeys, hotkeys reserved by Shodan, or a file named `blank.md`.
* User sees an actionable error for unknown tool or MCP server names or duplicate built-in tools in command-line selections.
* User sees an actionable configuration error for an unknown prompt name.
* `--system-prompt` cannot be combined with `--session`. User sees an error explaining the cache miss and how to start a new session.
* `--tools` and `--mcp` cannot be combined with `--session`. User sees an error explaining the cache miss and how to start a new session.

## User scenarios

### 1. User attempts to override saved session prompt

* User starts Shodan with `--session` and `--system-prompt`.
* User sees an error explaining the cache miss and how to start a new session.

### 2. User configures duplicate builtin tools

* User configures `inspect.md` with `read` listed twice.
* User sees an error identifying the duplicate tool.

### 3. User selects duplicate builtin tools

* User starts Shodan with `--tools read,read`.
* User sees an error identifying the duplicate tool.

### 4. User configures unknown builtin tool

* User configures `inspect.md` with `unknown_tool`.
* User sees an error identifying the unknown tool.

### 5. User configures unknown MCP server

* User configures `inspect.md` with an MCP server named `missing`.
* User sees an error identifying the unknown server.

### 6. User omits required prompt metadata

* User configures `inspect.md` without the required `mcp_servers` field.
* User sees an error identifying the missing field.

### 7. User configures duplicate MCP servers

* User configures `inspect.md` with `blender` listed twice.
* User sees an error identifying the duplicate server.

### 8. User configures reserved prompt name

* User creates a prompt named `blank`.
* User sees an error identifying the reserved name.

### 9. User configures duplicate prompt hotkeys

* User configures `first.md` and `second.md` with the hotkey `ctrl+b`.
* User sees an error identifying the duplicate hotkey.

### 10. User configures reserved prompt hotkey

* User configures `inspect.md` with the reserved hotkey `ctrl+c`.
* User sees an error identifying the reserved hotkey.

### 11. User configures multiple default prompts

* User configures `first.md` and `second.md` as default prompts.
* User sees an error identifying both prompts.

### 12. User configures invalid prompt hotkey

* User configures `inspect.md` with the invalid hotkey `ctrl+10`.
* User sees an error identifying the invalid hotkey.

### 13. User selects unknown builtin tool

* User starts Shodan with `--tools read,unknown`.
* User sees an error identifying the unknown tool.

### 14. User selects unknown MCP server

* User starts Shodan with `--mcp unknown`.
* User sees an error identifying the unknown server.

### 15. User selects unknown system prompt

* User starts Shodan with `--system-prompt unknown`.
* User sees an error identifying the unknown prompt.

### 16. User attempts to override resumed builtin tools

* User starts Shodan with `--session` and `--tools`.
* User sees an error explaining the cache miss and how to start a new session.

### 17. User attempts to override resumed MCP servers

* User starts Shodan with `--session` and `--mcp`.
* User sees an error explaining the cache miss and how to start a new session.

