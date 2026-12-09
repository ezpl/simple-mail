//! Contact pictures: only raster formats are decoded (PNG, JPEG, GIF's first frame, WebP, BMP),
//! then centre-cropped to a square, scaled to at most 256 px, flattened onto white and re-encoded
//! as JPEG under a size cap. Anything else, SVG included, is refused.

use base64::Engine;
use image::{imageops::FilterType, ImageFormat};

const MAX_PX: u32 = 256;
/// Largest stored picture, before base64.
const MAX_BYTES: usize = 48 * 1024;
/// Largest source accepted, and the decoder's own bounds against oversized images.
pub const MAX_INPUT_BYTES: usize = 8 * 1024 * 1024;
const MAX_SOURCE_SIDE: u32 = 8192;

/// The picture as a `data:image/jpeg;base64,…` URI, or `None` when it is not a raster image this
/// app decodes.
pub fn normalise_bytes(bytes: &[u8]) -> Option<String> {
    if bytes.is_empty() || bytes.len() > MAX_INPUT_BYTES {
        return None;
    }
    let format = image::guess_format(bytes).ok()?;
    if !matches!(format, ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::Gif | ImageFormat::WebP | ImageFormat::Bmp) {
        return None;
    }
    let mut reader = image::ImageReader::with_format(std::io::Cursor::new(bytes), format);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_SOURCE_SIDE);
    limits.max_image_height = Some(MAX_SOURCE_SIDE);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    let img = reader.decode().ok()?;

    let side = img.width().min(img.height());
    if side == 0 {
        return None;
    }
    let square = img.crop_imm((img.width() - side) / 2, (img.height() - side) / 2, side, side);
    let square = if side > MAX_PX { square.resize_exact(MAX_PX, MAX_PX, FilterType::Lanczos3) } else { square };

    let rgba = square.to_rgba8();
    let mut rgb = image::RgbImage::new(rgba.width(), rgba.height());
    for (src, dst) in rgba.pixels().zip(rgb.pixels_mut()) {
        let a = src[3] as u32;
        for i in 0..3 {
            dst[i] = ((src[i] as u32 * a + 255 * (255 - a)) / 255) as u8;
        }
    }

    for quality in [90u8, 80, 70, 60, 50, 40] {
        let mut out = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality).encode_image(&rgb).ok()?;
        if out.len() <= MAX_BYTES {
            return Some(format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(out)));
        }
    }
    None
}

/// A `data:…;base64,…` URI decoded and passed through [`normalise_bytes`].
pub fn normalise_data_uri(uri: &str) -> Option<String> {
    let rest = uri.trim().strip_prefix("data:")?;
    let (_, b64) = rest.split_once(";base64,")?;
    let clean: String = b64.chars().filter(|c| !c.is_whitespace()).collect();
    let bytes = base64::engine::general_purpose::STANDARD.decode(clean).ok()?;
    normalise_bytes(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crops_scales_and_refuses_svg() {
        let mut png = Vec::new();
        image::RgbaImage::from_pixel(600, 300, image::Rgba([10, 120, 200, 255]))
            .write_to(&mut std::io::Cursor::new(&mut png), ImageFormat::Png)
            .unwrap();
        let uri = normalise_bytes(&png).expect("png decodes");
        let jpeg = base64::engine::general_purpose::STANDARD.decode(uri.strip_prefix("data:image/jpeg;base64,").unwrap()).unwrap();
        let out = image::load_from_memory(&jpeg).unwrap();
        assert_eq!((out.width(), out.height()), (256, 256));
        assert!(normalise_bytes(b"<svg xmlns=\"http://www.w3.org/2000/svg\"><rect width=\"9\" height=\"9\"/></svg>").is_none());
    }
}
