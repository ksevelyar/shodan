# TUI

## Requirements

* The user can scroll through conversation history.
* The user can scroll through tool results and abort while a response is in progress.
* The status panel remains visible at the bottom while the user scrolls through conversation history.
* Long conversation text remains readable across lines.
* The conversation stays at the user's scroll position while new content arrives.
* Model responses and tool calls continue when the terminal display is slow.
* Ctrl-End moves to the bottom and follows new content.

## User scenarios


### 2. User scrolls through a file read and aborts a response

* User asks the model to read `fibonacci.rs`.
* The model reads the file and begins responding.
* User presses the read result; more of the response arrives and moves the conversation before the user releases the mouse.
* The read result opens, and the user scrolls through the source file.
* More of the response arrives, and the conversation stays at the user's scroll position.
* User presses Ctrl-End and follows the response at the bottom.
* User aborts the response and sees `Request was aborted`.
