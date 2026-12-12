# Hotkeys

## Conversation

* **Enter** sends the input, or queues it while a response is in progress.
* **Escape** aborts the current response and restores any queued message to the input.
* **Ctrl+C** exits shdn.
* **Tab** switches to the next system prompt and starts a new session when no response is in progress. The last response is placed in the input.
* **Ctrl+S** prepends the handoff request to the input.
* **Ctrl+R** toggles rendered and raw model responses.
* **Ctrl+Space** cycles through the current provider's configured models.
* A configured **model shortcut** selects its model and provider.
* A configured **system-prompt shortcut** selects its prompt.
* **Page Up / Page Down** scrolls the conversation.
* **Ctrl+End** scrolls to the bottom of the conversation.

## Input

* **Shift+Enter** inserts a newline.
* **Ctrl+E** edits the input in the editor specified by `$EDITOR`.
* **Ctrl+L** clears the input without clearing any queued message.
* **Left / Right** moves the cursor by one character.
* **Up / Down** moves the cursor between lines. At the top or bottom, it navigates message history; Up at the top first restores any queued message.
* **Backspace** deletes the character before the cursor.

## Shortcut hints

During a conversation, hold **Alt** or **Ctrl** to see a centered table of all shortcuts. Press a shortcut while holding the modifier, or release the modifier, to return to the conversation. Shortcuts can also be used without waiting for the table.

The table requires a terminal and multiplexer that report modifier press and release events.
