use std::{fmt::Write as _, io, path::Path};

use tokio::io::{AsyncBufReadExt, BufReader};

pub(super) fn describe() -> serde_json::Value {
    serde_json::json!({"type":"function","function":{"name":"read","description":"Read a text file or image. Use instead of cat or sed to inspect files. Text output is limited to 1000 lines or 20 KiB. Follow the continuation instructions to read more.","parameters":{"type":"object","properties":{"path":{"type":"string","description":"File path"},"offset":{"type":"integer","description":"First line, starting at 1 for text files"},"limit":{"type":"integer","description":"Maximum number of lines for text files"},"byteOffset":{"type":"integer","description":"Byte offset within the first line, starting at 0"}},"required":["path"]}}})
}

pub(super) async fn read_image(path: &Path) -> io::Result<Option<(String, super::Image)>> {
    use tokio::io::AsyncReadExt;

    let mut file = tokio::fs::File::open(path).await?;
    let mut header = [0; 32];
    let count = file.read(&mut header).await?;
    let Ok(
        format @ (image::ImageFormat::Png
        | image::ImageFormat::Jpeg
        | image::ImageFormat::Gif
        | image::ImageFormat::WebP
        | image::ImageFormat::Bmp),
    ) = image::guess_format(&header[..count])
    else {
        return Ok(None);
    };
    let mut bytes = header[..count].to_vec();
    let remaining = super::MAXIMUM_LOCAL_IMAGE_BYTES + 1 - count;
    file.take(u64::try_from(remaining).map_err(io::Error::other)?)
        .read_to_end(&mut bytes)
        .await?;
    if bytes.len() > super::MAXIMUM_LOCAL_IMAGE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "image exceeds the 32 MiB input limit",
        ));
    }
    let processed = tokio::task::spawn_blocking(move || super::image::process_image(bytes, format))
        .await
        .map_err(io::Error::other)??;
    let description = if processed.converted {
        format!(
            "Read image file [{}] original {}x{} output {}x{}",
            processed.media_type,
            processed.original_width,
            processed.original_height,
            processed.image.width,
            processed.image.height
        )
    } else {
        format!("Read image file [{}]", processed.media_type)
    };
    Ok(Some((description, processed.image)))
}

pub(super) async fn read_file(
    path: &Path,
    offset: Option<usize>,
    limit: Option<usize>,
) -> io::Result<String> {
    read_file_with_context(path, offset, limit, None)
        .await
        .map(|(content, _, _)| content)
}

pub(super) async fn read_file_with_context(
    path: &Path,
    offset: Option<usize>,
    limit: Option<usize>,
    byte_offset: Option<usize>,
) -> io::Result<(String, String, usize)> {
    let first_line = offset.unwrap_or(1);
    if first_line == 0 || limit == Some(0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "offset and limit must be greater than zero",
        ));
    }
    let file = tokio::fs::File::open(path).await?;
    let mut reader = BufReader::new(file);
    let mut line = String::new();
    let mut preceding_content = String::new();
    for _ in 1..first_line {
        line.clear();
        if reader.read_line(&mut line).await? == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "offset is beyond the end of the file",
            ));
        }
        preceding_content.push_str(&line);
    }
    let line_limit = limit.unwrap_or(1000).min(1000);
    let byte_limit = 20 * 1024;
    let mut content = String::new();
    let mut line_count = 0;
    for line_number in 0..line_limit {
        line.clear();
        if reader.read_line(&mut line).await? == 0 {
            if line_number == 0 && (first_line > 1 || byte_offset.unwrap_or(0) > 0) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "offset is beyond the end of the file",
                ));
            }
            return Ok((content, preceding_content, line_count));
        }
        let current_line = first_line + line_number;
        line_count += 1;
        let start = if line_number == 0 {
            byte_offset.unwrap_or(0)
        } else {
            0
        };
        if start >= line.len() && start > 0 || !line.is_char_boundary(start) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "byteOffset must be a character boundary within the first line",
            ));
        }
        if line_number == 0 {
            preceding_content.push_str(&line[..start]);
        }
        let available = byte_limit - content.len();
        let mut end = (start + available).min(line.len());
        while !line.is_char_boundary(end) {
            end -= 1;
        }
        content.push_str(&line[start..end]);
        if end < line.len() {
            write!(
                content,
                "\n[Line {current_line} continues. Use offset={current_line}, byteOffset={end}.]"
            )
            .expect("writing to a string succeeds");
            return Ok((content, preceding_content, line_count));
        }
        if content.len() == byte_limit {
            break;
        }
    }
    if !reader.fill_buf().await?.is_empty() {
        let next_line = first_line + content.bytes().filter(|byte| *byte == b'\n').count();
        write!(content, "\n[More lines remain. Use offset={next_line}.]")
            .expect("writing to a string succeeds");
    }
    Ok((content, preceding_content, line_count))
}
