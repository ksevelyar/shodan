# Command line

```text
shdn [OPTIONS]
shdn login openai [OPTIONS]
```

Without a command or `--prompt`, Shodan starts an interactive session.

## Options

* `-h`, `--help`: Print usage, available options, and hotkeys, then exit.
* `-v`, `--version`: Print the Shodan version, then exit.
* `--state <path>`: Store settings, credentials, prompts, sessions, and recordings in this directory. Defaults to `~/.shodan`.
* `--provider <provider>`: Select a configured provider: `llama`, `radiance`, `openai`, or `openrouter`.
* `--model <model>`: Select a model configured for the selected provider. Without this option, the provider's default model is used.
* `--prompt <prompt>`: Submit a single prompt, print the final response, and exit.
* `--benchmark`: Print the final response and benchmark measurements as one JSON object. Requires `--prompt`. Cannot be combined with `--session`.
* `--system-prompt <name>`: Select a system prompt by name. This option cannot be combined with `--session`.
* `--tools <names>`: Override the selected prompt's built-in tools with a comma-separated list, such as `read,grep`. Pass an empty value to disable all built-in tools. Cannot be combined with `--session`.
* `--mcp <names>`: Override the selected prompt's MCP servers with a comma-separated list, such as `blender,playwright`. Servers must be configured in settings. Pass an empty value to disable all MCP servers. Cannot be combined with `--session`.
* `--session <number>`: Resume a saved session in the current working directory. `0` selects the most recently updated session. Higher numbers select older sessions. The saved provider and model take precedence over `--provider` and `--model`. Changing the saved prompt or tool selections would cause a cache miss. To change them, resume the session, ask the model to summarize it, and start a new session.
* `--record`: Record provider requests and responses and MCP interactions.

## Commands

* `login openai`: Start OpenAI authentication. This command cannot be combined with `--prompt`.
