# Search file contents

## Requirements

* The model receives this tool description:

  > Search file contents for a pattern. Returns matching lines with paths and line numbers. Respects .gitignore. Defaults to 50 matches and limits output to 20 KiB. Long matching lines are limited to 500 characters.

* A leading `~` path component refers to the user’s home directory.
* User can search a file or directory for text matching a regular expression or literal string.
* User can request a case-insensitive search, filter files by glob pattern and limit the number of matches.
* Search results show file paths, line numbers and matching lines.
* User sees the arguments supplied by the model as named values.
* Long matching lines show an excerpt around the first match and indicate omitted text, including when the match itself is truncated.
* Directory searches include hidden files and respect `.gitignore`.
* Search results include up to 50 matches by default and at most 20 KiB of matching lines.
* User is informed of the limit reached when results are truncated or when a search fails.

## User scenarios

### 1. User searches in home directory

* A file in the user’s home directory contains matching text.
* User asks Shodan to search that file using a `~/` path.
* User sees the matching text.

### 2. User searches file contents

* `src/main.rs` contains `fn main()` on line 1 and long lines with matches near the beginning, middle and end.
* User asks Shodan to search `src` for `fn main`.
* User sees the search request and a result identifying `main.rs`, line 1 and `fn main()`.
* User sees bounded excerpts of the long lines containing the first match and indicators for omitted text.
* Model responds using the search result.

### 3. User searches with a file filter

* `src/main.rs` and `src/notes.txt` contain `hello`.
* User asks Shodan to search Rust files in `src` for `hello`.
* User sees the matching line from `main.rs`.
* Model responds using the search result.

### 4. User searches for literal text without regard to case

* `notes.txt` contains `Version 1.0`.
* User asks Shodan to search literally for `version 1.0`, ignoring case.
* User sees the matching line from `notes.txt`.

### 5. User searches a directory with ignored files

* A directory contains a hidden file `.notes` with `hello` and a file excluded by `.gitignore`.
* User asks Shodan to search the directory for `hello`.
* User sees the match from `.notes`, with ignored files excluded from the search.

### 6. User sees truncated search results

* A directory contains more than 50 matching lines.
* User asks Shodan to search the directory.
* User sees up to 50 matches and is informed that results were truncated.

### 7. User sees search results truncated by size

* A file contains matching lines whose search results exceed 20 KiB.
* User asks Shodan to search the file.
* User sees matching lines within the size limit and is informed that results were truncated.

### 8. User searches with no matches

* User asks Shodan to search a file for text that does not occur.
* User is informed that the search found no matches.

### 9. User searches an invalid path

* User asks Shodan to search a nonexistent path.
* User sees the search request and its error.
* User is informed that the search failed.

### 10. User limits search results

* A file contains more matching lines than the requested limit.
* User asks Shodan to search the file with a limit.
* User sees matching lines up to the requested limit and the limit reached.

### 11. User requests more than default search results

* A file contains more than 75 matching lines.
* User asks Shodan to search the file with a limit of 75.
* User sees 75 matching lines and the limit reached.
