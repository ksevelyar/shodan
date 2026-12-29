# Configuration

Shodan reads `~/.shodan/settings.json` and creates a default configuration on first startup. Use `--state <path>` to select a different state directory. Existing settings are preserved.

See this [example configuration](https://github.com/ksevelyar/idempotent-desktop/tree/main/users/shared/shodan) for settings, system prompts, and a handoff request.

```json
{
  "default_provider": "openai",
  "providers": {
    "openai": {
      "default_model": "gpt-6.1-terra",
      "models": [
        { "name": "gpt-6.1-terra", "hotkey": "ctrl+1", "thinking_level": "high" },
        { "name": "gpt-6-luna", "hotkey": "ctrl+2", "thinking_level": "max" }
      ]
    },
    "llama": {
      "address": "http://127.0.0.1:8080",
      "default_model": "inkling2-code",
      "models": [
        { "name": "inkling2-code", "hotkey": "ctrl+3", "thinking_level": "low", "image": false }
      ]
    },
    "radiance": {
      "address": "http://127.0.0.1:8000",
      "default_model": "inkling2-code",
      "models": [
        { "name": "inkling2-code", "thinking_level": "low" }
      ]
    },
    "strata": {
      "address": "http://127.0.0.1:18080",
      "default_model": "muse-glimmer-1.5",
      "models": [
        { "name": "muse-glimmer-1.5", "thinking_level": "low" }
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
`default_provider` selects the provider used for new sessions. Each configured provider has a `default_model` and a `models` list. A model can specify a `thinking_level` (`minimal`, `low`, `medium`, `high`, `xhigh`, or `max`) and a `hotkey`. Use a model's hotkey to select it and its provider.

Set a model's `image` to `false` to replace images returned by tools with a text placeholder. This is useful when image processing is disabled to reduce VRAM usage, but the model was trained to use images and may still request them. The setting defaults to `true`.

Model and system-prompt hotkeys consist of `alt` or `ctrl` and one lowercase ASCII letter or digit, such as `alt+b` or `ctrl+1`. Hotkeys must be unique across models and prompts and cannot conflict with Shodan controls. Terminals and multiplexers may intercept hotkeys.

### OpenAI

Run `shdn login openai` to sign in with a ChatGPT subscription. The first login adds OpenAI to the configuration if needed, without changing the default provider. Subsequent logins preserve the existing provider configuration. Credentials are stored in `~/.shodan/openai/authentication.json`.

### llama.cpp
Set `address` to the URL of the llama server and configure the models it serves. The example uses a local server at `http://127.0.0.1:8080`.

### Radiance
Set `address` to the URL of the Radiance server and configure the models it serves. The example uses a local server at `http://127.0.0.1:8000`. Select it with `shdn --provider radiance`.

### Strata
Set `address` to the URL of the Strata server and configure the models it serves. The example uses a local server at `http://127.0.0.1:18080`. Select it with `shdn --provider strata`.

### OpenRouter
Configure OpenRouter model slugs as model names and set the API key in the environment:

```sh
export OPENROUTER_API_KEY='your-api-key'
shdn --provider openrouter --model z-ai/glm-5.3-flash --prompt 'Say hello.'
```

## Proxy
Set `proxy.url` to a SOCKS5 URL and list the providers that should use it in `proxy.providers`. Other providers connect directly. Set `proxy.fetch` to `false` to fetch URLs directly while retaining the proxy for selected providers. Fetch uses the proxy when `proxy.fetch` is `true` or omitted. The initial configuration uses `socks5h://127.0.0.1:2081` for OpenAI and OpenRouter. Adjust it to your proxy. An existing configuration without `proxy` connects directly.

## Clipboard
Set `clipboard_command` to an array containing an executable and its arguments, for example `["wl-copy"]`. Shodan sends the copied text to the command's standard input. Without this setting, Shodan uses `wl-copy` on Wayland or `xclip -selection clipboard` on X11 when the corresponding display environment variable is set.

## MCP
Add named MCP servers under `mcp`. Each server's `command` is a list containing the executable and its arguments. Enable a server by name in a system prompt's `mcp_servers` list or with `--mcp blender`. Defining a server alone does not enable its tools.

## System prompts
Create Markdown files in `~/.shodan/system-prompts`. Each file's name is its prompt name. The YAML metadata block specifies built-in `tools`, configured `mcp_servers`, and optionally `default` and `hotkey`. The Markdown body contains the instructions.

For example, `code.md`:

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

Mark at most one prompt with `default: true`. If none is marked, a new session starts with the blank prompt. You can also select a prompt with `--system-prompt <name>`. A hotkey such as `hotkey: "alt+b"` selects the prompt with Alt+B. Shodan appends the project's own `AGENTS.md` under `## Project AGENTS.MD`, followed by `AGENTS.md` from the project's parent directory under `## Workspace AGENTS.MD`, to nonblank prompts. It includes the current working directory at the end of every new system message, including for the built-in `blank` prompt. The built-in `blank` prompt has empty instructions, no built-in tools, and no MCP servers.

Use `--tools read,grep` and `--mcp blender,playwright` to override the selected prompt's built-in tool and MCP server lists respectively. An omitted option leaves that list unchanged. Pass an empty value to disable all entries in a list, for example `--tools "" --mcp ""`. Overrides also apply when switching prompts.

A session's selected tools and MCP servers stay fixed and are restored when the session is resumed, even if the prompt configuration changes. These selections cannot be overridden when resuming a session. Switching prompts starts a new session with its own selections and cache.

To carry work into another prompt:
1. Press Ctrl+S to prepend the handoff request from `~/.shodan/handoff.md` to the input. Edit it if needed, press Enter, and wait for the response. You can customize the request by editing that file.
2. Press Tab while idle to start a new session with the current prompt, or press a prompt hotkey to start a new session with that prompt. Shodan prepends the last completed response to the input, ahead of any existing draft. In an unsaved session, Tab does nothing and a hotkey selects its prompt.
3. Press Ctrl+E to edit the input in the editor named by `$EDITOR`, then save and exit the editor. Press Enter to send the handoff in the new session.
