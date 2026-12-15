# Find paths

## Requirements

* The model receives this tool description:

  > Find files and directories by glob. Respects .gitignore. Defaults to 100 paths and limits output to 20 KiB.

* A leading `~` path component refers to the user’s home directory.
* User can find paths matching a glob pattern within a directory.
* Results show paths relative to the searched directory and distinguish directories from files.
* Searches include hidden entries and respect `.gitignore`.
* User can limit the number of results.
* User sees the arguments supplied by the model as named values.
* Searches return up to 100 paths by default and at most 20 KiB of paths.
* User is informed when results are truncated or a search fails.

## User scenarios

### 1. User finds files in home directory

* A directory in the user’s home directory contains a matching file.
* User asks Shodan to find the file using a `~/` path.
* Model receives the matching file.

### 2. User finds files

* `src` contains `main.rs` and `nested/lib.rs`.
* User asks Shodan to find Rust files in `src`.
* User sees the search request and the paths `main.rs` and `nested/lib.rs`.
* Model responds using the results.

### 3. User finds hidden entries

* A directory contains `.settings` and an entry excluded by `.gitignore`.
* User asks Shodan to find hidden entries in the directory.
* User sees `.settings`, with ignored entries excluded from the search.

### 4. User finds a directory

* A directory contains a subdirectory named `assets`.
* User asks Shodan to find `assets`.
* User sees `assets` identified as a directory.

### 5. User limits results

* A directory contains more matching paths than the requested limit.
* User asks Shodan to find paths with that limit.
* User sees results up to the limit and is informed that results were truncated.

### 6. User finds many paths

* A directory contains more than 100 matching paths.
* User asks Shodan to find the paths.
* User sees up to 100 paths and is informed that results were truncated.

### 7. User finds no matching paths

* User asks Shodan to find paths matching a pattern with no matches.
* User is informed that no paths were found.

### 8. User searches an invalid directory

* User asks Shodan to find files in a nonexistent directory.
* User sees the search request and its error.
* User is informed that the search failed.
