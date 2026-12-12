# shdn [![CI](https://github.com/ksevelyar/shodan/actions/workflows/ci.yml/badge.svg)](https://github.com/ksevelyar/shodan/actions/workflows/ci.yml) [![crates.io](https://img.shields.io/crates/v/shdn.svg)](https://crates.io/crates/shdn)

![](doc/shodan-1.png)
![](doc/shodan-2.png)
![Help screen](doc/help.png)

A console agent built around switchable system prompts.

## System prompts
Each system prompt is a Markdown file in `~/.shodan/system-prompts`. For example, `code.md`:

```markdown
---
default: true
hotkey: "alt+c"
tools: [edit, bash, ls, read, grep, find, write, fetch]
mcp_servers: []
---

## Research
* Ask clarifying questions when requirements are unclear.
* Before changes, research the relevant source code and documentation. Propose an actionable plan with idiomatic solutions.
* Use uniquely numbered headers across top-level sections in the response. Use numbers for nested points, so the user can refer to each one.
* Use Nix to run missing dependencies: nix run nixpkgs#python3.

## Implement
* Do not add new comments, use semantic names instead.
* Do not introduce similarly named symbols, such as modules, functions, or types, that serve similar purposes.

## Review
Before finishing, review your changes for cognitive overhead and idiomacy, and report what you reviewed.
```

Each [system prompt](doc/configuration.md#system-prompts) specifies its instructions, built-in tools, and MCP servers. This keeps the tools and instructions relevant to the task instead of sending every tool description with every request.

For example, a `blender.md` prompt enables the Blender MCP server, adding 26 Blender tools, and includes Blender-specific instructions. A `read.md` prompt provides read-only instructions and a smaller set of tools for exploring a project.

To switch prompts, ask the model for a handoff, then press Tab. This starts a new session and places the handoff in the input field. Press [Ctrl+E](doc/hotkeys.md#input) to edit it in the editor specified by `$EDITOR`.

## Token-efficient tools
* `fetch` converts HTML to Markdown, omitting scripts and styles while keeping links inline. Large or binary responses are saved to temporary files.
* `grep` finds matches in long lines and truncates the text before and after each match.
* `read` limits text output and lets the model continue reading where it stopped.
* `bash` limits command output and saves the full output to a temporary log when truncated.

## CLI mode
Submit a single prompt and print the response:

```sh
shdn --system-prompt blank --tools read,grep --mcp blender \
  --provider llama --model Inkling-2-Mini-UD-IQ3_XXS \
  --prompt "find accidental complexity that is easy to remove and propose two options"
```

```text
Usage: shdn [OPTIONS]
       shdn login openai [OPTIONS]

Options:
  -h, --help                  Show help
  -v, --version               Show version
      --state <PATH>          Select the state directory (default: ~/.shodan)
      --provider <PROVIDER>   Select a configured provider
      --model <MODEL>         Select a configured model
      --prompt <PROMPT>       Submit a single prompt
      --system-prompt <NAME>  Select a system prompt
      --tools <NAMES>         Override built-in tools with comma-separated names
      --mcp <NAMES>           Override MCP servers with comma-separated names
      --session <NUMBER>      Resume a saved session, starting with 0 for the latest
      --record                Record provider and MCP interactions

Pass an empty value to --tools or --mcp to select none.
--session cannot be combined with --system-prompt, --tools, or --mcp:
changing these selections would cause a cache miss. To change them, resume
the session, ask the model to summarize it, and start a new session.
```

## Observability
* The top panel displays the count of enabled tools, including available MCP tools.
* Use `--record` to capture provider requests, responses, and MCP interactions in `~/.shodan/recordings/<session-id>/`. Shodan uses recorded responses in its behavioural tests.
* The combined system prompt appears as the first message in the conversation.
* **Ctrl+R** shows raw responses for copying Markdown.

## Installation
With Cargo:

```sh
cargo install shdn
```

With Nix:

```nix
shdn.url = "github:ksevelyar/shodan";
shdn.inputs.nixpkgs.follows = "nixpkgs";
```

```nix
environment.systemPackages = [
  inputs.shdn.packages.${pkgs.stdenv.hostPlatform.system}.default
];
```

## Documentation
* [Configuration](doc/configuration.md)
* [Command line](doc/command-line.md)
* [Hotkeys](doc/hotkeys.md)
* [Contributing](doc/contributing.md)
* [Architecture](doc/architecture.md)
* [Features](doc/features/)
