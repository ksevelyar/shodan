# Session recording

## Requirements

* User can record provider requests and responses with `--record`.
* User can inspect each session's recordings separately and in request order.
* User can identify the response to each recorded request.
* User can resume recording a session without losing previous recordings.
* User sees an error when recording fails.

## User scenarios

### 1. User records OpenAI requests and responses

* User submits a prompt with OpenAI and `--record`.
* The model calls a tool before responding.
* Shodan saves both requests and their responses in request order under the session directory.
* Each request recording matches the request received by the provider.

### 2. User records llama request and response

* User submits a prompt with llama and `--record`.
* Shodan saves the request and its response under the session directory.
* The request recording matches the request received by the provider.

### 3. User resumes a recorded session

* User records a session and resumes it with `--record`.
* Shodan saves new requests and responses after the existing recordings.

### 4. User records a provider error response

* User submits a prompt with `--record`.
* The provider returns an error response.
* Shodan saves the request and the provider's error response under the session directory.

## Recording

```text
~/.shodan/recordings/<session-id>/
  openai/v1-responses/
    0001.request.json
    0001.response.txt
  llama.cpp/v1-chat-completions/
    0002.request.json
    0002.response.txt
  mcp/blender/
    <connection-id>.jsonl
```
