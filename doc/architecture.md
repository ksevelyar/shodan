# Architecture

## Module boundaries
Each first-level module groups a cohesive area of responsibility and provides a clear interface to other first-level modules. A module may implement behavior itself or delegate to nested modules.

First-level modules communicate through each other's interfaces rather than depending on internal modules. These interfaces are module facades.

First level modules should make their flow flat, semantic and visible, tell a story.

## Interactive application
The TUI owns terminal input, drawing, and interface state. It interprets terminal input and sends user experience events to the application.

The agent owns the session and coordinates provider and tool work. It sends incremental updates to its caller and continues processing events while the TUI draws.

The CLI application, TUI application, and embedded callers configure and run the same agent. The CLI application runs a single prompt without creating terminal resources. The runnable applications load Shodan configuration; an embedded caller supplies its configuration directly.
