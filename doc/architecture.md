# Architecture
economy of complexity is main goal, each moving part should be justified

## Module boundaries

`main.rs` is a small orchestrator that assembles and starts the application. Application logic belongs in modules.

Each first-level module groups a cohesive area of responsibility and provides a clear interface to other first-level modules. A module may implement behavior itself or delegate to nested modules.

First-level modules communicate through each other's interfaces rather than depending on internal modules. These interfaces are module facades; they are not necessarily part of the library's public API.

## Libraries
* Ratatui for layout and drawing.
* Crossterm for terminal input and events.
* Tokio for asynchronous tasks and channels.
* Reqwest for streaming HTTP requests.
* Serde and serde_json for request and response data.

## Event flow
The event loop owns application state and rendering. Background tasks send model and tool events to the event loop through a channel. The event loop updates conversation history, starts tool execution and model requests, and redraws the interface. Turn identifiers distinguish current events from events queued before cancellation.
