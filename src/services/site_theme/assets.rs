use std::io::Cursor;

use image::{GenericImageView, ImageFormat, ImageReader, Limits};
use laravel::storage;
use uuid::Uuid;

use crate::config::filesystems::PUBLIC_SITE_ASSETS_DISK;
use crate::services::crm_funnel::field_error;
use crate::support::i18n::*;

pub const MAX_LOGO_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_FAVICON_BYTES: usize = 512 * 1024;
const MIN_IMAGE_DIM: u32 = 16;
const MAX_LOGO_DIM: u32 = 2048;
const MAX_FAVICON_DIM: u32 = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssetKind {
    Logo,
    Favicon,
}

impl AssetKind {
    pub fn field_name(self) -> &'static str {
        match self {
            Self::Logo => "logo",
            Self::Favicon => "favicon",
        }
    }

    pub fn max_bytes(self) -> usize {
        match self {
            Self::Logo => MAX_LOGO_BYTES,
            Self::Favicon => MAX_FAVICON_BYTES,
        }
    }

    pub fn max_dim(self) -> u32 {
        match self {
            Self::Logo => MAX_LOGO_DIM,
            Self::Favicon => MAX_FAVICON_DIM,
        }
    }
}

pub struct SanitizedImage {
    pub bytes: Vec<u8>,
    pub mime_type: &'static str,
    pub width: i32,
    pub height: i32,
}

/// Sniffs raster image format from magic bytes. Explicitly rejects SVG and non-raster formats.
pub fn sniff_raster_image_format(bytes: &[u8]) -> Option<ImageFormat> {
    let trimmed = bytes
        .iter()
        .copied()
        .skip_while(|b| b.is_ascii_whitespace())
        .take(16)
        .collect::<Vec<u8>>();
    if trimmed.starts_with(b"<") {
        return None;
    }
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(ImageFormat::Png)
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some(ImageFormat::Jpeg)
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some(ImageFormat::WebP)
    } else {
        None
    }
}

/// Validates, decodes, dimension-checks, and re-encodes an uploaded logo or favicon to PNG,
/// stripping all EXIF/GPS/XMP/text metadata.
pub fn sanitize_image_upload(bytes: &[u8], kind: AssetKind) -> laravel::Result<SanitizedImage> {
    let field = kind.field_name();
    if bytes.is_empty() {
        return Err(field_error(field, SITE_THEME_IMAGE_EMPTY_PT_BR));
    }
    if bytes.len() > kind.max_bytes() {
        return Err(field_error(field, SITE_THEME_IMAGE_TOO_LARGE_PT_BR));
    }
    let Some(format) = sniff_raster_image_format(bytes) else {
        return Err(field_error(field, SITE_THEME_IMAGE_FORMAT_PT_BR));
    };
    let max_dim = kind.max_dim();
    let (width, height) = ImageReader::with_format(Cursor::new(bytes), format)
        .into_dimensions()
        .map_err(|_| field_error(field, SITE_THEME_IMAGE_CORRUPT_PT_BR))?;
    if width < MIN_IMAGE_DIM || height < MIN_IMAGE_DIM || width > max_dim || height > max_dim {
        return Err(field_error(field, SITE_THEME_IMAGE_DIMENSIONS_PT_BR));
    }

    let img = decode_within_limits(bytes, format, (width, height), kind)?;
    let mut clean_png = Vec::new();
    img.write_to(&mut Cursor::new(&mut clean_png), ImageFormat::Png)
        .map_err(|_| field_error(field, SITE_THEME_IMAGE_CORRUPT_PT_BR))?;

    Ok(SanitizedImage {
        bytes: clean_png,
        mime_type: "image/png",
        width: width as i32,
        height: height as i32,
    })
}

/// Decodes with allocation limits and rejects an image whose decoded size differs from its header.
fn decode_within_limits(
    bytes: &[u8],
    format: ImageFormat,
    (width, height): (u32, u32),
    kind: AssetKind,
) -> laravel::Result<image::DynamicImage> {
    let field = kind.field_name();
    let max_dim = kind.max_dim();
    let mut limits = Limits::default();
    limits.max_image_width = Some(max_dim);
    limits.max_image_height = Some(max_dim);
    limits.max_alloc = Some(32 * 1024 * 1024);
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits);
    let img = reader
        .decode()
        .map_err(|_| field_error(field, SITE_THEME_IMAGE_CORRUPT_PT_BR))?;
    let (decoded_w, decoded_h) = img.dimensions();
    if decoded_w != width || decoded_h != height {
        return Err(field_error(field, SITE_THEME_IMAGE_CORRUPT_PT_BR));
    }
    Ok(img)
}

pub async fn store_public_asset(firm_id: i64, kind: AssetKind, bytes: Vec<u8>) -> laravel::Result<String> {
    let path = format!("firms/{firm_id}/{}-{}.png", kind.field_name(), Uuid::new_v4());
    storage::disk(PUBLIC_SITE_ASSETS_DISK)?.put(&path, bytes).await?;
    Ok(path)
}

pub async fn delete_public_asset(path: Option<&str>) {
    if let Some(path) = path
        && let Ok(disk) = storage::disk(PUBLIC_SITE_ASSETS_DISK)
    {
        let _ = disk.delete(path).await;
    }
}
