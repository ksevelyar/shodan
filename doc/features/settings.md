# Settings

## Requirements

* Shodan creates `~/.shodan` on startup when needed.
* Shodan creates `~/.shodan/settings.json` when it does not exist.
* Shodan preserves existing settings.
* User configures named MCP servers and their commands in `~/.shodan/settings.json`.
* Each configured provider defines its available models, their cycling order, and its default model.
* Models with a configured thinking level use that level for responses.
* A configured model can have an integer slot from 0 through 9.
* Each assigned model slot is unique across configured providers.
* User sees an actionable error when a model slot is invalid or duplicated.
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

### 5. User starts with a model slot outside the supported range

* User configures a model with slot 10.
* User starts Shodan.
* User sees an error identifying the invalid slot.

### 6. User starts with a duplicated model slot

* User assigns slot 1 to an OpenAI model and a llama model.
* User starts Shodan.
* User sees an error identifying the duplicated slot.

### 7. User starts with an existing provider configuration

* User has configured OpenAI as the default provider and removed llama from `~/.shodan/settings.json`.
* User starts Shodan.
* Shodan uses the configured OpenAI default model and preserves the provider configuration.

### 8. User chats with Inkling at its configured thinking level

* User starts Shodan with Inkling-2-Mini-UD-IQ3_XXS configured at thinking level `low`.
* User sends a message.
* The model receives the request with thinking level `low` and responds.

### 9. User starts with a model slot configured as text

* User configures `gpt-6.1-terra` for OpenAI with slot `"1"`.
* User starts Shodan.
* User sees an error identifying the settings file, provider, model, invalid value, and expected slot range.

### 10. User starts with a fractional model slot

* User configures Inkling-2-Mini-UD-IQ3_XXS for llama with slot `1.5`.
* User starts Shodan.
* User sees an error identifying the settings file, provider, model, invalid value, and expected slot range.
