# Library

## Requirements

* Embedded conversations are held in memory by default.
* An embedding program can submit text and images in one turn.
* An embedding program can start a fresh conversation with the same agent.
* An embedding program receives responses and errors from the agent.

## User scenarios

### 1. Developer tags images in independent conversations

* A developer configures an image-capable llama model for an in-memory conversation, without a working directory or tools.
* The developer submits the tagger's question and the Akira image.
* The model receives the question and image, and the developer receives `{"building": false, "motorcycle": true}`.
* The developer starts a new conversation with the same agent and submits the question and image again.
* The model receives exactly the new conversation's input, and the developer receives the tags again.
* The two conversations have different identities.

### 2. Developer selects an unknown tool

* A developer configures an embedded agent with an unknown tool.
* The agent reports the unknown tool.

### 3. Developer submits while a turn is active

* A developer submits a message and waits while the model responds.
* The developer submits another message before the first turn finishes.
* The agent rejects the second submission and completes the first turn.

### 4. User resumes a session containing an image

* A developer configures persistent conversations and `.` as the working directory.
* The developer submits the Akira image to the embedded agent and completes the turn.
* The user starts Shodan in that directory, resumes the session, and sends a message.
* The model receives the image from the earlier turn.
