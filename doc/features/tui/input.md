# Input

## Requirements

* A textarea allows the user to compose messages.
* Enter submits the message in the input.
* Enter during a model response queues the input as a user message.
* The queued message appears after the response content and remains the last message while the response continues.
* Additional messages queued during the same response are joined to the queued message with newlines.
* Up at the top line of the input removes the queued message from the conversation and prepends it to the input, separated from an existing draft by a newline.
* When the response finishes, the queued message is sent automatically.
* If the user aborts the response or the provider fails, the queued message returns to the input, before any existing draft and separated from it by a newline.
* Shift+Enter inserts a newline at the input cursor.
* Ctrl+L clears the input while preserving any queued message.
* Ctrl+E opens the current input in the configured editor. The `editor` setting takes precedence over the `EDITOR` environment variable.
* The editor setting and `EDITOR` name a single executable or executable path.
* After the editor exits successfully, the input contains the text saved in the editor, with trailing newlines removed.
* If no editor is configured, the configured editor is empty, or the editor cannot be started, the user sees an error and the input remains unchanged.
* If the editor exits unsuccessfully or its saved text cannot be read, the user sees an error and the input remains unchanged.
* Editing the input in the editor preserves any queued message.
* Left and Right move the input cursor by one character.
* Typing and pasting insert text at the input cursor.
* Backspace deletes the character immediately before the input cursor.
* Up and Down move the input cursor between visible lines.
* Up at the top line selects the previous user message in the current conversation.
* Down at the bottom line selects the next user message in the current conversation.
* Navigating down past the most recent user message restores the draft that was present when history navigation began.
* The message input grows and shrinks to fit its visible lines, including lines created by wrapping, up to 50% of terminal height.
* When the input contains more lines than fit at its maximum height, the input scrolls to keep the cursor visible.
* Pasted text remains in the input until the user submits the message.

## User scenarios

### 1. User sends a multiline message

* User types `first`.
* User presses Shift+Enter and types `second`.
* User sees `first` and `second` on separate lines in the message input.
* User presses Enter.
* User sees a message containing `first` and `second` on separate lines in the conversation.

### 2. User edits a message with horizontal arrow keys

* User types `ac`.
* User presses Left, types `b`, and sees `abc`.
* User presses Left and Backspace, and sees `bc`.
* User presses Right, types `d`, and sees `bdc`.
* User presses Enter and sees `bdc` in the conversation.

### 3. User edits a multiline message with vertical arrow keys

* User types `first`, presses Shift+Enter, and types `third`.
* User presses Up and Shift+Enter, then types `second`.
* User presses Down and types `!`.
* User sees `first`, `second`, and `third!` on separate lines.
* User presses Enter and sees the three lines in the conversation.

### 4. User edits a wrapped message with vertical arrow keys

* User types a message that wraps onto a second visible line.
* User presses Up and inserts text in the first visible line.
* User presses Down and inserts text in the second visible line.
* User sends the edited message.

### 5. User navigates message history and restores a draft

* User sends `first message` and then `second message`.
* User types `draft`.
* User presses Up and sees `second message` in the input.
* User presses Up and sees `first message` in the input.
* User presses Down and sees `second message` in the input.
* User presses Down and sees `draft` in the input.

### 6. User pastes multiline text at the cursor

* User types `start end`.
* User moves the cursor to the space before `end`.
* User pastes `one`, a newline, and `two`.
* User sees `startone` on the first input line and `two end` on the second input line.
* User sees the input expand to show both lines.
* User presses Enter and sees the same two lines in the conversation.

### 7. User grows and shrinks the message input

* User starts with an empty message input.
* User types enough text to wrap onto a second visible line.
* User sees the input grow to show both lines.
* User deletes enough text for the message to fit on one line.
* User sees the input shrink to one visible line.

### 8. User edits input beyond the height limit

* User opens Shodan with long instructions in a terminal 20 rows high.
* User pastes a message with 12 short numbered lines.
* User sees an input area no more than 10 rows high and sees the cursor at the end of the message.
* User moves the cursor left through the message to the first line.
* User sees the first line and the cursor in the input.
* User presses Enter and sees all 12 lines in the conversation.


### 9. User reads long hyphenated text

* User sends a long message containing hyphens.
* User sees the complete message in the conversation.

### 10. User queues a message during a response

* User sends a message and the model begins responding.
* User types `follow up` and presses Enter.
* User sees `follow up` as a user message after the response content.
* The model continues responding, and `follow up` remains the last message.
* The response finishes, and the queued message is sent.

### 11. User queues multiple messages during a response

* While the model is responding, user types `first` and presses Enter.
* User types `second` and presses Enter.
* User sees one queued user message containing `first` and `second` on separate lines.
* The response finishes, and the combined message is sent.

### 12. User edits queued messages

* While the model is responding, user queues `first` and then `second`.
* User types `draft` and presses Up at the top line of the input.
* The queued message disappears from the conversation.
* User sees `first`, `second`, and `draft` on separate lines in the input.
* User edits the message and presses Enter.
* User sees the edited message queued after the response content.

### 13. User aborts a response with a queued message

* While the model is responding, user queues `follow up` and types `draft`.
* User presses Escape.
* The response stops, and the queued message disappears from the conversation.
* User sees `follow up` and `draft` on separate lines in the input.

### 14. User recovers a queued message after a provider failure

* While the model is responding, user queues `follow up` and types `draft`.
* The provider fails.
* The queued message disappears from the conversation.
* User sees `follow up` and `draft` on separate lines in the input.

### 15. User edits input in external editor

* User configures an editor executable and types `first` in the input.
* User presses Ctrl+E and sees `first` in the editor.
* User adds `second` on a new line, saves, and exits the editor.
* User sees the saved text in the input, with trailing newlines removed.
* User presses Enter and sends the saved text.

### 16. User opens editor without configuring it

* User starts Shodan with an empty editor setting and types `first`.
* User presses Ctrl+E.
* User sees an error and `first` remains in the input.

### 17. User encounters editor failure

* User configures an editor executable and types `first`.
* User presses Ctrl+E and the editor exits unsuccessfully.
* User sees an error and `first` remains in the input.

### 18. User edits input while message is queued

* While the model is responding, user queues `follow up` and types `draft`.
* User presses Ctrl+E, edits the draft, saves, and exits the editor.
* User sees the edited draft in the input and `follow up` remains queued.

### 19. User clears input while message is queued

* While the model is responding, user queues `follow up` and writes a multiline draft.
* User presses Ctrl+L and sees an empty input while `follow up` remains queued.
* User types a new draft and submits it.

### 20. User queues input immediately after submitting

* User sends `initial` and immediately sends `follow up` before the response arrives.
* User sees `follow up` after the response content.
* The response finishes, and the model receives `follow up` as the next message.
