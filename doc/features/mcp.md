# MCP

## Requirements

* User can use tools from an MCP server when the selected system prompt enables it.
* User sees MCP tool calls and their results in the conversation.
* User sees images returned by MCP tools in the conversation.
* MCP images are limited to 8 MiB and 8,000 pixels in width and height.
* User is informed when the MCP connection or a tool call fails.
* When an enabled MCP server cannot connect, Shodan continues without that server.
* The terminal remains clean when the MCP server writes diagnostic messages.

## User scenarios

### 1. User creates a character blockout from a reference image

1. User starts Blender with the Blender MCP add-on connected.
2. User asks:

   > Create a low-poly blockout of the character in `tests/features/fixtures/akira_blockout/akira.png` using three colors.
   >
   > When finished, save the model as a `.blend` file and a preview as a `.png` file in `/tmp/shodan/`. Focus Blender on the character’s silhouette, show me the Blender viewport as a PNG limited to 256 KiB, and report both file paths. Do not apply the size limit to the saved preview file.

3. User sees the reference image read and the Blender tool calls and results.
4. Blender is focused on the character’s silhouette.
5. The model and preview are saved in `/tmp/shodan/`.
6. User sees both file paths in the response.
