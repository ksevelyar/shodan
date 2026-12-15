# TUI presentation cache

## Requirements

* Conversation updates must not require copying or reprocessing the entire conversation.
* While a response streams, unchanged messages retain their rendered presentation, and each new fragment must not require copying the entire accumulated response.
* Changes to a message update the affected presentation without discarding unrelated messages' presentation.
* Toggling between raw and rendered model responses retains the presentation for both views so it can be reused when toggling back.
* Expanding or collapsing a tool result preserves the presentation of unrelated messages.
* Changing the terminal width updates wrapping and width-dependent layouts without discarding message content or width-independent highlighting.
* Changing only the terminal height preserves the conversation's rendered presentation.
* Starting or resuming a session displays the correct conversation without retaining presentation from a different session.
* The presentation remains correct when responses are interrupted, retried, completed, or aborted, and when tool calls and results arrive.
