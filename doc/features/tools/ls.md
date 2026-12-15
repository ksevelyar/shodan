# List directory

## Requirements

* The model receives this tool description:

  > List directory contents.

* User can ask Shodan to list a directory.
* When no path is supplied, the current directory is listed.
* A leading `~` path component refers to the user’s home directory.
* Directory listing requests show `ls` and any supplied path.
* Directory listings include hidden entries and distinguish directories from files.
* Directory listings show the first 200 sorted entries or 20 KiB, whichever limit is reached first.
* User is informed when a directory listing is truncated.
* User is informed when a directory cannot be listed.

## User scenarios

### 1. User lists the current directory

* User selects a working directory containing `selected-directory-marker.txt`.
* User asks Shodan to list the current directory.
* User sees `ls` and `selected-directory-marker.txt`.

### 2. User lists the home directory

* User asks Shodan to list `~`.
* User sees the home directory’s entries.

### 3. User lists a directory

* A directory contains `.settings`, `AGENTS.md`, `greeting.txt`, `lines.txt`, `notes.txt`, and a directory named `src`.
* User asks Shodan to list that directory.
* User sees `ls` followed by the directory path and its result in the conversation.
* The result contains `.settings`, `AGENTS.md`, `greeting.txt`, `lines.txt`, `notes.txt`, and `src`, with `src` identified as a directory.
* Model responds using the listing.

### 4. User lists a nonexistent directory

* The path `missing-directory` does not exist in the session directory.
* User asks Shodan to list `missing-directory`.
* User sees the directory listing request and its error in the conversation.
* User is informed that the directory could not be listed.

### 5. User lists a directory with many entries

* A directory contains more than 200 entries.
* User asks Shodan to list the directory.
* User sees the first 200 entries in sorted order and a truncation notice.

### 6. User lists a directory with long entry names

* A directory contains fewer than 200 entries whose combined names exceed 20 KiB.
* User asks Shodan to list the directory.
* User sees a bounded listing in sorted order and a truncation notice.
