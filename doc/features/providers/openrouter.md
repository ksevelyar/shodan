# OpenRouter

## Requirements

* User can chat with configured OpenRouter models selected by slug, receive streamed responses, and use tools.
* OpenRouter authentication uses the configured `api_key`, or `OPENROUTER_API_KEY` when no key is configured.
* User sees OpenRouter errors with the provider's explanation when available.
* Responses that end before completion or stop making progress for two minutes are retried. Keepalives do not count as response progress.
* OpenRouter billing statistics show the actual charge returned by OpenRouter, not an estimate.
* OpenRouter retains the context of earlier reasoning when the user continues a conversation with the same model.

## User scenarios

### 1. User chats with an OpenRouter model

* User configures `z-ai/glm-5.3-flash` as the default OpenRouter model and sets `OPENROUTER_API_KEY`.
* User starts Shodan with `--provider openrouter`.
* User sees `openrouter z-ai/glm-5.3-flash` in the status panel.
* User sends `My project is called Lighthouse.` and sees the response stream.
* User sends `What is my project called?` and sees a response containing `Lighthouse`.

### 2. User selects a model by slug

* User configures `anthropic/claude-opus-5.5` as an OpenRouter model.
* User starts Shodan with `--provider openrouter --model anthropic/claude-opus-5.5`.
* User sees `openrouter anthropic/claude-opus-5.5` in the status panel.
* User sends a message and receives a response from the selected model.

### 3. User uses a tool with OpenRouter

* User starts an OpenRouter session with `z-ai/glm-5.3-flash`.
* `greeting.txt` contains `Hello, Shodan!`.
* User asks Shodan to read `greeting.txt` and show its contents.
* User sees the read tool call and a response containing `Hello, Shodan!`.

### 4. User sees a missing API key error

* User unsets `OPENROUTER_API_KEY`.
* User runs `shodan --provider openrouter --prompt "Say hello."`
* User sees an error directing them to set `OPENROUTER_API_KEY`.
* Shodan exits with an error.

### 5. User sees an authentication error

* User sets `OPENROUTER_API_KEY` to an invalid key and starts an OpenRouter session.
* User sends a message.
* OpenRouter rejects the request with an authentication error.
* User sees `Request failed` and OpenRouter's explanation.

### 6. User sees an insufficient credits error

* User starts an OpenRouter session with an account that has insufficient credits.
* User sends a message.
* OpenRouter rejects the request with an insufficient credits error.
* User sees `Request failed` and OpenRouter's explanation.

### 7. User views OpenRouter billing

* User configures an OpenRouter API key.
* User starts an OpenRouter session with `z-ai/glm-5.3-flash` and asks for an explanation of Rust ownership, borrowing, lifetimes, and error handling.
* OpenRouter responds and reports a charge of `$0.00119148`.
* User sees `$0.001` in the status panel.

### 8. User restores OpenRouter billing

* User starts an OpenRouter session, sends a message, and receives a response with a reported charge of `$0.0000238`.
* User exits Shodan and resumes the session with `--session 0`.
* User sees `$0.000` after `CX`.
* User starts a new session and sees no charge from the previous session.

### 9. User connects to OpenRouter through a proxy

* User configures OpenRouter to use `socks5h://127.0.0.1:2081`.
* User starts an OpenRouter session and sends a message.
* The request reaches OpenRouter through the proxy.
* User receives a response.

### 10. User sees an OpenRouter proxy error

* User configures OpenRouter to use `socks5h://127.0.0.1:2081`, where no proxy is listening.
* User starts an OpenRouter session and sends a message.
* User sees an error identifying the proxy connection failure.

### 11. User sees reason for incomplete OpenRouter response

* User asks `z-ai/glm-5.3-flash` for a detailed explanation of Rust ownership.
* OpenRouter stops the response because it reached `max_output_tokens`.
* User sees the reason the response did not complete.

### 12. User recovers from a prematurely ended OpenRouter response

* User sends a message to OpenRouter.
* OpenRouter's response ends before it is complete.
* User sees the failure and the scheduled retry.
* Shodan retries the same request, and the user sees the successful response.

### 13. User continues after OpenRouter thinking

* User receives an OpenRouter response with thinking.
* User sends a follow-up message to the same model.
* OpenRouter receives the earlier reasoning context and responds to the follow-up.
