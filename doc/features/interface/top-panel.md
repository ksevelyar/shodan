# Top panel

## Requirements

* The top panel shows the selected prompt followed by the number of currently available tools, including built-in and available MCP tools.
* The top right of the top panel shows the session start as `yy-mm-dd hh:mm`.

## User scenarios

### 1. User views prompt and available tools

* User configures a prompt named `blender` with the built-in tools `edit`, `bash`, `ls`, `read`, `grep`, `find`, `write`, and `fetch`, and the Blender MCP server.
* The Blender MCP server provides 26 tools.
* User starts Shodan with `--system-prompt blender`.
* User sees `blender` followed by a tool count of 34 in the top panel.

### 2. User views session start

* User starts Shodan at 17:28 local time on 10 December 2026.
* User sees `26-12-10 17:28` at the top right.
* User sends the first message.
* User resumes the session and sees `26-12-10 17:28` at the top right.
