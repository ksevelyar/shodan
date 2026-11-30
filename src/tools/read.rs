use std::{io, path::Path};

use tokio::io::{AsyncBufReadExt, BufReader};

pub(super) fn describe() -> serde_json::Value {
    serde_json::json!({"type":"function","function":{"name":"read","description":"Read a text file or image. Use this tool instead of cat or sed to inspect files.","parameters":{"type":"object","properties":{"path":{"type":"string","description":"File path"},"offset":{"type":"integer","description":"First line, starting at 1 for text files"},"limit":{"type":"integer","description":"Maximum number of lines for text files"}},"required":["path"]}}})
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
    read_file_with_context(path, offset, limit)
        .await
        .map(|(content, _)| content)
}

pub(super) async fn read_file_with_context(
    path: &Path,
    offset: Option<usize>,
    limit: Option<usize>,
) -> io::Result<(String, String)> {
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
    let mut content = String::new();
    for line_number in 0..limit.unwrap_or(usize::MAX) {
        line.clear();
        if reader.read_line(&mut line).await? == 0 {
            if line_number == 0 && first_line > 1 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "offset is beyond the end of the file",
                ));
            }
            break;
        }
        content.push_str(&line);
    }
    Ok((content, preceding_content))
}
