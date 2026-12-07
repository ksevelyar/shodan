# Text rendering

## Requirements

* User and model messages display Markdown highlighting.
* Headings appear in bold and retain their heading markers.
* Bold text appears in bold without its delimiters.
* Italic text appears as plain text without its delimiters.
* Inline code appears in a distinct color without its backticks.
* Markdown links display their destination URL.
* Rendered code blocks hide their fences and language label.
* Code blocks use language-specific highlighting.
* Diff additions have green markers and dark green backgrounds; deletions have red markers and dark red backgrounds.
* Lists and blockquotes retain their Markdown structure.
* Copying highlighted text copies the displayed text.
* Ctrl+R toggles all model responses between rendered Markdown and raw text.

## User scenarios

### 1. User reads Markdown in a message

* User sends a message containing a heading, bold text, italic text, inline code, a link, a list, and a blockquote.
* User sees the heading in bold with its marker.
* User sees bold text in bold without its delimiters.
* User sees italic text as plain text without its delimiters.
* User sees inline code in a distinct color without its backticks.
* User sees the link destination.
* User sees the list and blockquote markers.

### 2. User reads Markdown in a model response

* User asks for a response containing Markdown.
* Model streams the response.
* User sees its Markdown highlighted as it appears.

### 3. User reads a code block

* User receives a fenced code block.
* User sees the code without its fences or language label.
* User sees the code highlighted for that language.

### 4. User reads a diff in a model response

* User receives a fenced diff containing added and removed lines.
* User sees added lines with green markers on dark green backgrounds and removed lines with red markers on dark red backgrounds.

### 5. User reads Elixir and TypeScript code

* User receives Elixir and TypeScript code blocks in a model response.
* User sees both code blocks highlighted for their languages.

### 6. User toggles raw model responses

* User receives a model response containing a fenced code block and a table.
* User sees the code without fences and the rendered table.
* User presses Ctrl+R.
* User sees the code fences and table markup in the raw response.
* User presses Ctrl+R again.
* User sees the rendered response.

### 7. User copies highlighted text

* User selects highlighted conversation text and copies it.
* User pastes the displayed text.
