# Command line

```text
shodan [OPTIONS]
shodan login openai [OPTIONS]
```

Without a command or `--prompt`, Shodan starts an interactive session.

## Options

* `-h`, `--help`: Print usage and available options, then exit.
* `-v`, `--version`: Print the Shodan version, then exit.
* `--provider <provider>`: Select a configured provider: `llama`, `openai`, or `openrouter`.
* `--model <model>`: Select a model configured for the selected provider. Without this option, the provider's default model is used.
* `--prompt <prompt>`: Submit a single prompt, print the final response, and exit.
* `--system-prompt <name>`: Select a system prompt by name. This option cannot be combined with `--session`.
* `--session <number>`: Resume a saved session in the current working directory. `0` selects the most recently updated session; higher numbers select older sessions. The saved provider and model take precedence over `--provider` and `--model`.
* `--record`: Record provider requests and responses and MCP interactions.

## Commands

* `login openai`: Start OpenAI authentication. This command cannot be combined with `--prompt`.
