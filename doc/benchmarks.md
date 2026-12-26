# Benchmarks

## 1. User resumes a session
* User resumes a saved session of 475 records containing source reads and edit results.
* User sees the restored conversation.

```sh
cargo bench --bench conversation -- restore_history
```

## 2. User scrolls a restored conversation
* User resumes a saved session of 475 records containing source reads and edit results.
* User scrolls up and down through the conversation.


```sh
cargo bench --bench conversation -- scroll_history
```

## 3. User selects text in a restored conversation

* User resumes a saved session of 475 records containing source reads and edit results.
* User drags a selection across the conversation.

```sh
cargo bench --bench conversation -- drag_selection
```

## 4. User resizes a long restored conversation
* User resumes a long conversation containing source reads and edit results.
* User scrolls to syntax-highlighted source code.
* User resizes the terminal and sees the highlighted code.

```sh
cargo bench --bench conversation -- resize_history
```

## 5. User sends a message in a long restored conversation
* User resumes a long conversation containing source reads and edit results.
* User sends a message and sees the response.

```sh
cargo bench --bench conversation -- send_message
```

## 6. User asks model to read an image with large dimensions
* User asks Shodan to describe a 2560 by 1600 pixel image.
* Model calls `read` for the image.
* Model receives the image as a 2000 by 1250 JPEG.
* User sees the original and output dimensions.

```sh
cargo bench --bench tools -- image_read/large_dimensions
```
