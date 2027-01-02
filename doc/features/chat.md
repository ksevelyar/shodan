# Chat

## Requirements
* User can chat with a configured model in a console session.
* Conversation history is retained during the session.
* User can scroll conversation history one line at a time with the mouse wheel anywhere in the terminal.
* User can jump to the beginning or end of the conversation.
* Model responses stream as they are generated.
* User sees model thinking in grey with Markdown formatting as it streams, without a label.
* One empty line separates thinking from the preceding and following conversation sections.
* One empty line separates a tool call from its result.
* User sees tool calls and their results in the conversation. Successful read results are hidden until the user opens them.
* Tools run concurrently.
* Tool results appear without a label.
* User can abort a model response with Esc, stopping model processing and seeing `Request was aborted`.
* User can interrupt a running tool with Esc. User and model see `The tool call was interrupted. Side effects are unknown.` as the tool result.
* Aborting a request preserves completed model responses, tool calls and tool results in conversation history and in subsequent requests.
* User sees `Request failed` when a model request fails.
* A failed request preserves completed model responses, tool calls and tool results in conversation history and in subsequent requests.
* Conversation messages appear without role labels.
* Sending a message moves the conversation to the latest message.
* User messages appear in cyan with a dark grey background.
* Light grey lines separate the message input from the conversation and status panel.
* User can end a session with an exit command, end of input, or Ctrl-C.

## User scenarios

### 1. User starts a session and scrolls through a long response
* User starts a new session.
* User asks for a proof-of-concept plan for a monochrome, 2D, low-poly Asteroids game in Bevy, with requirements and user scenarios.
* Model streams a long response. User sees `##` before the response finishes.
* User presses Page Up until the request is visible.
* User presses Page Down until the end of the response, `restart the game.`, is visible.

### 2. User scrolls conversation history with the mouse wheel
* User receives a long response.
* User scrolls up one line with the mouse wheel over the input.
* User scrolls down one line with the mouse wheel over the status panel and sees the end of the response again.

### 3. User composes a message
* User starts a session and types a message.
* User sees a light grey line above and below the message input.
* User sends the message and sees it in cyan with a dark grey background.

### 4. User aborts a model response
* User sends a message and sees part of the model response.
* User presses Esc.
* Model stops processing the request.
* User sees the partial response followed by `Request was aborted` in neon pink.
* User sends another message.
* Model receives the conversation without the aborted partial response and responds to the new message.

### 5. User aborts a tool call response
* User asks Shodan to list a directory.
* Model begins requesting a directory listing.
* User presses Esc and sees `Request was aborted`.
* User asks the model to say hello.
* Model receives the conversation and greets the user.

### 6. User sees a failed request
* User sends a message and sees part of the model response.
* The model connection ends before the response is complete.
* User sees `Request failed`.
* User sends another message.
* Model receives the conversation and responds to the new message.

### 7. User watches model thinking
* User asks Shodan to read `greeting.txt`.
* Model streams its thinking about reading the file.
* User sees the thinking in grey without a label before the model finishes.
* Model reads the file and responds.

### 8. User exits with Ctrl-C
* User starts a session.
* User presses Ctrl-C.
* Application exits successfully.

### 9. User jumps to the beginning and end of a conversation
* User resumes a long conversation at its end.
* User presses Ctrl+Home and sees the beginning of the conversation.
* User presses Ctrl+End and sees the end of the conversation.

### 10. User aborts a response after a completed tool
* User asks the model to read a file.
* The model reads the file and begins responding.
* User presses Esc and sees the completed tool call and partial response, and opens the read result.
* User sends another message.
* The model receives the completed tool exchange without the aborted partial response.

### 11. User runs concurrent tools
* User asks the model to run `sleep 2; printf first-marker` and `sleep 3; printf second-marker`, read `tests/features/fixtures/assets/workspace/project/notes.txt`, and search it for `Notes`.
* Model requests both commands, a read, and a grep.
* Both commands start before either finishes.
* User sees both command results, the completed read, and the grep result.
* Model receives all four results and responds.

### 12. User interrupts concurrent tools
* User asks the model to run `sleep 10; printf first-marker` and `sleep 12; printf second-marker`, read `tests/features/fixtures/assets/workspace/project/notes.txt`, and search it for `Notes`.
* Model requests both commands, a read, and a grep.
* User sees the completed read and the grep result while both commands are running.
* User presses Esc.
* Both commands stop.
* User sees the completed read and an interruption result for each command.
* User sends another message.
* Model receives the read, grep, and both interruption results.

### 13. User receives concurrent results when a tool fails
* User enables `bash` and `read`, but not `grep`.
* User asks the model to run `sleep 2; printf first-marker` and `sleep 3; printf second-marker`, read `tests/features/fixtures/assets/workspace/project/notes.txt`, and search it for `Notes`.
* Model requests both commands, a read, and a grep.
* User sees the successful results and the unavailable tool result.
* Model receives all four results.
