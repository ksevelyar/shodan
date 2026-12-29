# Run bash commands

## Requirements

* The model receives this tool description:

  > Run a bash command.

* Command output combines standard output and standard error in arrival order.
* The result shows the last 1,000 lines or 20 KiB of combined output, whichever limit is reached first.
* When command output is truncated, the result reports the path to a temporary log containing the full combined output.
* User can ask Shodan to run a bash command.
* User sees the command with Bash syntax highlighting, its effective timeout, and its output in the conversation.
* The timeout appears between `$` and the command in seconds up to 59 seconds, and in minutes and remaining seconds for longer timeouts, omitting zero remaining seconds.
* User sees ANSI colors from command output in the conversation.
* Model receives command output without ANSI color sequences.
* Successful commands have a purple background and failed commands have a red background across the conversation width.
* User is informed when a command fails.
* User can abort a running command with Esc.
* The model can set a command timeout in whole seconds from 1 through 3,600. When omitted, the timeout is 180 seconds.
* A timed-out command is reported as failed, and its output produced before termination remains available.

## User scenarios

### 1. User runs a command

* User asks Shodan to run `echo hello` using the bash tool.
* User sees `$ timeout=3m echo hello` with Bash syntax highlighting and its output, `hello`, on a purple background across the conversation width.
* Model responds using the command output.

### 2. User is informed when a command fails

* User asks Shodan to run a command that exits with a non-zero status.
* User sees `$ timeout=3m exit 3` and its failure on a red background across the conversation width.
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

### 6. A user is informed when a command times out

* The user asks Shodan to run a command that prints `started` and starts a long-running child process.
* The model requests the command with a timeout of 3,600 seconds.
* The user sees the command preceded by `$ timeout=60m`.
* The command and its child process stop when the timeout expires.
* The user sees the output produced before termination and is informed that the command timed out.
* The model receives the same output and timeout result.

### 7. A user's command times out after closing its output

* The user asks Shodan to run a long-running command that closes its output before it finishes.
* The model requests the command without specifying a timeout.
* After three minutes, the command and its child process stop.
* The user and the model are informed that the command timed out.

### 8. A user is informed when a timeout is invalid

* The user asks Shodan to run commands with different timeouts.
* The model requests commands with timeouts of 0 and 3,601 seconds.
* Both requests are rejected before the commands run.
* The user and the model are informed that the timeouts are invalid.
