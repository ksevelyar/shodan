# Model selection

## Requirements

* User can select the initial provider and model with CLI arguments.
* A selected provider uses its configured default model unless the user selects a model.
* User can cycle through the selected provider's configured models with ctrl+space.
* User can select a model with its configured hotkey.
* Selecting a model by hotkey also selects its provider.
* User sees the selected provider and model in the status panel.
* Model selection affects the next user message without changing a response in progress, including its tool calls.
* User sees a new model selection while a response is in progress.
* User retains the conversation when selecting another model or provider.
* Selecting another model or provider retains the conversation but not earlier reasoning.
* Resuming a session selects the last-used provider and model.
* User sees an actionable error when the selected provider or model cannot be used.

## User scenarios

### 1. User selects a provider

* User configures OpenAI with `gpt-6.1-terra` as its default model.
* User starts Shodan with `--provider openai`.
* User sees `openai gpt-6.1-terra high` in the status panel.

### 2. User selects a model

* User configures OpenAI with `gpt-6.1-terra` and `gpt-6-luna`.
* User starts Shodan with `--provider openai --model gpt-6-luna`.
* User sees `openai gpt-6-luna max` in the status panel.

### 3. User cycles through configured models

* User configures inkling2-code followed by Qwen3.8-27B-UD-IQ4_XS for llama.
* User starts Shodan with Inkling selected and presses ctrl+space.
* User sees Qwen in the status panel.
* User sends a message and receives a response from Qwen.
* User presses ctrl+space again and sees Inkling in the status panel.

### 4. User selects a model by hotkey

* User assigns `ctrl+1` to `gpt-6.1-terra` and `ctrl+i` to `gpt-6-luna`.
* User starts Shodan with `gpt-6.1-terra` selected and presses ctrl+i.
* User sees `gpt-6-luna` in the status panel.
* User sends a message and receives a response from `gpt-6-luna`.

### 5. User selects a model from another provider

* User assigns `ctrl+1` to `gpt-6.1-terra` in OpenAI and `ctrl+3` to inkling2-code in llama.
* User starts Shodan with `gpt-6.1-terra` selected and has a conversation.
* User presses ctrl+3.
* User sees llama and inkling2-code in the status panel.
* User sends a follow-up message.
* Inkling receives the previous conversation without the earlier reasoning.

### 6. User selects a model while a response is in progress

* User sends a message to a configured model.
* While the response is in progress, user selects another model with its hotkey and sees the new selection.
* The original model calls a tool and receives its result.
* The response finishes with the original provider and model.
* User sends another message.
* The selected provider and model receive the new message.

### 7. User cycles models while a response is in progress

* User sends a message to a configured model.
* While the response is in progress, user presses ctrl+space.
* The response finishes with the original model.
* User sends another message.
* The next configured model receives the new message.

### 8. User selects an unavailable provider

* User starts Shodan with a provider that is not configured.
* User sees an error identifying the provider.

### 9. User selects an unavailable model

* User starts Shodan with a model that is not configured for the selected provider.
* User sees an error identifying the model.

### 10. User cycles through configured OpenAI models

* User configures `gpt-6.1-terra` followed by `gpt-6-luna`, with `gpt-6.1-terra` as the default.
* User starts Shodan with OpenAI selected and presses ctrl+space.
* User sees `openai gpt-6-luna max` in the status panel.
* User presses ctrl+space again and sees `openai gpt-6.1-terra high`.

### 11. User resumes a session after sending a message to another provider

* User has an existing session whose last message used a model from another provider.
* User resumes the session.
* User sees the conversation and the last-used provider and model.

