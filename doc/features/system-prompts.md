# System prompts

## Requirements

* User defines system prompts as Markdown files in `~/.shodan/system-prompts`.
* Each prompt has a metadata block with required order, built-in tools, and enabled MCP server names.
* Built-in tool and MCP server lists may be empty.
* User sees an actionable configuration error on startup for invalid prompt files, unknown tools or servers, duplicate built-in tools or MCP server names, duplicate orders, or a file named `blank.md`.
* Model receives selected built-in tools sorted by name, followed by enabled MCP tools sorted by name.
* User can override the selected prompt's built-in tool list with `--tools` and its MCP server list with `--mcp`, using comma-separated names.
* Each override replaces its corresponding prompt list; an empty value disables all entries in that list, and a list without an override comes from the prompt.
* User sees an actionable error for unknown tool or MCP server names or duplicate built-in tools in command-line selections.
* Command-line selections apply to each new session when switching prompts.
* The available tools remain unchanged during a session.
* User sees a connection error for each unavailable MCP server and can use servers that connected.
* If enabled MCP tool names conflict, user sees an error and can continue without MCP tools.
* User sees an actionable configuration error for an unknown prompt name.
* The prompt with the lowest order is selected for a new session by default.
* User can select a prompt by name with `--system-prompt`.
* Shodan appends the parent directory's `AGENTS.md`, followed by the project directory's `AGENTS.md`, to each nonblank prompt, separating instructions with one empty line.
* Blank is a built-in prompt with empty instructions, no built-in tools, and no MCP servers.
* If there are no prompt files, a new session starts with blank.
* When idle, Tab selects the next prompt by order and starts a new session. Blank follows all file-based prompts.
* During active work, Tab is ignored.
* Tab prepends the last completed model response, if any, to the input for editing and submission, separated from an existing draft by a newline.
* The new session is saved when the user sends its first message.
* Resuming a session restores its prompt selection, saved system message, and selected built-in tools and MCP servers.
* If the saved prompt no longer exists, resuming selects blank and preserves the saved system message and tool and MCP server selections.
* `--system-prompt` cannot be combined with `--session`. User sees an error explaining the cache miss and how to start a new session.

## User scenarios

### 1. User starts a session with project instructions

* User configures a prompt with the lowest order and selected built-in tools.
* User starts Shodan in a project with an `AGENTS.md`.
* User sees the selected prompt and project instructions.
* User sends a message and the model receives those instructions and selected tools.

### 2. User selects a system prompt

* User configures multiple system prompts.
* User starts Shodan with `--system-prompt` and a prompt name.
* User sends a message and the model receives the selected prompt and its tools.

### 3. User switches system prompts

* User sends a message and receives a model response.
* User types a draft and presses Tab.
* User sees the next prompt and the last response prepended to the draft in the input, separated by a newline.
* User sends the input and the model receives it in a new conversation with the new prompt.
* User cycles through the remaining prompts in order, then blank, then the first prompt.

### 4. User presses Tab during a response

* User sends a message and presses Tab while the response is in progress.
* The response completes in the current session with the current prompt.
* User presses Tab and starts a new session with the next prompt.

### 5. User starts without prompt files

* User starts Shodan without prompt files.
* User sees blank selected and can send a message with an empty system prompt and no tools.

### 6. User attempts to override a saved session prompt

* User starts Shodan with `--session` and `--system-prompt`.
* User sees an error explaining the cache miss and suggesting that they resume the session, ask the model to summarize it, and start a new session.

### 7. User enables an MCP server for a prompt

* User configures an MCP server in settings and enables it in a system prompt.
* User sends a message with that prompt selected.
* Model receives the server's tool definitions.
* User switches to blank and sends a message.
* Model receives no MCP tool definitions.

### 8. User resumes a session after changing a prompt

* User has an existing session whose prompt instructions and built-in tools have since changed.
* User resumes the session and sends another message.
* Model receives the saved system message and the originally selected built-in tools.

### 9. User selects tools and MCP servers for blank

* User configures Blender and Playwright MCP servers.
* User starts Shodan with `--system-prompt blank --tools read,grep --mcp blender,playwright`.
* User sends a message.
* Model receives the selected built-in tools and both servers' tools.

### 10. User resumes a session after deleting its prompt

* User has an existing session whose configured prompt has since been deleted.
* User resumes the session.
* User sees blank selected and sends another message.
* Model receives the saved system message and originally selected tools and MCP servers' tools.

### 11. User starts with invalid prompt configuration

* User starts Shodan with an invalid prompt file.
* User sees an actionable configuration error identifying the problem.

### 12. User starts with an unavailable MCP server

* User selects a prompt enabling an unavailable MCP server.
* User sees a connection error and sends a message.
* Model receives the selected built-in tools without the unavailable server's tools.

### 13. User connects an available server with multiple unavailable servers

* User selects a prompt enabling one available MCP server and two unavailable servers.
* User sees an error for each unavailable server.
* User sends a message and the model receives the available server's tools.
* User resumes the session and sees the connection errors in the conversation.

### 14. User starts with conflicting MCP tools

* User selects a prompt enabling MCP servers with conflicting tool names.
* User sees an error identifying the conflict.
* User sends a message and the model receives the selected built-in tools.

### 15. User starts a session with workspace and project instructions

* User starts Shodan in a project with an `AGENTS.md` and another `AGENTS.md` in its parent directory.
* Model receives the selected prompt, followed by the parent directory's instructions and then the project instructions.

### 16. User calls a tool from a selected MCP server

* User enables two MCP servers in a prompt.
* Model calls a tool from one server.
* User sees the result from that server.

### 17. User overrides a prompt's built-in tools

* User configures a prompt with `write` and the Blender MCP server.
* User selects the prompt with `--tools read,grep` and sends a message.
* Model receives `read`, `grep`, and Blender's tools, but not `write`.

### 18. User overrides a prompt's MCP servers

* User configures a prompt with `read` and the Blender MCP server.
* User selects the prompt with `--mcp playwright` and sends a message.
* Model receives `read` and Playwright's tools, but not Blender's tools.

### 19. User switches prompts with command-line selections

* User starts with `--tools read --mcp blender` and sends a message.
* Model receives `read` and Blender's tools.
* User switches to another prompt with different tool and MCP server lists and sends a message.
* Model receives `read` and Blender's tools in the new session.

### 20. User selects an unknown built-in tool

* User starts Shodan with `--tools read,unknown`.
* User sees an error identifying the unknown tool.

### 21. User selects an unknown MCP server

* User starts Shodan with `--mcp unknown`.
* User sees an error identifying the unknown server.

### 22. User disables a prompt's tools and MCP servers

* User configures a prompt with built-in tools and an MCP server.
* User selects the prompt with `--tools "" --mcp ""` and sends a message.
* Model receives no tools.

### 23. User configures duplicate built-in tools

* User configures `inspect.md` with `tools: [read, read]`.
* User starts Shodan and sees `Invalid system prompt .../inspect.md: duplicate built-in tool: read`.

### 24. User selects duplicate built-in tools

* User starts Shodan with `--tools read,read`.
* User sees `Duplicate built-in tool: read`.
