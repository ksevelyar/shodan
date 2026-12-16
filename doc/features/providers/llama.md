# llama provider

## Requirements

* User can chat with a local llama server in router mode.
* The initial configuration selects llama as the default provider and inkling2-code as its default model.
* The initial llama model list contains inkling2-code with thinking level `low`.
* User sees the selected model name in the status panel before sending a message.
* User can configure the llama server address.
* User can select an unloaded model and send it a message when the router supports automatic loading.
* User sees an actionable error when the selected model cannot be used.
* User can resume a conversation after completed tool calls and continue using its results.
* llama retains the context of earlier reasoning when the user continues a conversation with the same model.

## User scenarios

### 1. User connects to a configured server

* User configures the llama server address in `~/.shodan/settings.json`.
* User starts Shodan and sends a message.
* User receives a response from the configured server.

### 2. User aborts a running command

* User asks the llama model to run a long-running command.
* While the command runs, user presses Esc.
* User sees `The tool call was interrupted. Side effects are unknown.` and the command stops running.
* User sends a follow-up message.
* Model receives the command and the interruption result.

### 3. User resumes a conversation with a tool result

* User asks the llama model to read a file and receives an answer.
* User exits Shodan and resumes the session.
* User asks about the file and receives an answer based on the earlier tool result.

### 4. User continues after llama thinking

* User receives a llama response with thinking.
* User sends a follow-up message to the same model.
* llama receives the earlier reasoning context and responds to the follow-up.

