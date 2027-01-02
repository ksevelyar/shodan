# Benchmarks

## 1. User resumes a session
* User resumes a saved session of 475 records containing source reads and edit results.
* User sees the restored conversation.

```sh
cargo bench --bench conversation -- user_resumes_session
```

## 2. User scrolls a restored conversation
* User resumes a saved session of 475 records containing source reads and edit results.
* User scrolls up and down through the conversation.


```sh
cargo bench --bench conversation -- user_scrolls_restored_conversation
```

## 3. User selects text in a restored conversation

* User resumes a saved session of 475 records containing source reads and edit results.
* User drags a selection across the conversation.

```sh
cargo bench --bench conversation -- user_selects_text_in_restored_conversation
```

## 4. User resizes a long restored conversation
* User resumes a long conversation containing source reads and edit results.
* User scrolls to syntax-highlighted source code.
* User resizes the terminal and sees the highlighted code.

```sh
cargo bench --bench conversation -- user_resizes_long_restored_conversation
```

## 5. User sends a message in a long restored conversation
* User resumes a long conversation containing source reads and edit results.
* User sends a message and sees the response.

```sh
cargo bench --bench conversation -- user_sends_message_in_long_restored_conversation
```

## 6. User asks model to read an image with large dimensions
* User asks Shodan to describe a 2560 by 1600 pixel image.
* Model calls `read` for the image.
* Model receives the image as a 2000 by 1250 JPEG.
* User sees the original and output dimensions.

```sh
cargo bench --bench tools -- user_asks_model_to_read_image_with_large_dimensions
```

## 7. User runs a batch of independent tools

* Model requests two `bash` calls that wait 2 and 3 seconds, a `read`, and a `grep` in one response.
* Both file tools use the existing `tests/features/fixtures/assets/workspace/project/notes.txt` fixture.
* Model receives all four expected results.

The measurement starts when the recorded llama response is released and ends when the next model request arrives. It includes response processing, tool execution, and request preparation, but excludes live model inference. The recorded response was produced by llama serving `muse-glimmer-1.5`. Each sample takes at least several seconds; Criterion may warn that its target measurement time is too short.

```sh
cargo bench --bench tools -- user_runs_batch_of_independent_tools
```
