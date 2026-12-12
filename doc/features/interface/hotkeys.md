# Hotkeys

## Requirements

* During conversation, Ctrl+H toggles a hotkey help screen.
* The help screen displays a table of all fixed and configured hotkeys.

## User scenarios

### 1. User reads hotkeys

* User presses Ctrl+H during a conversation.
* User sees a centered table grouped under Builtin, Prompts, and Models, containing fixed and configured hotkeys.
* Hotkey values are cyan, and Ctrl+H is the first builtin.
* The Ctrl+H entry says "Use this to exit this screen."
* User presses Ctrl+H again.
* User sees the conversation with the draft and scroll position unchanged.

### 2. User selects a prompt from hotkey help

* User assigns `alt+b` to the Blender prompt and opens help.
* User presses Alt+B.
* The conversation returns and shows Blender as selected.

### 3. User selects a model with a direct hotkey

* User assigns `ctrl+1` to a model.
* User presses Ctrl+1.
* The model is selected immediately.

### 4. User scrolls a long hotkey table

* User opens help when the table is taller than the terminal.
* User scrolls through the table and closes help.
* The conversation returns to its previous scroll position.

### 5. User receives a response while reading help

* User opens help while a response is in progress.
* The response continues in the background.
* User closes help and sees the updated conversation.

### 6. User uses help and backspace in terminal

* User types a draft, deletes its last character with Backspace, and submits it.
* User opens and closes help with Ctrl+H.

### 7. User assigns hotkey reserved for help

* User assigns `ctrl+h` to a model.
* User sees a configuration error identifying the reserved hotkey.
