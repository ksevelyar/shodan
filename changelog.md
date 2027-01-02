# Changelog

## Unreleased
* add experimental library api
* run tools concurrently

## 0.41.0
* optimize restored conversation rendering
* unify application event loop across interfaces
* refactor providers and tools to actors
* add --benchmark option
* add radiance support

## 0.40.0
* show preview, line count and size for large fetch results
* split tui and application
* use the Responses API for llama.cpp and preserve provider output when continuing with the same model
* fix context budget resolution when a llama.cpp model is not loaded
* add `--working-directory` to select the project directory

## 0.39.1
* clarify module responsibilities and move handoff storage into settings

## 0.39.0
* implement non-blocking mcp connections
* append working directory to combined context
* toggle help screen with ctrl+h
* allow custom hotkeys for system prompts / model slots
* create new session for current system prompt with `<tab>`

## 0.38.0
* fix cursor flicker during terminal redraw
* show session start and tool count in top panel

## 0.37.0
* display Bash ANSI colors for the user, strip them for the model
* recover from overloads, connection failures, and response-read failures
* support `~` in tool paths

## 0.36.0
* center response times and show total session time
* improve code and diff highlighting
* toggle raw model responses with Ctrl+R
* hint playwright-cli if fetch returned 403

## 0.35.3
* exclude test server from installation
