# MCP

## Requirements

* User can use MCP for Blender tools in every context when the connection is established.
* User sees MCP tool calls and their results in the conversation.
* User is informed when the MCP connection or a tool call fails.
* The terminal remains clean when the MCP server writes diagnostic messages.
* User can create a Blender character model using a project image as a reference and save the model and a preview.

## User scenarios

### 1. User inspects a Blender scene

* User starts Blender with the MCP for Blender add-on enabled.
* User starts Shodan and asks it to describe the open Blender scene.
* Model calls the discovered scene-inspection tool.
* User sees the tool call and scene information.
* Model responds using the scene information.

### 2. User starts Shodan with a diagnostic message from the MCP server

* User starts Shodan while the MCP server writes a diagnostic message.
* User sees a clean terminal and can use the connected MCP tools.

### 3. User creates a character model from a reference image

* User starts Blender with the MCP for Blender add-on connected.
* User asks: "Create a 3D model in Blender of the person wearing the pink jacket in `tests/features/fixtures/mcp/blender/akira.png`, using the image as a reference. Save the model as a `.blend` file and a preview as a `.png` file in `/tmp/shodan/`, and report both file paths."
* User sees tool calls and their results as Shodan creates the model and preview.
* Shodan saves both files and reports their paths.
