# Embedded agent

## Requirements

* An embedding program can submit a message and receive the completed response without loading Shodan configuration files.
* An embedding program receives an error for an invalid tool selection.
* An embedding program can submit text and images in one turn.
* An embedding program is informed when a submission is rejected.

## User scenarios

### 1. Developer submits a message to an embedded agent

* A developer configures an agent with a provider, a system prompt, the read tool, and explicit state and working directories.
* The developer submits a message. The model receives the system prompt, and the developer receives its completed response.
* The agent exits when requested.
* The agent does not create Shodan settings or system-prompt files.

### 2. Developer selects an unknown tool

* A developer configures an embedded agent with an unknown tool.
* The agent reports the unknown tool.

### 3. Developer submits an image to an embedded agent

* A developer configures an embedded agent with an image-capable llama model.
* The developer submits a question about buildings and motorcycles together with the Akira image.
* The model receives the question and image in order, and the developer receives its completed response.

### 4. Developer corrects an invalid submission

* A developer submits an empty turn, an invalid image, and a system message as user input.
* The agent rejects each submission and remains available.
* The developer submits a valid message and receives a response.

### 5. Developer submits while a turn is active

* A developer submits a message and waits while the model responds.
* The developer submits another message before the first turn finishes.
* The agent rejects the second submission and completes the first turn.

### 6. User resumes a session containing an image

* A developer submits the Akira image to an embedded agent and completes the turn.
* The user resumes that session in Shodan and sends a message.
* The model receives the image from the earlier turn.
