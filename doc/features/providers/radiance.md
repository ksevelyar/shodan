# Radiance provider

## Requirements

* User can chat with a configured local Radiance server and select a configured model.
* User sees the selected provider and model before sending a message.
* User receives streamed responses and can use tools.
* User sees context usage relative to the selected model's context limit when Radiance reports that limit.
* User can resume a conversation after completed tool calls and continue using their results.
* Radiance retains the context of earlier reasoning when the user continues a conversation with the same model.
* User sees Radiance request errors with the server's explanation when available.
* User can select a Radiance model with its configured hotkey.

## User scenarios

### 1. User chats with a Radiance model

* User configures Radiance at the server address with `inkling2-code` as a model.
* User starts Shodan with `--provider radiance --model inkling2-code`.
* User sees `radiance inkling2-code` in the status panel.
* User sends a message and receives a streamed response.
* Radiance reports a context limit of 131072 tokens and the user sees context usage relative to that limit.

### 2. User continues after Radiance thinking

* User receives a Radiance response with thinking.
* User sends a follow-up message to the same model.
* Radiance receives the earlier reasoning context and responds to the follow-up.

### 3. User resumes a Radiance conversation with a tool result

* User asks a Radiance model to read a file and receives an answer.
* User exits Shodan and resumes the session.
* User asks about the file and receives an answer based on the earlier tool result.

### 4. User sees a Radiance request error

* User starts a Radiance session with a model that the server does not serve.
* User sends a message.
* User sees the server's explanation that the model is not served.

### 5. User switches to a Radiance model with a hotkey

* User configures `inkling2-code` for Radiance with hotkey `ctrl+1`.
* User starts a llama session and presses Ctrl+1.
* User sees `radiance inkling2-code` in the status panel.
* User sends a message and receives a response from Radiance.
