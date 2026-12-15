# System prompts

See [system prompt validation](system-prompts/validation.md) for configuration and selection errors.

## Requirements

* User defines system prompts as Markdown files in `~/.shodan/system-prompts`.
* Each prompt has a metadata block with built-in tools and enabled MCP server names. A prompt may be marked as the default and may have a hotkey.
* Built-in tool and MCP server lists may be empty.
* Model receives selected built-in tools sorted by name, followed by enabled MCP tools sorted by name.
* User can override the selected prompt's built-in tool list with `--tools` and its MCP server list with `--mcp`, using comma-separated names.
* Each override replaces its corresponding prompt list. An empty value disables all entries in that list, and a list without an override comes from the prompt.
* Command-line selections apply to each new session when switching prompts.
* The available tools remain unchanged during a session.
* User sees a connection error for each unavailable MCP server and can use servers that connected.
* If enabled MCP tool names conflict, user sees an error and can continue without MCP tools.
* The default prompt is selected for a new session. If no prompt is marked as default, blank is selected.
* User can select a prompt by name with `--system-prompt`.
* Shodan appends the project directory's `AGENTS.md` under `## Project AGENTS.MD`, followed by the parent directory's `AGENTS.md` under `## Workspace AGENTS.MD`, to each nonblank prompt, separating sections with one empty line.
* User can select a working directory with `--working-directory`. It determines project instructions, session grouping, relative tool paths, and child process working directories; otherwise Shodan uses the current directory.
* Model receives the selected working directory at the end of the system message, including when blank is selected.
* Blank is a built-in prompt with empty instructions, no built-in tools, and no MCP servers.
* If there are no prompt files, a new session starts with blank.
* When idle, Tab starts a new session with the current prompt if the current session is saved. Otherwise, Tab does nothing.
* When idle, a prompt hotkey starts a new session with that prompt if the current session is saved. In an unsaved session, it selects that prompt. If the prompt is already selected, it does nothing.
* During active work, Tab and prompt hotkeys are ignored.
* When leaving a saved session, Shodan prepends the last completed model response, if any, to the input for editing and submission, separated from an existing draft by a newline.
* Selecting a prompt in an unsaved session preserves the input.
* Starting a new session with Tab preserves the current session's system message and selected built-in tools and MCP servers.
* The new session is saved when the user sends its first message.
* Resuming a session restores its prompt selection, saved system message, and selected built-in tools and MCP servers.
* If the saved prompt no longer exists, resuming selects blank and preserves the saved system message and tool and MCP server selections.

## User scenarios

### 1. User starts a session with project instructions

* User configures a default prompt with selected built-in tools.
* User starts Shodan with `--working-directory` selecting a project with an `AGENTS.md`.
* User sees the selected prompt and project instructions.
* User sends a message and the model receives those instructions, the current working directory, and selected tools.

### 2. User selects a system prompt

* User configures multiple system prompts.
* User starts Shodan with `--system-prompt` and a prompt name.
* User sends a message and the model receives the selected prompt and its tools.

### 3. User switches system prompts

* User sends a message and receives a model response.
* User types a draft and presses Tab.
* User sees the same prompt and the last response prepended to the draft.
* User selects another prompt using its hotkey and sees the draft unchanged.
* User sends the input and the model receives it in a new conversation with the selected prompt.

### 4. User presses Tab during a response

* User sends a message and presses Tab while the response is in progress.
* The response completes in the current session with the current prompt.
* User presses Tab and starts a new session with the same prompt.

### 5. User starts without prompt files

* User starts Shodan without prompt files.
* User sees blank selected and can send a message with no tools.
* Model receives the current working directory in the system message.

### 6. User enables an MCP server for a prompt

* User configures an MCP server in settings and enables it in a system prompt.
* User sends a message with that prompt selected.
* Model receives the server's tool definitions.
* User selects another prompt with no MCP servers and sends a message.
* Model receives no MCP tool definitions.

### 7. User resumes a session after changing a prompt

* User has an existing session whose prompt instructions and built-in tools have since changed.
* User resumes the session and sends another message.
* Model receives the saved system message and the originally selected built-in tools.

### 8. User selects tools and MCP servers for blank

* User configures Blender and Playwright MCP servers.
* User starts Shodan with `--system-prompt blank --tools read,grep --mcp blender,playwright`.
* User sends a message.
* Model receives the selected built-in tools and both servers' tools.

### 9. User resumes a session after deleting its prompt

* User has an existing session whose configured prompt has since been deleted.
* User resumes the session.
* User sees blank selected and sends another message.
* Model receives the saved system message and originally selected tools and MCP servers' tools.

### 10. User starts with an unavailable MCP server

* User selects a prompt enabling an unavailable MCP server.
* User sees a connection error and sends a message.
* Model receives the selected built-in tools without the unavailable server's tools.

### 11. User connects an available server with multiple unavailable servers

* User selects a prompt enabling one available MCP server and two unavailable servers.
* User sees an error for each unavailable server.
* User sends a message and the model receives the available server's tools.
* User resumes the session and sees the connection errors in the conversation.

### 12. User starts a session with workspace and project instructions

* User starts Shodan in a project with an `AGENTS.md` and another `AGENTS.md` in its parent directory.
* Model receives the selected prompt, followed by the parent directory's instructions and then the project instructions.

### 13. User overrides a prompt's built-in tools

* User configures a prompt with `write` and the Blender MCP server.
* User selects the prompt with `--tools read,grep` and sends a message.
* Model receives `read`, `grep`, and Blender's tools, but not `write`.

### 14. User overrides a prompt's MCP servers

* User configures a prompt with `read` and the Blender MCP server.
* User selects the prompt with `--mcp playwright` and sends a message.
* Model receives `read` and Playwright's tools, but not Blender's tools.

### 15. User switches prompts with command-line selections

* User starts with `--tools read --mcp blender` and sends a message.
* Model receives `read` and Blender's tools.
* User switches to another prompt with different tool and MCP server lists and sends a message.
* Model receives `read` and Blender's tools in the new session.

### 16. User disables a prompt's tools and MCP servers

* User configures a prompt with built-in tools and an MCP server.
* User selects the prompt with `--tools "" --mcp ""` and sends a message.
* Model receives no tools.

### 17. User presses Tab in unsaved session

* User types a draft in an unsaved session and presses Tab.
* The selected prompt and draft remain unchanged.

### 18. User selects prompt from saved session

* User sends a message and receives a model response.
* User types a draft and selects another prompt using its hotkey.
* The model receives the response and draft in a new conversation with the selected prompt.

### 19. User starts without default prompt

* User configures a prompt without marking any prompt as default.
* User starts Shodan and sees blank selected.

### 20. User starts session from resumed session with changed prompt

* User resumes a saved session after its prompt instructions and tools change.
* User presses Tab and sends a message in the new session.
* The model receives the saved system message and originally selected tools.

### 21. User presses unassigned hotkey

* User types a draft in a session with a selected prompt.
* User presses an unassigned hotkey and sends the draft.
* The model receives the draft with the selected prompt.

### 22. User sees rendered system prompt and message

* User starts a session with a formatted, long system prompt.
* User sees the formatted prompt and sends a message.
* User sees the message in the conversation.
