# Handoff

## Requirements

* Shodan creates `~/.shodan/handoff.md` with a default handoff request when the file does not exist.
* User can customize the handoff request by editing `~/.shodan/handoff.md`.
* Shodan preserves an existing handoff request.
* The default request asks the model for the current goal, progress, relevant context, and next steps for a new session, excluding information already in `AGENTS.md` and discarded ideas.
* Ctrl+S prepends the current contents of `~/.shodan/handoff.md` to the input, with trailing whitespace removed and separated from an existing draft by a newline.
* The handoff request remains editable in the input until the user submits it.
* If the handoff request cannot be read, user sees an error and the input remains unchanged.

## User scenarios

### 1. User starts without a handoff request

* User has no `~/.shodan/handoff.md`.
* User starts Shodan.
* Shodan creates `~/.shodan/handoff.md` with the default handoff request.

### 2. User starts with a customized handoff request

* User has customized `~/.shodan/handoff.md`.
* User starts Shodan.
* The customized handoff request remains unchanged.

### 3. User prepares a handoff request

* User types `draft` in the input.
* User presses Ctrl+S.
* User sees the handoff request before `draft`, separated by a newline.
* User edits the input and presses Enter.
* The model receives the edited request.

### 4. User cannot read the handoff request

* User types `draft` in the input.
* The handoff request file becomes unavailable.
* User presses Ctrl+S.
* User sees an error and `draft` remains in the input.
