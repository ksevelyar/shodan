# Text selection

## Requirements

* User can select text across the interface by dragging the mouse.
* User can scroll conversation history while keeping a selection.
* User can extend a conversation selection by dragging to the edge of the conversation.
* Shodan copies selected text to the clipboard when the user releases the mouse.
* Selection highlights and copies content without trailing spaces, while preserving indentation, spaces within lines, and line breaks, including blank lines.
* User can configure a clipboard command in `~/.shodan/settings.json` as a list containing the program and its arguments.
* Shodan sends copied text to the command on standard input.
* The selection remains highlighted when the clipboard is unavailable.

## User scenarios

### 1. User selects visible text

* User receives a response and types a message.
* User drags across conversation text, the message input, and the status panel.
* User sees the selected text highlighted.
* User drags in the opposite direction and sees the new selection highlighted.

### 2. User scrolls with a conversation selection

* User receives a long response and selects part of the conversation.
* User scrolls up with the mouse wheel and scrolls back down.
* User sees the original selection highlighted.

### 3. User extends a selection beyond the visible conversation

* User receives a long response and starts selecting conversation text.
* User drags to the top of the conversation and holds the mouse button.
* The conversation scrolls up, extending the selection.

### 4. User copies selected text

* User selects text and releases the mouse.
* User pastes the selected text from the clipboard.

### 5. User copies a selection across scrolled conversation

* User selects conversation text and drags beyond the visible conversation.
* User releases the mouse and pastes the selected text from the clipboard.

### 6. User selects text without a clipboard

* User selects text while the clipboard is unavailable.
* User sees the selected text highlighted.

### 7. User configures a clipboard command

* User configures a clipboard command.
* User starts OpenAI login.
* The command receives the authorization URL.

### 8. User copies selected text with a configured clipboard command

* User configures a clipboard command.
* User selects text and releases the mouse.
* The command receives the selected text.

### 9. User copies multiple lines

* User selects multiple lines in a wide terminal, including indented text, spaces within a line, and a blank line.
* User sees the content highlighted without the trailing spaces extending to the terminal edge.
* User pastes the selection.
* The pasted text retains its indentation, spaces within the line, and line breaks without trailing spaces.
