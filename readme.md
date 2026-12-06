# shdn [![CI](https://github.com/ksevelyar/shodan/actions/workflows/ci.yml/badge.svg)](https://github.com/ksevelyar/shodan/actions/workflows/ci.yml)

![](doc/shodan-1.png)
![](doc/shodan-2.png)

shdn is a console agent built around switchable system prompts and efficient token use.

## Installation

```sh
cargo install shdn --bin shdn
```

The `--bin` option installs the application without the test-only mock MCP server. shdn stores its state in `~/.shodan`.

[System prompts](doc/configuration.md#system-prompts) live in `~/.shodan/system-prompts`. Each prompt defines its own instructions, built-in tools, and MCP servers. To switch prompts, ask the model for a handoff, then press Tab. shdn starts a new session with the next prompt and copies the model’s last response into the input. Press Ctrl+E to edit the handoff in the editor specified by `$EDITOR`.

For example, a `blender.md` prompt can enable the Blender MCP server and include Blender-specific instructions. The Blender MCP server alone can add 10 tool descriptions to each request. Keeping them in a dedicated prompt avoids sending them in other sessions.

A `read.md` prompt can provide read-only instructions and a smaller set of tools for exploring a project.

For transparency, shdn displays the combined system prompt as the first message in the conversation.

## Token-efficient tools

shdn's built-in tools also help limit the amount of text sent to the model:

* `fetch` converts HTML to Markdown, omitting page elements such as scripts and styles while keeping links inline. This can substantially reduce the tokens needed to read a page compared with its raw HTML body.
* `grep` limits long matching lines to an excerpt around the match. This keeps searches through files with very long lines, such as test fixtures, from filling the context with irrelevant text.

## Documentation
* [Configuration](doc/configuration.md)
* [Command line](doc/command-line.md)
* [Contributing](doc/contributing.md)
* [Architecture](doc/architecture.md)
* [Features](doc/features/)
