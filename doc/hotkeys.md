# Hotkeys

## Conversation

* **Enter** sends the input, or queues it while a response is in progress.
* **Escape** aborts the current response and restores any queued message to the input.
* **Ctrl+C** exits shdn.
* **Tab** switches to the next system prompt and starts a new session when no response is in progress. The last response is placed in the input.
* **Ctrl+S** prepends the handoff request to the input.
* **Ctrl+R** toggles rendered and raw model responses.
* **Ctrl+Space** cycles through the current provider's configured models.
* **Ctrl+0–Ctrl+9** selects the model and provider assigned to that slot.
* **Page Up / Page Down** scrolls the conversation.
* **Ctrl+End** scrolls to the bottom of the conversation.

## Input

* **Shift+Enter** inserts a newline.
* **Ctrl+E** edits the input in the editor specified by `$EDITOR`.
* **Ctrl+L** clears the input without clearing any queued message.
* **Left / Right** moves the cursor by one character.
* **Up / Down** moves the cursor between lines. At the top or bottom, it navigates message history; Up at the top first restores any queued message.
* **Backspace** deletes the character before the cursor.
