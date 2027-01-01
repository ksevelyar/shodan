# Embedded agent

## Requirements

* An embedding program can submit a message and receive the completed response without loading Shodan configuration files.
* An embedding program receives an error for an invalid tool selection.

## User scenarios

### 1. Developer submits a message to an embedded agent

* A developer configures an agent with a provider, a system prompt, the read tool, and explicit state and working directories.
* The developer submits a message. The model receives the system prompt, and the developer receives its completed response.
* The agent exits when requested.
* The agent does not create Shodan settings or system-prompt files.

### 2. Developer selects an unknown tool

* A developer configures an embedded agent with an unknown tool.
* The agent reports the unknown tool.
