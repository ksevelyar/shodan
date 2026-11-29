use std::io;

const MAXIMUM_IMAGE_DIMENSION_PIXELS: u32 = 8_000;

pub(super) struct ProcessedImage {
    pub image: super::Image,
    pub media_type: &'static str,
    pub original_width: u32,
    pub original_height: u32,
    pub converted: bool,
}

pub(super) fn process_image(
    bytes: Vec<u8>,
    format: image::ImageFormat,
) -> io::Result<ProcessedImage> {
    use base64::Engine;
    use image::{GenericImageView, Pixel};

    let media_type = match format {
        image::ImageFormat::Png => "image/png",
        image::ImageFormat::Jpeg => "image/jpeg",
        image::ImageFormat::Gif => "image/gif",
        image::ImageFormat::WebP => "image/webp",
        image::ImageFormat::Bmp => "image/bmp",
        _ => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "unsupported image format",
            ));
        }
    };
    let reader = image::ImageReader::with_format(std::io::Cursor::new(&bytes), format);
    let (width, height) = reader.into_dimensions().map_err(io::Error::other)?;
    if width > MAXIMUM_IMAGE_DIMENSION_PIXELS || height > MAXIMUM_IMAGE_DIMENSION_PIXELS {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "image exceeds the 8000 pixels dimension limit",
        ));
    }
    let image = image::load_from_memory_with_format(&bytes, format).map_err(io::Error::other)?;
    let (width, height) = image.dimensions();
    let converted = width > 2000
        || height > 2000
        || bytes.len() > 2_000_000
        || format == image::ImageFormat::Bmp;
    let (bytes, media_type, output_width, output_height) = if converted {
        let image = if image.color().has_alpha() {
            let mut pixels = image.into_rgba8();
            for pixel in pixels.pixels_mut() {
                let mut background = image::Rgba([255, 255, 255, 255]);
                background.blend(pixel);
                *pixel = background;
            }
            image::DynamicImage::ImageRgba8(pixels)
        } else {
            image
        };
        let image = if width > 2000 || height > 2000 {
            image.resize(2000, 2000, image::imageops::FilterType::Lanczos3)
        } else {
            image
        };
        let (output_width, output_height) = image.dimensions();
        let mut output = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut output, 90)
            .encode_image(&image.into_rgb8())
            .map_err(io::Error::other)?;
        (output, "image/jpeg", output_width, output_height)
    } else {
        (bytes, media_type, width, height)
    };
    Ok(ProcessedImage {
        image: super::Image {
            url: format!(
                "data:{media_type};base64,{}",
                base64::engine::general_purpose::STANDARD.encode(bytes)
            ),
            width: output_width,
            height: output_height,
        },
        media_type,
        original_width: width,
        original_height: height,
        converted,
    })
}
