# Bottom panel

## Requirements
* A status panel appears at the bottom of the console.
* The left side displays the total sent tokens, received tokens, and cache hits.
* The center displays the response time and a spinner while a response is in progress. The session total is displayed in whole minutes without seconds when it reaches at least one minute.
* The right side displays the provider, model name, and thinking level.
* Cache hits are displayed as a percentage rounded to the nearest whole number.
* The accumulated session cost is displayed in dollars, rounded to three decimal places.

## User scenarios

### 1. User views response time
* User sends a message and sees an animated spinner and `0s` in the center.
* After 5 seconds, user sees the spinner and `5s`.
* User receives the response after 5.2 seconds and sees `⌛5s` in the center.
* User sends another message.
* While the session total is less than one minute, user sees no session total.
* After 1 minute and 12 seconds, user sees `1m`, the spinner, and `1m12s`.
* User receives the response and sees `1m ⌛1m12s`.

### 2. Bottom panel stays visible while scrolling
* User receives a response longer than the conversation area.
* User presses Page Up and sees an earlier part of the conversation.
* The bottom panel remains visible with the same statistics.

### 3. User views the thinking level
* User starts a session with Qwen3.8-27B-UD-IQ4_XS.
* User sees `llama Qwen3.8-27B-UD-IQ4_XS low` on the right of the bottom panel.

### 4. User restores session statistics
* User starts Shodan with Inkling unloaded on the llama server. Inkling's context budget is 65,536 tokens.
* User has an existing session with a response reporting 51 prompt tokens, 32 cached input tokens, and 722 completion tokens.
* User restores the session and sees the response time and `↑19 ↓722 CH63%`.
* User sends a message and receives a response reporting 533 prompt tokens, including 47 cached input tokens, and 788 completion tokens.
* User sees `↑505 ↓1k CH14% CX2%/65k`.

### 5. User chats without context metadata
* User receives a response from a model whose context budget is unavailable.
* User sees the session token statistics.
