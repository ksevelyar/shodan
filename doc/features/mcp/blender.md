# MCP

## Requirements

* User can use MCP for Blender tools when the selected system prompt enables the configured server.
* User sees MCP tool calls and their results in the conversation.
* User sees images returned by MCP tools in the conversation.
* MCP images are limited to 8 MiB and 8,000 pixels in width and height.
* User is informed when the MCP connection or a tool call fails.
* When an enabled MCP server cannot connect, Shodan continues without that server.
* The terminal remains clean when the MCP server writes diagnostic messages.
* User can create a low-poly, game-oriented Blender character model using a project image as a reference and save the model and a preview.
* User can record MCP interactions with `--record` and is informed when recording fails.

## User scenarios

### 1. User inspects a Blender scene

* User starts Blender with the MCP for Blender add-on enabled.
* User starts Shodan with a system prompt that enables the Blender server and asks it to describe the open Blender scene.
* Model calls the discovered scene-inspection tool.
* User sees the tool call and scene information.
* Model responds using the scene information.

### 2. User starts Shodan with a diagnostic message from the MCP server

* User starts Shodan while the MCP server writes a diagnostic message.
* User sees a clean terminal and can use the connected MCP tools.

### 3. User creates a character model from a reference image

* User starts Blender with the MCP for Blender add-on connected.
* User asks: "Create a low-poly 3D character model in Blender of the person wearing the pink jacket in `tests/features/fixtures/mcp/blender/akira.png`, using the image as a reference. Optimize the model for use in a 3D game, with a compact mesh and a recognizable silhouette, outfit, and jacket emblem. Interpret details that aren’t visible in the reference.

  Save the model as a `.blend` file and a preview as a `.png` file in `/tmp/shodan/`, and report both file paths."
* User sees tool calls and their results as Shodan creates the model and preview.
* User sees the preview image’s dimensions and accompanying text in the conversation.
* Shodan saves both files and reports their paths.

### 4. User records MCP interactions

* User starts Shodan with `--record` and uses connected MCP tools.
* Shodan saves the connection's MCP messages in order under the session directory, including their directions and complete contents.

### 5. User inspects an image returned with an MCP tool failure

* User asks Shodan to inspect a Blender preview.
* The MCP tool reports a failure and returns an image with diagnostic text.
* User sees the failure, image dimensions, and diagnostic text in the conversation.
* Model receives the failure indication, image, and diagnostic text.

### 6. User receives an MCP image exceeding dimension limit

* User asks Shodan to inspect a Blender preview.
* The MCP tool returns an image wider than 8,000 pixels and accompanying text.
* User sees an error explaining the image dimension limit and the accompanying text.
* Model receives the error and accompanying text.

### 7. User receives an oversized MCP image

* User asks Shodan to inspect a Blender preview.
* The MCP tool returns an image larger than 8 MiB and accompanying text.
* User sees an error explaining the image size limit and the accompanying text.
* Model receives the error and accompanying text.

### 8. User sees an MCP recording error

* User starts Shodan with `--record` and recording the MCP connection fails.
* User sees a recording error identifying the recording path.
