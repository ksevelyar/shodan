# Sessions

## Requirements

* Shodan saves sessions under `~/.shodan/sessions/`, grouped by absolute working directory.
* Shodan mirrors the working directory path beneath `~/.shodan/sessions/`.
* Each session has a UTC timestamp identifier with millisecond precision.
* Sending the first user message creates the session file.
* A session file is an append-only log.
* Shodan saves user messages, completed model messages, tool results, and application errors as they occur.
* User can resume a session after an incomplete final save and continue from the last complete saved activity.
* User sees application errors in the conversation and the model does not receive them.
* Shodan saves the selected system prompt with the session.
* When user sends a message, Shodan saves the selected provider and model with the session.
* User can resume a session with `--session <number>`.
* Session `0` is the most recently updated session for the current working directory.
* Each higher number selects the next most recently updated session for that directory.
* Resuming restores the conversation, saved system message, selected prompt, and last-used provider and model.
* Resuming uses the selected prompt's current tool and MCP server lists, or selects blank if the prompt no longer exists.
* User cannot combine `--session` with `--system-prompt`.
* User sees an actionable error when the selected session is unavailable or active in another Shodan process.

## User scenarios

### 1. User resumes a session

* User starts Shodan in `~/projects/shodan` and sends a message.
* Model responds and user exits Shodan.
* User sees the session file at `~/.shodan/sessions/<home-path>/projects/shodan/<session-id>.jsonl`, where `<home-path>` is the absolute home path without its leading slash.
* User starts Shodan in `~/projects/shodan` with `--session 0`.
* User sees the previous conversation.
* User sends another message.
* Model receives the previous conversation and the new message.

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

* User asks Shodan to create a Blender character and preview.
* Model receives the preview image and accompanying text from an MCP tool.
* User exits and resumes the session.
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

### 8. User resumes a session with interrupted retries

* User has an earlier failed request with partial output and a retry error.
* A later request succeeds after a retry with partial output.
* Another request is interrupted while a retry is pending.
* User resumes the session and sees the earlier partial output, retry errors, completed response, and pending partial output.
* The partial output from the successful retry is absent.
* User sends another message and the model receives the completed conversation.
