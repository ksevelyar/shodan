# OpenAI authentication

## Requirements

* User can log in to OpenAI with `shdn login openai` using a ChatGPT subscription.
* User cannot combine login with `--session`.
* Shodan displays the authorization URL and login instructions in the conversation area.
* Shodan copies the authorization URL to the clipboard when possible and confirms when it succeeds.
* User can complete login through a browser callback or by entering the final redirect URL in the message input.
* User sees login errors in the conversation area.
* After a recoverable login error, user can continue the same login attempt.
* After successful login, user sees the normal chat view.
* User can cancel login with Escape and return to the normal chat view.
* OpenAI credentials are stored in `~/.shodan/openai/authentication.json` with restricted permissions and reused in later sessions.
* Shodan refreshes expired credentials when possible.
* User sees an actionable error when authentication fails.
* Shodan verifies the identity returned by OpenAI before saving login credentials.
* Login selects OpenAI and its configured default model for the current session.
* OpenAI receives the same [host identifier](https://developers.openai.com/siwc/token-sharing-open-source#a-client-vs-an-agent-host) on every login from the same installation.
* When OpenAI is not configured, login selects its initial default model.
* First login adds OpenAI to the provider configuration without changing the default provider.
* The initial OpenAI model list contains `gpt-6.1-terra` with thinking level `high`, followed by `gpt-6-luna` with thinking level `max`.
* The initial default OpenAI model is `gpt-6.1-terra`.
* Subsequent logins preserve the existing OpenAI provider configuration and update credentials.

## User scenarios

### 1. User logs in to OpenAI

* User starts with the default llama configuration and runs `shdn login openai`.
* Shodan displays an OpenAI authorization URL in the conversation area and copies it to the clipboard.
* User sees `openai gpt-6.1-terra high` in the status panel.
* Below the URL, user sees `Complete sign-in on this machine, or paste the redirect URL below and press Enter. The authorization URL was copied to your clipboard.`
* User opens the URL in a browser on the same machine, signs in to ChatGPT, and authorizes Shodan.
* The browser redirects to Shodan's local callback.
* Shodan opens the normal chat view.
* Shodan saves credentials in `~/.shodan/openai/authentication.json`.
* Shodan adds OpenAI with `gpt-6.1-terra` and `gpt-6-luna` to `~/.shodan/settings.json`.
* OpenAI uses `gpt-6.1-terra` as its default model.
* User sees `openai gpt-6.1-terra high` in the status panel and can send a message.
* The default provider remains `llama`.

### 2. User logs in to OpenAI on a headless machine

* User runs `shdn login openai` on a headless machine without clipboard access.
* Shodan displays an OpenAI authorization URL in the conversation area.
* User sees `Complete sign-in on this machine, or paste the redirect URL below and press Enter.`
* User opens the URL in a browser on another device, signs in to ChatGPT, and authorizes Shodan.
* User copies the final redirect URL from the browser, pastes it into the message input, and presses Enter.
* Shodan saves the credentials, adds the OpenAI provider, and opens the normal chat view.
* User sees `openai gpt-6.1-terra high` in the status panel and can send a message.

### 3. User logs in again

* User has an OpenAI provider configuration with `gpt-6-luna` as the default model and thinking level `max`.
* User runs `shdn login openai`.
* User sees `openai gpt-6-luna max` in the status panel.
* User completes login.
* Shodan updates the credentials and preserves the OpenAI provider configuration.
* User sees `openai gpt-6-luna max` in the status panel and can send a message.
* The configured default provider remains unchanged.

### 4. User continues with refreshed credentials

* User has expired OpenAI credentials that can be refreshed.
* User starts an OpenAI session and sends a message.
* Shodan refreshes and saves the credentials.
* User receives a response.

### 5. User sees an authentication error

* User starts an OpenAI session with credentials that cannot be refreshed.
* User sees an error directing them to run `shdn login openai`.

### 6. User sees a login error

* User runs `shdn login openai` and authorization fails.
* User sees the authorization error in the conversation area.
* The current provider and model remain selected.

### 7. User starts OpenAI login with the initial model

* User starts with the default llama configuration and runs `shdn login openai`.
* User sees `openai gpt-6.1-terra high` in the status panel.

### 8. User starts OpenAI login with a configured model

* User configures OpenAI with `gpt-6-luna` as its default model and thinking level `max`.
* User runs `shdn login openai`.
* User sees `openai gpt-6-luna max` in the status panel.

### 9. User corrects a redirect URL

* User runs `shdn login openai`.
* User enters an invalid redirect URL and sees an error.
* User enters the valid redirect URL.
* Shodan completes login and opens the normal chat view.

### 10. User completes login after an invalid redirect URL

* User runs `shdn login openai`.
* User enters an invalid redirect URL and sees an error.
* User completes authorization through the browser callback.
* Shodan completes login and opens the normal chat view.

### 11. User sees an unavailable callback error

* User runs `shdn login openai` while the callback port is unavailable.
* User sees the callback error in the conversation area.

### 12. User continues login after invalid redirect URL

* User runs `shdn login openai`.
* User enters an invalid redirect URL and sees an error.
* User enters an authorization denial URL and sees the authorization error.

### 13. User receives callback after invalid redirect URL

* User runs `shdn login openai`.
* User enters an invalid redirect URL and sees an error.
* User receives an authorization denial through the browser callback and sees the authorization error.

### 14. User sees an invalid OpenAI identity

* User authorizes an OpenAI login.
* OpenAI returns an identity that cannot be verified.
* User sees an authentication error and can start login again.

### 15. User starts OpenAI login again

* User starts OpenAI login twice on the same installation.
* Both authorization requests identify the same installation.
* Shodan preserves the configured settings.

### 16. User combines login with a session

* User runs `shdn login openai --session 0`.
* User sees an error that login cannot be combined with `--session`.

### 17. User cancels login

* User runs `shdn login openai` and sees the authorization URL.
* User presses Escape.
* Shodan stops the login callback and opens the normal chat view.
* The OpenAI provider and model remain selected.
