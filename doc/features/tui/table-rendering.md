# Table rendering

## Requirements

* Markdown tables in user and model messages display as left-aligned columns with a separator below the header.
* Table cells remain readable on narrow terminals.

For example, a table can appear as:

```text
Crate    Purpose               Version
───────  ────────────────────  ───────
ratatui  Terminal interface    0.30
tokio    Asynchronous runtime  1
serde    Serialization         1
```

## User scenarios

### 1. User reads a table in a model response

* User asks the model to compare three Rust crates by crate name, purpose, and version.
* The model responds with a Markdown table.
* User sees the table as left-aligned columns with a separator below the header.

### 2. User reads a table in a message

* User sends a Markdown table containing Rust crates, their purposes, and their versions.
* User sees the table as left-aligned columns with a separator below the header and its cell formatting preserved.

### 3. User reads a table on a narrow terminal

* User sends a Markdown table containing crate names and purposes, including a wide character and a long purpose.
* User sees the columns aligned and the long purpose wrapped across lines.
