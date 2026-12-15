# Architecture

## Module boundaries
`main.rs` is a tiny wrapper. Application logic belongs in modules.

Each first-level module groups a cohesive area of responsibility and provides a clear interface to other first-level modules. A module may implement behavior itself or delegate to nested modules.

First-level modules communicate through each other's interfaces rather than depending on internal modules. These interfaces are module facades.

First level modules should make their flow flat, semantic and visible, tell a story.
