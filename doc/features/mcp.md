# MCP

## Requirements

* User can use tools from an MCP server when the selected system prompt enables it.
* User sees MCP tool calls and their results in the conversation.
* User sees images returned by MCP tools in the conversation.
* MCP images are limited to 8 MiB and 8,000 pixels in width and height.
* User is informed when the MCP connection or a tool call fails.
* When an enabled MCP server cannot connect, Shodan continues without that server.
* The terminal remains clean when the MCP server writes diagnostic messages.
* User can record MCP interactions with `--record` and is informed when recording fails.

## User scenarios

### 1. User creates a character model from a reference image

* User starts Blender with the MCP for Blender add-on connected.
* User asks: "Create a low-poly 3D character model in Blender of the person wearing the pink jacket in `tests/features/fixtures/mcp/blender/akira.png`, using the image as a reference. Optimize the model for use in a 3D game, with a compact mesh and a recognizable silhouette, outfit, and jacket emblem. Interpret details that aren’t visible in the reference.

  Save the model as a `.blend` file and a preview as a `.png` file in `/tmp/shodan/`, and report both file paths."
* User sees tool calls and their results as Shodan creates the model and preview.
* User sees the preview image’s dimensions and accompanying text in the conversation.
* Shodan saves both files and reports their paths.

### 2. User records MCP interactions

* User starts Shodan with `--record` and uses connected MCP tools.
* Shodan saves the connection's MCP messages in order under the session directory, including their directions and complete contents.
