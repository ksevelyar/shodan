# MCP

## Requirements

* User can use tools from an MCP server when the selected system prompt enables it.
* User sees MCP tool calls and their results in the conversation.
* User sees images returned by MCP tools in the conversation.
* MCP images are limited to 8 MiB and 8,000 pixels in width and height.
* User is informed when the MCP connection or a tool call fails.
* User can interact with the conversation while enabled MCP servers connect.
* User can submit a message only after all enabled MCP servers have connected successfully.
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

### 2. User switches to a prompt while its MCP server connects

1. User switches to a prompt that enables Blender.
2. User immediately sees the selected prompt and an MCP spinner showing the connection time.
3. User edits the draft while Blender connects.
4. User attempts to submit the draft; it remains in the input.
5. Blender connects, and the MCP connection time remains visible.
6. User submits the draft.
7. User sees the model response and its response time replaces the MCP connection time.

### 3. User reconnects after an MCP connection fails

1. User switches to a prompt that enables Blender.
2. Blender fails to connect.
3. User sees the connection error and is offered Tab to reconnect.
4. User attempts to submit the draft; it remains in the input.
5. User presses Tab.
6. Blender connects.
7. User submits the draft.

### 4. User reconnects to an MCP server with a prompt hotkey

1. User assigns `ctrl+b` to a prompt that enables Blender.
2. User selects the prompt, but Blender fails to connect.
3. User presses Ctrl+B again.
4. Blender connects.
5. User submits the draft.
