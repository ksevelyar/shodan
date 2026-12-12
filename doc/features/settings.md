# Settings

## Requirements

* Shodan creates `~/.shodan` on startup when needed.
* Shodan creates `~/.shodan/settings.json` when it does not exist.
* Shodan preserves existing settings.
* User configures named MCP servers and their commands in `~/.shodan/settings.json`.
* Each configured provider defines its available models, their cycling order, and its default model.
* Models with a configured thinking level use that level for responses.
* A model or system prompt can have a shortcut with one Alt or Ctrl modifier and one lowercase ASCII letter or digit.
* Shortcuts are unique across models and prompts and cannot conflict with reserved controls or terminal key encodings.
* User sees an actionable error when a shortcut is invalid, reserved, or duplicated.
* User sees an actionable error when the settings file is invalid.

## User scenarios

### 1. User starts Shodan for the first time

* User has no `~/.shodan` directory.
* User starts Shodan with Inkling-2-Mini-UD-IQ3_XXS available on the llama router.
* Shodan creates `~/.shodan/settings.json` with llama as the default provider and Inkling-2-Mini-UD-IQ3_XXS as its default and only model.
* User sees `llama Inkling-2-Mini-UD-IQ3_XXS low` in the status panel.

### 2. User starts with an existing Shodan directory

* User has a `~/.shodan` directory without `settings.json`.
* User starts Shodan with Inkling-2-Mini-UD-IQ3_XXS available on the llama router.
* Shodan creates the default provider configuration and selects Inkling-2-Mini-UD-IQ3_XXS.

### 3. User starts with existing settings

* User has an existing `~/.shodan/settings.json`.
* User starts Shodan.
* Shodan preserves the settings file.

### 4. User starts with invalid configuration

* User starts Shodan with an invalid `~/.shodan/settings.json`.
* User sees an error identifying the configuration file.

### 5. User starts with an invalid model shortcut

* User configures a model with shortcut `ctrl+10`.
* User starts Shodan.
* User sees an error identifying the model and invalid shortcut.

### 6. User starts with a duplicated model shortcut

* User assigns `ctrl+1` to an OpenAI model and a llama model.
* User starts Shodan.
* User sees an error identifying the shortcut and both models.

### 7. User starts with an existing provider configuration

* User has configured OpenAI as the default provider and removed llama from `~/.shodan/settings.json`.
* User starts Shodan.
* Shodan uses the configured OpenAI default model and preserves the provider configuration.

### 8. User chats with Inkling at its configured thinking level

* User starts Shodan with Inkling-2-Mini-UD-IQ3_XXS configured at thinking level `low`.
* User sends a message.
* The model receives the request with thinking level `low` and responds.

### 9. User starts with a shortcut assigned to a model and a prompt

* User assigns `alt+b` to a model and a system prompt.
* User starts Shodan.
* User sees an error identifying the shortcut, model, and prompt.

### 10. User assigns a shortcut reserved for exit

* User assigns `ctrl+c` to a model.
* User starts Shodan.
* User sees an error explaining that Ctrl+C is reserved for exit.
