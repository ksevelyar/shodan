# Edit file

## Requirements

* The model receives this tool description:

  > Edit one file using exact, unique, non-overlapping replacements against the original. Include all changes to the file in one call. Prefer over bash for edits.

* A leading `~` path component refers to the user’s home directory.
* User can ask Shodan to edit an existing text file.
* User can ask Shodan to make multiple changes to a file together.
* Changes preserve the text outside the edited regions.
* Editing requests show `edit` followed by the file path.
* Successful edits show a syntax-highlighted diff with line numbers and colored backgrounds across the conversation width.
* User is informed when a file cannot be edited.
* User is informed when replacements produce identical content.
* User is informed which changes cannot be matched uniquely or overlap.
* User is informed that replacements must match exactly when text cannot be found.
* If any change in a request fails, the file remains unchanged.

## User scenarios

### 1. User edits file in home directory

* A text file exists in the user’s home directory.
* User asks Shodan to edit it using a `~/` path.
* The file contains the requested changes.

### 2. User edits a file

* A file named `fibonacci.rs` contains:

```rust
fn fibonacci(number: u32) -> u64 {
    match number {
        0 => 0,
        1 => 1,
        _ => fibonacci(number - 1) + fibonacci(number - 2),
    }
}
```

* User asks Shodan to replace the recursive Fibonacci implementation with an iterative one.
* User sees `edit` followed by the file path and a syntax-highlighted diff with colored backgrounds across the conversation width. Removed lines show original line numbers and added lines show updated line numbers:

```diff
  1   fn fibonacci(number: u32) -> u64 {
- 2       match number {
- 3           0 => 0,
- 4           1 => 1,
- 5           _ => fibonacci(number - 1) + fibonacci(number - 2),
- 6       }
- 7   }
+ 2       let mut previous = 0;
+ 3       let mut current = 1;
+ 4       for _ in 0..number {
+ 5           (previous, current) = (current, previous + current);
+ 6       }
+ 7       previous
+ 8   }
```

* The file contains:

```rust
fn fibonacci(number: u32) -> u64 {
    let mut previous = 0;
    let mut current = 1;
    for _ in 0..number {
        (previous, current) = (current, previous + current);
    }
    previous
}
```

* Model reports the change.
* User resizes the terminal and still sees the syntax-highlighted diff.

### 3. User edits multiple parts of a file

* A file named `greeting.txt` contains `Hello, world! Goodbye, world!`.
* User asks Shodan to change `Hello` to `Welcome` and `Goodbye` to `Farewell` together.
* User sees the editing request and its result in the conversation.
* The file contains `Welcome, world! Farewell, world!`.
* Model reports the changes.

### 4. User edits a nonexistent file

* The file `missing.txt` does not exist in the session directory.
* User asks Shodan to edit `missing.txt`.
* User sees the editing request and its error in the conversation.
* User is informed that the file could not be edited.

### 5. User edits text that cannot be found

* A file named `greeting.txt` contains `Hello, world!`.
* User asks Shodan to change `Goodbye` to `Farewell` in `greeting.txt`.
* User sees the editing request and its error in the conversation.
* The file still contains `Hello, world!`.
* User is informed that the text could not be found.

### 6. User edits text that occurs more than once

* A file named `greeting.txt` contains `Hello, world! Goodbye, world!`.
* User asks Shodan to replace `world` in `greeting.txt`.
* User sees the editing request and its error in the conversation.
* The file still contains `Hello, world! Goodbye, world!`.
* User is informed that the text is ambiguous.

### 7. User requests overlapping changes

* A file named `greeting.txt` contains `Hello, world!`.
* User asks Shodan to replace `Hello, world` and `world` together.
* User sees the editing request and its error in the conversation.
* The file still contains `Hello, world!`.
* User is informed that the changes overlap.

### 8. User requests a change alongside an invalid change

* A file named `greeting.txt` contains `Hello, world!`.
* User asks Shodan to change `Hello` to `Welcome` and `Goodbye` to `Farewell` together.
* User sees the editing request and its error in the conversation.
* The file still contains `Hello, world!`.
* User is informed that `Goodbye` could not be found.

### 9. User requests changes that leave file unchanged

* A file named `greeting.txt` contains `Hello, world!`.
* User asks Shodan to replace `Hello` with `Hello`.
* User sees that no changes were made.
* The file still contains `Hello, world!`.

## Tool contract

* `edit` accepts a relative or absolute `path` and a nonempty `edits` list.
* Each edit contains a nonempty `oldText` and a `newText`. An empty `newText` deletes the matched text.
* Each `oldText` must match exactly one region of the original file. All regions must be disjoint.
* All replacements are validated against the original file before changes are written.
* On success, the result includes a syntax-highlighted diff with removed and added lines numbered according to the original and updated file respectively.
* Diff lines use `-` for removals, `+` for additions and a space for unchanged context. Unchanged context uses original line numbers.
* The diff includes up to three unchanged lines around each change. Nearby changes share context.
* On failure, the result explains the error.
