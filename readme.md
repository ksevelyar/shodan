# Shodan [![CI](https://github.com/ksevelyar/shodan/actions/workflows/ci.yml/badge.svg)](https://github.com/ksevelyar/shodan/actions/workflows/ci.yml)

![](doc/shodan-1.png)
![](doc/shodan-2.png)

Shodan is a console agent inspired by pi.

## Features
* Switch between system prompts instead of using skills: read, edit, review, and blank.
* Transparency: The full system prompt, including `AGENTS.md`, is shown as the first message.

## OpenRouter

Add an `openrouter` provider to `~/.shodan/settings.json` with the model slugs you want to use:

```json
"openrouter": {
  "default_model": "z-ai/glm-5.3-flash",
  "models": [{"name": "z-ai/glm-5.3-flash", "thinking_level": "low"}]
}
```

Place this entry inside `providers`. To use the configured proxy, also add `openrouter` to `proxy.providers`.

```sh
export OPENROUTER_API_KEY='your-api-key'
cargo run -- --provider openrouter --model z-ai/glm-5.3-flash --prompt 'Say hello.'
```

## Documentation
* [Architecture](doc/architecture.md)
* [Contributing](doc/contributing.md)
* [Features](doc/features/)
