# Sessions

## Requirements

* Shodan saves sessions under `~/.shodan/sessions/`, grouped by absolute working directory.
* Shodan mirrors the working directory path beneath `~/.shodan/sessions/`.
* Each new session filename contains a local-time timestamp with millisecond precision.
* Sending the first user message creates the session file.
* A session file is an append-only log.
* Shodan saves user messages, completed model messages, tool results, and application errors as they occur.
* Shodan saves each session record with its UTC timestamp.
* User can resume a session after an incomplete final save and continue from the last complete saved activity.
* User sees application errors in the conversation and the model does not receive them.
* Shodan saves the selected system prompt, built-in tools, MCP servers, and available tool definitions with the session.
* Resuming a session sends its saved tool definitions to the model.
* When user sends a message, Shodan saves the selected provider and model with the session.
* User can resume a session with `--session <number>`.
* Session `0` is the most recently updated session for the current working directory.
* Each higher number selects the next most recently updated session for that directory.
* Resuming restores the conversation, saved system message, selected prompt, and last-used provider and model.
* Resuming restores the session's selected built-in tools and MCP servers.
* User cannot combine `--session` with `--system-prompt`, `--tools`, or `--mcp`. User sees an error explaining that changing the selection would cause a cache miss and suggesting that they resume the session, ask the model to summarize it, and start a new session.
* If a saved MCP server is no longer configured, user sees an error identifying the server and can restore its configuration before resuming.
* User sees an actionable error when the selected session is unavailable or active in another Shodan process.

## User scenarios

### 1. User resumes a session

* User has an existing session for `~/projects/shodan`.
* User starts Shodan in `~/projects/shodan` with `--session 0`.
* User sees the previous conversation.
* User sends another message.
* Model receives the previous conversation and the new message.
* The new message is saved in the session.

### 2. User selects an older session

* User starts a session, sends a message, and exits.
* User starts another session, sends a different message, and exits.
* User starts Shodan with `--session 1`.
* User sees the first conversation.
* User sends another message and exits.
* User starts Shodan with `--session 0`.
* User sees the updated first conversation.

### 3. User resumes a project session with its context, model, and tool results

* User starts Shodan in `~/projects/shodan`.
* User changes context and model.
* User sends a message that leads to a tool call.
* Model receives the tool result and responds.
* User exits and sees the session at `~/.shodan/sessions/<home-path>/projects/shodan/<session-id>.jsonl`.
* User starts Shodan in `~/projects/other`, sends a message, and exits.
* User sees that session at `~/.shodan/sessions/<home-path>/projects/other/<session-id>.jsonl`.
* User starts Shodan in `~/projects/shodan` with `--session 0`.
* User sees the selected context and model, tool call, tool result, and model response.
* User sends another message.
* Model receives the previous conversation, including the tool call and result, with the selected context's system prompt.
* User starts Shodan in `~/projects/other` with `--session 0` and sees that project's conversation.

### 4. User resumes a session with an MCP image result

* User has an existing session containing a Blender MCP preview image and accompanying text.
* User resumes the session.
* User sees the preview image dimensions and accompanying text in the conversation.
* User sends a follow-up message.
* Model receives the previous image and accompanying text along with the follow-up.

### 5. User selects an unavailable session

* User starts Shodan with a session number unavailable in the current directory.
* User sees an error identifying the session number.

### 6. User resumes an active session

* User starts a session and sends a message.
* Another Shodan process attempts to resume the active session.
* User sees an error that the session is locked.
* User exits the first process and resumes the session successfully.

### 7. User recovers a session after an incomplete save

* User sends a message and receives a response.
* The final save is interrupted before it completes.
* User resumes the session and sees the last complete saved conversation.
* User sends another message and receives a response.
* User resumes the session again and continues the conversation.

### 8. User resumes a session with saved tool selections

* User has an existing session with `read`, `grep`, and the Blender MCP server selected.
* The selected prompt's tool and MCP server lists have since changed.
* User resumes the session and sends another message.
* Model receives the originally selected built-in tools and Blender's tools.

### 9. User attempts to change tools when resuming a session

* User starts Shodan with `--session 0 --tools write`.
* User sees an error explaining the cache miss and how to start a new session.
* User starts Shodan with `--session 0 --mcp blender`.
* User sees an error explaining the cache miss and how to start a new session.

### 10. User resumes a session after removing an MCP server

* User has an existing session using the Blender MCP server.
* Blender is no longer in the MCP server configuration.
* User resumes the session.
* User sees `Saved MCP server is not configured: blender`.

### 11. User resumes a session with interrupted retries

* User has an earlier failed request with partial output and a retry error.
* A later request succeeds after a retry with partial output.
* Another request is interrupted while a retry is pending.
* User resumes the session and sees the earlier partial output, retry errors, partial output from the successful retry, completed response, and pending partial output.
* User sends another message and the model receives the completed conversation.

### 12. User resumes a session in a selected working directory

* User has a saved session in a project directory.
* User starts Shodan from another directory with `--working-directory` selecting the project and `--session 0`.
* User sees the saved session from that project.

### 13. User starts a session in local time

* User starts Shodan at 17:28 local time on 10 December 2026.
* User sends the first message.
* User sees a session filename beginning with `26-12-10_17-28-`.
* The saved session records contain UTC timestamps for when they were recorded.

### 14. User resumes a session with saved tool definitions

* User has an existing session with a saved tool definition.
* The current tool definition has since changed.
* User resumes the session and sends another message.
* Model receives the saved tool definition.
