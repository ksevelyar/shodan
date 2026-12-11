# MCP recording

## Requirements

* User can record MCP interactions with `--record` and is informed when recording fails.

## User scenarios

### 1. User records MCP interactions

1. User starts Blender with the Blender MCP add-on connected.
2. User starts Shodan with `--record` and asks:

   > Create a low-poly blockout of the character in `tests/features/fixtures/akira_blockout/akira.png` using three colors.
   >
   > When finished, save the model as a `.blend` file and a preview as a `.png` file in `/tmp/shodan/`. Focus Blender on the character’s silhouette, show me the Blender viewport as a PNG limited to 256 KiB, and report both file paths. Do not apply the size limit to the saved preview file.

3. Shodan saves the connection's MCP messages in order under the session directory, including their directions and complete contents.
