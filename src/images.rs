pub(crate) const MAXIMUM_IMAGE_BYTES: usize = 32 * 1024 * 1024;
pub(crate) const MAXIMUM_IMAGE_DIMENSION_PIXELS: u32 = 8_000;

pub(crate) fn get_media_type(bytes: &[u8]) -> Result<&'static str, String> {
    if bytes.len() > MAXIMUM_IMAGE_BYTES {
        return Err("image exceeds the 32 MiB input limit".to_owned());
    }
    let format =
        image::guess_format(bytes).map_err(|error| format!("invalid image data: {error}"))?;
    let media_type = match format {
        image::ImageFormat::Png => "image/png",
        image::ImageFormat::Jpeg => "image/jpeg",
        image::ImageFormat::Gif => "image/gif",
        image::ImageFormat::WebP => "image/webp",
        _ => return Err("unsupported image format".to_owned()),
    };
    let (width, height) = image::ImageReader::with_format(std::io::Cursor::new(bytes), format)
        .into_dimensions()
        .map_err(|error| format!("invalid image data: {error}"))?;
    if width > MAXIMUM_IMAGE_DIMENSION_PIXELS || height > MAXIMUM_IMAGE_DIMENSION_PIXELS {
        return Err("image exceeds the 8000 pixels dimension limit".to_owned());
    }
    Ok(media_type)
}
