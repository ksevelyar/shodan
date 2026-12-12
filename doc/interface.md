# Interface

## Help screen
Press Ctrl+H to toggle the help screen, which lists fixed and configured hotkeys. See the [hotkey reference](hotkeys.md) for details.

![Help screen](help.png)

## Statistics
The bottom status panel shows statistics for the current session. Session statistics and the latest response time are restored when a session is resumed.

### Response time `1m ⠋ 16s`
The session total in whole minutes and the current response time, shown with a spinner while the response is in progress. The total is shown once it reaches one minute.

### Input tokens `↑44k`
The total input tokens sent during the session, excluding cached tokens.

### Output tokens `↓13k`
The total output tokens received during the session.

### Cache hits `CH98%`
The overall cache-hit percentage for the session: total cached input tokens divided by total input tokens across responses, rounded to the nearest whole percentage.

### Context usage `CX3%/66k`
When available, the latest response's input and output tokens as a percentage of the selected model's context budget, followed by the budget. For example, `CX3%/66k` shows 3% of a 66k token budget.

### Cost `$0.003`
The total charge reported for the session, in dollars rounded to three decimal places.
