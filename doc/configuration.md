# Configuration

Shodan reads `~/.shodan/settings.json` and creates a default configuration on first startup. Use `--state <path>` to select a different state directory. Existing settings are preserved.

```json
{
  "default_provider": "openai",
  "providers": {
    "openai": {
      "default_model": "gpt-6.1-terra",
      "models": [
        { "name": "gpt-6.1-terra", "shortcut": "ctrl+1", "thinking_level": "high" },
        { "name": "gpt-6-luna", "shortcut": "ctrl+2", "thinking_level": "max" }
      ]
    },
    "llama": {
      "address": "http://127.0.0.1:8080",
      "default_model": "Inkling-2-Mini-UD-IQ3_XXS",
      "models": [
        { "name": "Inkling-2-Mini-UD-IQ3_XXS", "shortcut": "ctrl+3", "thinking_level": "low" }
      ]
    },
    "openrouter": {
      "default_model": "z-ai/glm-5.3-flash",
      "models": [
        { "name": "z-ai/glm-5.3-flash", "thinking_level": "low" }
      ]
    }
  },
  "proxy": {
    "url": "socks5h://127.0.0.1:2081",
    "providers": ["openai", "openrouter"],
    "fetch": true
  },
  "mcp": {
    "blender": { "command": ["blender-mcp-server"] }
  }
}
```

## Providers
`default_provider` selects the provider used for new sessions. Each configured provider has a `default_model` and an ordered `models` list. A model can specify a `thinking_level` (`minimal`, `low`, `medium`, `high`, `xhigh`, or `max`) and a `shortcut`. Press Ctrl+Space to cycle through the current provider's models, or use a model's shortcut to select it and its provider.

Model and system-prompt shortcuts consist of `alt` or `ctrl` and one lowercase ASCII letter or digit, such as `alt+b` or `ctrl+1`. Shortcuts must be unique across models and prompts and cannot conflict with Shodan controls or reserved terminal key encodings. Terminals and multiplexers may intercept shortcuts.

### OpenAI

Run `shdn login openai` to sign in with a ChatGPT subscription. First login adds OpenAI to the configuration if needed without changing the default provider. Subsequent logins preserve the existing provider configuration. Credentials are stored in `~/.shodan/openai/authentication.json`.

### llama.cpp
Set `address` to the URL of the llama server and configure the models it serves. The example uses a local server at `http://127.0.0.1:8080`.

### OpenRouter
Configure OpenRouter model slugs as model names and set the API key in the environment:

```sh
export OPENROUTER_API_KEY='your-api-key'
shdn --provider openrouter --model z-ai/glm-5.3-flash --prompt 'Say hello.'
```

## Proxy
Set `proxy.url` to a SOCKS5 URL and list the providers that should use it in `proxy.providers`. Other providers connect directly. Set `proxy.fetch` to `false` to fetch URLs directly while retaining the proxy for selected providers. Fetch uses the proxy when `proxy.fetch` is `true` or omitted. The initial configuration uses `socks5h://127.0.0.1:2081` for OpenAI and OpenRouter; adjust it to your proxy. An existing configuration without `proxy` connects directly.

## Clipboard
Set `clipboard_command` to an array containing an executable and its arguments, for example `["wl-copy"]`. Shodan sends the copied text to the command's standard input. Without this setting, Shodan uses `wl-copy` on Wayland or `xclip -selection clipboard` on X11 when the corresponding display environment variable is set.

## MCP
Add named MCP servers under `mcp`. Each server's `command` is a list containing the executable and its arguments. Enable a server by name in a system prompt's `mcp_servers` list or with `--mcp blender`; defining a server alone does not enable its tools.

## Statistics
The bottom status panel shows statistics for the current session. Session statistics and the latest response time are restored when a session is resumed.

### Response time `1m ⌛16s`
The session total in whole minutes and the current response time. The total is shown once it reaches one minute.

### Input tokens `↑44k`

The total input tokens sent during the session, excluding cached tokens.

### Output tokens `↓13k`
The total output tokens received during the session.

### Cache hits `CH98%`
The overall cache-hit percentage for the session: total cached input tokens divided by total input tokens across responses, rounded to the nearest whole percentage.

### Context usage `CX3%/66k`
When available, the latest response's input and output tokens as a percentage of the selected model's context budget, followed by the budget. For example, `CX3%/66k` shows 3% of a 66k token budget.

### Cost `$0.003`
The total charge reported for the session, in dollars rounded to three decimal places.

## System prompts
Create Markdown files in `~/.shodan/system-prompts`. Each file's name is its prompt name. The YAML metadata block specifies built-in `tools`, configured `mcp_servers`, and optionally `default` and `shortcut`; the Markdown body contains the instructions.

For example, `code.md`:

```markdown
---
default: true
shortcut: "alt+c"
tools: [edit, bash, ls, read, grep, find, write, fetch]
mcp_servers: []
---

Use Nix to run missing dependencies: nix run nixpkgs#python3

Keep responses concise and use at most one numbered list.

If codebase changes are needed, research the relevant source code and documentation, then provide a concrete, idiomatic, and actionable numbered plan.
```

`read.md`:

```markdown
---
shortcut: "alt+r"
tools: [ls, read, grep, find, fetch]
mcp_servers: []
---
You are in read-only exploration mode. Do not modify files or run commands that change the environment.

Use Nix to run missing dependencies: nix run nixpkgs#python3

Ask clarifying questions when requirements are unclear.

Keep responses concise and use at most one numbered list.

If codebase changes are needed, research the relevant source code and documentation, then provide a concrete, idiomatic, and actionable numbered plan.
```

and `blender.md`, using the Blender MCP server configured above:

```markdown
---
shortcut: "alt+b"
tools: [edit, bash, ls, read, grep, find, write]
mcp_servers: [blender]
---
You are a Blender assistant. Inspect the scene before making changes and use the Blender tools to carry out the user's request. Preserve existing work unless the user asks to change it. Consider the intended use when creating assets, and ask for clarification when important requirements are missing. Report what you changed and where you saved any files.
```

Mark at most one prompt with `default: true`; if none is marked, a new session starts with blank. You can also select a prompt with `--system-prompt <name>`. A shortcut such as `shortcut: "alt+b"` selects the prompt with Alt+B. Shodan appends `AGENTS.md` from the project's parent directory, followed by the project's own `AGENTS.md`, to nonblank prompts. The built-in `blank` prompt has empty instructions, no built-in tools, and no MCP servers.

Use `--tools read,grep` and `--mcp blender,playwright` to override the selected prompt's built-in tool and MCP server lists respectively. An omitted option leaves that list unchanged. Pass an empty value to disable all entries in a list, for example `--tools "" --mcp ""`. Overrides also apply when switching prompts.

A session's selected tools and MCP servers stay fixed and are restored when the session is resumed, even if the prompt configuration changes. These selections cannot be overridden when resuming a session. Switching prompts starts a new session with its own selections and cache.

To carry work into another prompt:
1. Press Ctrl+S to prepend the handoff request from `~/.shodan/handoff.md` to the input. Edit it if needed, press Enter, and wait for the response. You can customize the request by editing that file.
2. Press Tab while idle to start a new session with the current prompt, or press a prompt shortcut to start a new session with that prompt. Shodan prepends the last completed response to the input, ahead of any existing draft. In an unsaved session, Tab does nothing and a shortcut selects its prompt.
3. Press Ctrl+E to edit the input in the editor named by `$EDITOR`, then save and exit the editor. Press Enter to send the handoff in the new session.
