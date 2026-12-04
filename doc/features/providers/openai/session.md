# OpenAI session

## Requirements

* User can chat with configured OpenAI models, receive streamed responses, and use tools.
* OpenAI retains the context of earlier reasoning when the user continues a conversation.
* OpenAI can reuse cached conversation context within a session, including after the user resumes it.
* Separate sessions have separate cache identities.

## User scenarios

### 1. User chats with the default OpenAI model

* User has logged in to OpenAI and starts Shodan with `--provider openai`.
* User sees `openai gpt-6.1-terra high` in the status panel.
* User sends a message and sees the response stream.
* User sends another message and receives a response that continues the conversation.

### 2. User cycles to Luna

* User has logged in to OpenAI and starts Shodan with `--provider openai`.
* User presses ctrl+space.
* User sees `openai gpt-6-luna max` in the status panel.
* User sends a message and receives a response using thinking level `max`.

### 3. User uses a tool with OpenAI

* User starts an OpenAI session and asks Shodan to read `greeting.txt`.
* The model requests the file and receives its contents.
* User sees the tool call and can open its result, followed by the model response.

### 4. User watches OpenAI thinking

* User sends a message to an OpenAI model with thinking enabled.
* User sees the model's thinking stream before its response.

### 5. User views OpenAI usage

* User sends a message to OpenAI and receives a response with token usage and cache hits.
* User sees the updated token counts and cache hit percentage in the status panel.

### 6. User continues after OpenAI thinking

* User receives an OpenAI response with thinking.
* User sends a follow-up message.
* OpenAI receives the earlier reasoning context and responds to the follow-up.

### 7. User continues OpenAI conversation with a tool

* User asks OpenAI to read a file and sends a follow-up message.
* OpenAI receives the same session identity for the initial request, tool result and follow-up.

### 8. User resumes OpenAI conversation

* User sends a message, closes Shodan and resumes the session.
* OpenAI receives the same session identity when the user continues the conversation.

### 9. User starts separate OpenAI sessions

* User starts two separate OpenAI sessions and sends a message in each.
* OpenAI receives a different session identity for each session.

### 10. User aborts a running command

* User asks OpenAI to run a long-running command.
* While the command runs, user presses Esc.
* User sees `The tool call was interrupted. Side effects are unknown.` and the command stops running.
* User resumes the session and sees the interruption result.
* User sends a follow-up message.
* OpenAI receives the command and the interruption result with the earlier response context.
