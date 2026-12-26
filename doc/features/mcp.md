# MCP

## Requirements

* User can use tools from an MCP server when the selected system prompt enables it.
* User sees MCP tool calls and their results in the conversation.
* When a model configured with `image: false` receives an image from an MCP tool, the model and user see a text placeholder instead of the image.
* User sees images returned by MCP tools when the model is not configured with `image: false`.
* MCP images are limited to 8 MiB and 8,000 pixels in width and height.
* User is informed when the MCP connection or a tool call fails.
* User can interact with the conversation while enabled MCP servers connect.
* User can submit a message only after all enabled MCP servers have connected successfully.
* User sees an MCP spinner while servers connect. It disappears when they connect successfully.
* If a connection fails, the draft remains available and the user can retry.
* Switching prompts uses only the newly selected prompt's MCP servers.
* In single-prompt mode, a connection failure is reported without sending the message.
* The terminal remains clean when the MCP server writes diagnostic messages.

## User scenarios

### 1. User creates a character blockout from a reference image

1. User starts Blender with the Blender MCP add-on connected.
2. User asks:

   > Create a low-poly blockout of the character in `tests/features/fixtures/assets/akira.png` using three colors.
   >
   > When finished, save the model as a `.blend` file and a preview as a `.png` file in `/tmp/shodan/`. Focus Blender on the character’s silhouette, show me the Blender viewport as a PNG limited to 256 KiB, and report both file paths. Do not apply the size limit to the saved preview file.

3. User sees the reference image read and the Blender tool calls and results.
4. Blender is focused on the character’s silhouette.
5. The model and preview are saved in `/tmp/shodan/`.
6. User sees both file paths in the response.

### 2. User switches to a prompt while its MCP server connects

1. User switches to a prompt that enables Blender.
2. User immediately sees the selected prompt and an MCP spinner.
3. User edits the draft while Blender connects.
4. User attempts to submit the draft. It remains in the input.
5. While Blender is still connecting, user selects another prompt.
6. User immediately sees the newly selected prompt.
7. The earlier Blender connection does not make its tools available to the newly selected prompt.
8. User selects the Blender prompt again.
9. Blender connects, and the MCP spinner disappears.
10. User submits the draft.
11. User sees the model response and its response time.

### 3. User reconnects after an MCP connection fails

1. User switches to a prompt that enables Blender.
2. Blender fails to connect.
3. User sees the connection error and is offered Tab to reconnect.
4. User attempts to submit the draft. It remains in the input.
5. User presses Tab.
6. Blender connects.
7. User submits the draft.

### 4. User reconnects to an MCP server with a prompt hotkey

1. User assigns `ctrl+b` to a prompt that enables Blender.
2. User selects the prompt, but Blender fails to connect.
3. User presses Ctrl+B again.
4. Blender connects.
5. User submits the draft.

### 5. User starts with an MCP-enabled prompt

1. User starts the application with a prompt that enables Blender.
2. User immediately sees the prompt and an MCP spinner.
3. User edits the draft while Blender connects.
4. User attempts to submit the draft. It remains in the input.
5. Blender connects.
6. User submits the draft.

### 6. User submits a single prompt when an MCP server is unavailable

1. User starts the application in single-prompt mode with a prompt that enables Blender.
2. Blender fails to connect.
3. User sees a connection error.
4. The application exits unsuccessfully without sending the message.

### 7. User receives an MCP image with an image-disabled model

* User configures a model with `image: false`.
* User asks the model to use an MCP tool that returns text and an image.
* The model receives the text and `Image omitted: the selected model does not support image input.`
* The model does not receive the image.
* User sees the text and the placeholder in the tool result.
