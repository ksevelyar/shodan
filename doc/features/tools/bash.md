# Run bash commands

## Requirements

* The model receives this tool description:

  > Run a bash command.

* Command output combines standard output and standard error in arrival order.
* The result shows the last 1,000 lines or 20 KiB of combined output, whichever limit is reached first.
* When command output is truncated, the result reports the path to a temporary log containing the full combined output.
* User can ask Shodan to run a bash command.
* User sees the command with Bash syntax highlighting and its output in the conversation.
* User sees ANSI colors from command output in the conversation.
* Model receives command output without ANSI color sequences.
* Successful commands have a purple background and failed commands have a red background across the conversation width.
* User is informed when a command fails.
* User can abort a running command with Esc.

## User scenarios

### 1. User runs a command

* User asks Shodan to run `echo hello` using the bash tool.
* User sees `$ echo hello` with Bash syntax highlighting and its output, `hello`, on a purple background across the conversation width.
* Model responds using the command output.

### 2. User is informed when a command fails

* User asks Shodan to run a command that exits with a non-zero status.
* User sees `$ exit 3` and its failure on a red background across the conversation width.
* User is informed that the command failed and why.

### 3. User reads full command output

* User asks Shodan to run a command that produces standard output and standard error exceeding the result limits.
* User sees the end of the combined output in arrival order, a truncation notice and the path to the full log.
* The model can read the full combined output from the log.

### 4. User reads the end of long command output

* User asks Shodan to run a command that produces more than 1,000 short lines.
* User sees the last 1,000 lines and a truncation notice.
* The full log contains every line.

### 5. User reads colored output from a failed command

* User asks Shodan to run a command that produces colored output and fails.
* User sees the output in its original colors and is informed that the command failed.
* Model receives the output text without ANSI color sequences and is informed that the command failed.

### 6. User reads colored Unicode command output

* User asks Shodan to run a command that produces colored ASCII and Unicode output.
* User sees the output in its original colors.
* Model receives the original text without ANSI color sequences.
