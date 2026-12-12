# Shortcut hints

## Requirements

* During conversation, holding Alt or Ctrl replaces the conversation with a table of all shortcuts, centered vertically and horizontally.
* The table includes application controls and configured model and system-prompt shortcuts.
* Pressing a shortcut restores the conversation and performs the shortcut without delay.
* Releasing the modifier restores the conversation without taking an action.
* Input, conversation history, and scroll position are preserved while hints are displayed.
* Background work continues while hints are displayed.
* Hints are not displayed during login or when the terminal cannot report held-modifier events.

## User scenarios

### 1. User reads shortcuts while holding a modifier

* User holds Alt during a conversation.
* User sees a centered table containing all shortcuts.
* User releases Alt without pressing another key.
* User sees the conversation and unchanged input.

### 2. User selects a prompt from shortcut hints

* User assigns `alt+b` to the Blender prompt and holds Alt.
* User sees the shortcuts table.
* While still holding Alt, user presses B.
* The conversation returns immediately and the Blender prompt is selected.

### 3. User selects a model with a direct shortcut

* User assigns `ctrl+1` to a model.
* User quickly presses Ctrl+1.
* The model is selected without waiting for the shortcuts table.
