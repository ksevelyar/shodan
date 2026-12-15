# OpenAI error handling

## Requirements

* User sees OpenAI request errors with the provider's explanation when available.
* Shodan retries recoverable OpenAI request failures up to five times, waiting 4, 6, 8, 10, and 12 seconds between attempts.
* OpenAI server overloads, temporary ChatGPT user unavailability, connection failures, response-read failures, responses that end before completion, and responses that stop making progress for two minutes are recoverable. Keepalives do not count as response progress.
* Before each retry, user sees an application error containing the provider's message, Shodan's delay, the retry number and the provider's requested delay when available.
* Shodan uses its own retry schedule when the provider requests a different delay.
* Retry errors remain in conversation history, including after a session is restored, but are not included in messages sent to the provider.
* Retries preserve completed model responses, tool calls and tool results in conversation history and in subsequent requests.
* Partial output and thinking from failed attempts remain visible while a retry is pending. When a retry succeeds, they are removed, and the successful response appears after the retry errors.
* Failed attempts do not run tool calls.
* User can cancel a retry while waiting.
* After five retries fail, user sees `Request failed after 5 retries` and the last provider error.
* Quota and billing errors are shown without retrying.

## User scenarios

### 1. User recovers from OpenAI server overload

* User sends a message to OpenAI.
* OpenAI reports `server_is_overloaded` with the message `Our servers are currently overloaded. Please try again later.` and requests a 353-second delay.
* User sees `Request failed: Our servers are currently overloaded. Please try again later. Provider requested a 353-second delay. Retrying in 4 seconds (retry 1 of 5).`
* After 4 seconds, Shodan retries. OpenAI reports `server_is_overloaded` again.
* User sees another retry error, this time for retry 2 of 5 after 6 seconds.
* The second retry succeeds.
* User sees both retry errors followed by the successful response.
* User sends a follow-up message.
* OpenAI receives the conversation without the retry errors and responds.

### 2. User sees overload retries exhausted

* User sends a message to OpenAI.
* OpenAI reports `server_is_overloaded` on the initial request and on each of five retries.
* User sees an error for each scheduled retry.
* After the final failure, user sees `Request failed after 5 retries` and the last OpenAI error.
* User sends another message and receives a response.

### 3. User cancels an overload retry

* User sends a message to OpenAI.
* OpenAI reports `server_is_overloaded`, and user sees the scheduled retry error.
* Before the wait ends, user presses Esc.
* User sees `Request was aborted`.
* User sends another message and receives a response.

### 4. User sees an OpenAI quota error

* User sends a message to OpenAI.
* OpenAI reports an exhausted quota error.
* User sees `Request failed` and the provider's explanation.
* User sends another message after addressing the quota and receives a response.

### 5. User sees an OpenAI billing error

* User sends a message to OpenAI.
* OpenAI reports that the account's billing limit has been reached.
* User sees `Request failed` and the provider's explanation.
* User sends another message after addressing billing and receives a response.

### 6. User sees an OpenAI bad request explanation

* User sends a message to OpenAI.
* OpenAI rejects the request with `Bad Request`.
* User sees `Request failed: Bad Request`.

### 7. User recovers from overload after a completed tool

* User asks OpenAI to read a file.
* OpenAI receives the file contents, then reports `server_is_overloaded`.
* Shodan retries and user receives a response.
* User resumes the session and sees the retry error.
* User sends a follow-up message.
* OpenAI receives the completed tool call and result.

### 8. User resumes a session during an overload retry

* OpenAI reports `server_is_overloaded` and user sees the scheduled retry error.
* User exits before the retry and resumes the session.
* User sees the retry error and sends another message.
* OpenAI receives the conversation without the retry error.

### 9. Interrupted response is retried

* User sends a message to OpenAI.
* The connection fails while Shodan reads the response.
* User sees the failure and the scheduled retry.
* Shodan retries the same request, and the user sees the successful response.

### 10. Failed proxy request is retried

* User configures OpenAI to use a proxy and sends a message.
* The proxy connection fails.
* User sees the failure and the scheduled retry.
* Shodan retries through the proxy, and the user sees the successful response.

### 11. User recovers from a prematurely ended response

* User sends a message to OpenAI.
* OpenAI's response ends before it is complete.
* User sees the failure and the scheduled retry.
* Shodan retries the same request, and the user sees the successful response.

### 12. User recovers from a stalled response

* User sends a message to OpenAI.
* OpenAI streams thinking, then stops making response progress while continuing to send keepalives.
* User sees the thinking, followed by a stalled-response error and the scheduled retry.
* Shodan retries the same request, and the user sees the successful response.

### 13. User receives a slow response that continues making progress

* User sends a message to OpenAI.
* OpenAI streams a response over more than two minutes, with less than two minutes between response updates.
* User sees the complete response without a stalled-response error or retry.

### 14. User receives a slow tool call that continues making progress

* User asks OpenAI to use a tool.
* OpenAI streams the tool call over more than two minutes, with less than two minutes between updates.
* Shodan runs the tool and the user sees the response without a stalled-response error or retry.

### 15. User recovers from temporary ChatGPT user unavailability

* User sends a message to OpenAI.
* OpenAI reports that the ChatGPT user is temporarily unavailable.
* User sees the provider's explanation and the scheduled retry.
* After 4 seconds, Shodan retries the same request and user sees the successful response.
