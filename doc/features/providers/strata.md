# Strata provider

## Requirements

* User can chat with a configured Strata server and select a configured model.
* User sees the selected provider and model before sending a message.
* User receives streamed responses and can use tools.
* User sees context usage relative to the selected model's context limit when Strata reports that limit.
* Strata retains the context of earlier reasoning when the user continues a conversation with the same model.
* User sees Strata request errors with the server's explanation when available.
* User can select a Strata model with its configured hotkey.

## User scenarios

### 1. A user chats with a Strata model

* The user configures Strata with `muse-glimmer-1.5`.
* The user starts Shodan with `--provider strata` and sees the provider and model in the status panel.
* The user sends a message and sees the response as it streams.
* Strata reports a context limit of 131,072 tokens, and the user sees context usage relative to that limit.

### 2. A user continues a conversation after Strata has reasoned

* The user receives a response that includes Strata's reasoning.
* The user sends a follow-up message to the same model.
* Strata receives the earlier reasoning as part of the conversation and responds to the follow-up.

### 3. A user switches to a Strata model with a hotkey

* The user configures `muse-glimmer-1.5` with the hotkey Ctrl+1.
* The user starts a session with another provider and presses Ctrl+1.
* The status panel changes to `strata muse-glimmer-1.5`.
* The user sends a message and receives a response from Strata.

### 4. A user sees a Strata request error

* The user selects a Strata catalog model that the server is not serving and sends a message.
* The user sees the server's explanation that the model is not loaded.
