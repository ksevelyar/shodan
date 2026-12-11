# Read file

## Requirements

* The model receives this tool description:

  > Read a text file or image. Use instead of cat or sed to inspect files. Text output is limited to 1000 lines or 20 KiB. Follow the continuation instructions to read more.

* Text results contain at most 1,000 lines and 20 KiB, including when a line limit is requested.
* When text remains, the result tells the model how to continue.
* The model can continue reading within a line without splitting a UTF-8 character.
* A leading `~` path component refers to the user’s home directory.
* User can ask Shodan to read a text file.
* User can ask Shodan to read part of a text file.
* User can ask Shodan to read an image file and respond using its contents.
* User is informed when an image exceeds 32 MiB or 8,000 pixels in width or height.
* Images exceeding 2000 pixels in either dimension are sent as JPEG images fitting within 2000 by 2000 pixels.
* Image files exceeding 2 MB are sent as JPEG images.
* When an image is converted, the read result shows its original and output dimensions.
* Text file reading requests show `read`, the file path, the inclusive range of original lines actually returned, and any additional arguments.
* Successful read results are hidden initially. User can click a read request to show or hide its result, or click the visible result to hide it.
* Failed read results are visible without clicking.
* Visible file reading results show line numbers from the original file and syntax highlighting for code.
* Model receives the requested file contents.
* User is informed when a file cannot be read.

## User scenarios

### 1. User reads file in home directory

* A text file exists in the user’s home directory.
* User asks Shodan to read it using a `~/` path.
* User sees the file’s contents.

### 2. User reads a file

* A file named `greeting.txt` contains the text `Hello, Shodan!`.
* User asks Shodan to read `greeting.txt`.
* User sees `read greeting.txt 1-1` and clicks it to see `Hello, Shodan!`.
* User clicks the result to hide it.
* Model responds using the file contents.

### 3. User reads multiple files

* User asks the model to inspect several files.
* Model requests the files together.
* User sees each file reading request and can show each result independently.
* Model receives the file contents.

### 4. User reads part of a file

* A file named `lines.txt` contains `First line`, `Second line` and `Third line` on separate lines.
* User asks Shodan to read the second line of `lines.txt` with limit 1.
* User clicks `read lines.txt 2-2 limit=1` and sees `Second line` numbered as line 2.
* Model responds using the requested line.

### 5. User reads a nonexistent file

* The file `missing.txt` does not exist in the session directory.
* User asks Shodan to read `missing.txt`.
* User sees the file reading request and its error in the conversation.
* User is informed that the file could not be read.

### 6. User reads a source file

* A file named `fibonacci.rs` contains:

```rust
fn fibonacci(number: u32) -> u64 {
    let mut previous = 0;
    let mut current = 1;
    for _ in 0..number {
        (previous, current) = (current, previous + current);
    }
    previous
}
```

* User asks Shodan to read `fibonacci.rs`.
* User clicks the file reading request. The result is syntax-highlighted as Rust and shows the original line numbers:

```text
1  fn fibonacci(number: u32) -> u64 {
2      let mut previous = 0;
3      let mut current = 1;
4      for _ in 0..number {
5          (previous, current) = (current, previous + current);
6      }
7      previous
8  }
```

* Model responds using the file contents.

### 7. User asks model to describe an image with one word

* The image `tests/features/fixtures/mcp/blender/describe-image-with-one-word.png` is available in the project.
* User asks Shodan to describe the image in one word.
* Model calls read for the image file.
* User clicks the read request to see its result.
* Model responds with the word `Molecule`.

### 8. User asks model to read an image with large dimensions

* The image `tests/features/fixtures/akira_blockout/akira.png` is 2560 by 1600 pixels.
* User asks Shodan to describe the image.
* Model calls read for the image file.
* User clicks the read request and sees the original dimensions, 2560 by 1600, and the output dimensions, 2000 by 1250.
* Model receives the image as a 2000 by 1250 JPEG.
* Model responds using the image contents.

### 9. User asks model to read a large image file

* The image `tests/features/fixtures/mcp/blender/akira.bmp` is 1999 by 1249 pixels and larger than 2 MB.
* User asks Shodan to describe the image.
* Model calls read for the image file.
* User clicks the read request and sees both the original and output dimensions as 1999 by 1249.
* Model receives the image as a 1999 by 1249 JPEG.
* Model responds using the image contents.

### 10. User asks model to read an oversized image file

* An image file is larger than 32 MiB.
* User asks Shodan to read the image.
* User sees an error explaining the image size limit.
* Model receives the error.

### 11. User asks model to read an image exceeding dimension limit

* An image is wider than 8,000 pixels.
* User asks Shodan to read the image.
* User sees an error explaining the image dimension limit.
* Model receives the error.

### 12. User continues reading a large file

* A text file contains more than 1,000 lines.
* User asks the model to read the entire file.
* The model receives a bounded result and instructions to continue.
* User sees each read request show the lines actually returned.
* The model continues reading until it receives the entire file.

### 13. User continues reading a long line

* A text file contains a UTF-8 line longer than 20 KiB.
* User asks the model to read the entire file.
* The model receives a bounded result and instructions to continue within the line.
* The model continues reading until it receives the entire line without splitting a character.
