use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};

use image::codecs::avif::AvifEncoder;
use image::imageops::FilterType;
use image::metadata::Orientation;
use image::{DynamicImage, ImageFormat, ImageResult};
use rand::distributions::Alphanumeric;
use rand::Rng;

use crate::api::error::ApiError;
use crate::services::avif;

/// Exact extension allowlist matching Legacy PHP `ImageHandler::ALLOWED_EXTENSIONS`.
pub const ALLOWED_EXTENSIONS: [&str; 24] = [
    "png", "jpg", "jpeg", "gif", "webp", "avif", "mp4", "webm", "mp3", "ogg", "wav", "flac", "pdf",
    "txt", "csv", "odt", "ods", "docx", "xlsx", "pptx", "zip", "7z", "tar", "gz",
];

pub const IMAGE_MIME_TYPES: [&str; 4] = ["image/png", "image/jpeg", "image/webp", "image/avif"];
pub const VIDEO_MIME_TYPES: [&str; 2] = ["video/mp4", "video/webm"];

/// From 1 (slow) to 10. Both thumbnails of a photo take about 0.1 seconds together, instead of 1 second
/// at speed 4, and are only about 10 percent larger.
const AVIF_SPEED: u8 = 9;
const AVIF_QUALITY: u8 = 80;

/// Folder in the uploads folder with the images of CSV imports that are not finished. They are private
/// to the user who uploaded them, and temporary.
pub const IMPORT_DRAFTS_DIR: &str = ".import_drafts";

/// Saves a raw uploaded file (for `file` or `video` datum uploads), checking disk quota
/// and extension allowlist (`.bin` fallback). Returns the relative path `uploads/{user_id}/{20-char}.{ext}`.
pub fn save_raw_file(
    uploads_dir: &Path,
    user_id: &str,
    disk_space_allowed: i64,
    bytes: &[u8],
    filename: Option<&str>,
    content_type: Option<&str>,
) -> Result<String, ApiError> {
    check_disk_quota(uploads_dir, user_id, disk_space_allowed, bytes.len() as u64)?;

    let ext = safe_extension(filename, content_type);
    let stem = generate_random_stem();
    let file_name = format!("{stem}.{ext}");
    let relative_path = format!("uploads/{user_id}/{file_name}");

    let user_dir = uploads_dir.join(user_id);
    fs::create_dir_all(&user_dir)
        .map_err(|err| ApiError::internal(format!("Failed to create uploads dir: {err}")))?;

    let disk_path = user_dir.join(&file_name);
    fs::write(&disk_path, bytes)
        .map_err(|err| ApiError::internal(format!("Failed to write uploaded file: {err}")))?;

    Ok(relative_path)
}

/// Result of saving an uploaded image (and optional thumbnails).
#[derive(Debug, Clone)]
pub struct UploadedImagePaths {
    pub image: String,
    pub small_thumbnail: Option<String>,
    pub large_thumbnail: Option<String>,
}

impl UploadedImagePaths {
    /// Deletes the image and its thumbnails from disk.
    pub fn unlink(&self, uploads_dir: &Path) {
        unlink_upload(uploads_dir, Some(&self.image));
        unlink_upload(uploads_dir, self.small_thumbnail.as_deref());
        unlink_upload(uploads_dir, self.large_thumbnail.as_deref());
    }
}

/// Generates a 20-character random alphanumeric filename stem (matching `RandomStringGenerator::generate(20)`).
pub fn generate_random_stem() -> String {
    rand::thread_rng()
        .sample_iter(&Alphanumeric)
        .take(20)
        .map(char::from)
        .collect()
}

/// Returns a safe lowercase extension from the allowlist, falling back to `"bin"`.
pub fn safe_extension(filename: Option<&str>, content_type: Option<&str>) -> String {
    if let Some(ct) = content_type {
        let mapped = match ct.to_ascii_lowercase().as_str() {
            "image/png" => Some("png"),
            "image/jpeg" | "image/jpg" => Some("jpg"),
            "image/webp" => Some("webp"),
            "image/gif" => Some("gif"),
            "image/avif" => Some("avif"),
            _ => None,
        };
        if let Some(ext) = mapped {
            return ext.to_string();
        }
    }

    if let Some(name) = filename {
        if let Some(ext) = Path::new(name).extension().and_then(|e| e.to_str()) {
            let lower = ext.to_ascii_lowercase();
            if ALLOWED_EXTENSIONS.contains(&lower.as_str()) {
                return lower;
            }
        }
    }

    "bin".to_string()
}

/// Resolves a relative DB upload path (e.g. `uploads/{user_id}/{file}`) to a filesystem path under `uploads_dir`.
pub fn resolve_upload_disk_path(uploads_dir: &Path, relative_path: &str) -> PathBuf {
    let stripped = relative_path
        .trim_start_matches('/')
        .strip_prefix("uploads/")
        .unwrap_or(relative_path.trim_start_matches('/'));
    uploads_dir.join(stripped)
}

/// Unlinks an uploaded file from disk if it exists.
pub fn unlink_upload(uploads_dir: &Path, relative_path: Option<&str>) {
    if let Some(rel) = relative_path {
        if rel.is_empty() {
            return;
        }
        let disk_path = resolve_upload_disk_path(uploads_dir, rel);
        let _ = fs::remove_file(disk_path);
    }
}

/// Calculates total bytes currently used inside a user's upload directory.
pub fn user_used_disk_space(uploads_dir: &Path, user_id: &str) -> u64 {
    let dir = uploads_dir.join(user_id);
    dir_size(&dir)
}

fn dir_size(path: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            total = total.saturating_add(dir_size(&p));
        } else if let Ok(meta) = entry.metadata() {
            total = total.saturating_add(meta.len());
        }
    }
    total
}

/// Checks whether the user has enough remaining disk quota for `incoming_bytes`.
pub fn check_disk_quota(
    uploads_dir: &Path,
    user_id: &str,
    disk_space_allowed: i64,
    incoming_bytes: u64,
) -> Result<(), ApiError> {
    if disk_space_allowed <= 0 {
        return Err(ApiError::unprocessable(
            "Not enough disk space available.",
            vec![],
        ));
    }
    let used = user_used_disk_space(uploads_dir, user_id);
    if used.saturating_add(incoming_bytes) > disk_space_allowed as u64 {
        return Err(ApiError::unprocessable(
            "Not enough disk space available.",
            vec![],
        ));
    }
    Ok(())
}

/// Reads EXIF orientation tag (1..=8) from raw image bytes.
pub fn read_exif_orientation(bytes: &[u8]) -> u32 {
    let mut cursor = Cursor::new(bytes);
    let Ok(exif) = exif::Reader::new().read_from_container(&mut cursor) else {
        return 1;
    };
    exif.get_field(exif::Tag::Orientation, exif::In::PRIMARY)
        .and_then(|f| f.value.get_uint(0))
        .unwrap_or(1)
}

/// Decodes an image and turns or mirrors it as its EXIF orientation says, so that it looks like the
/// original in a browser. Images that are encoded again lose their EXIF data.
pub fn decode_image(bytes: &[u8]) -> ImageResult<DynamicImage> {
    if image::guess_format(bytes)? == ImageFormat::Avif {
        // AVIF images have an orientation of their own, and browsers ignore the one in the EXIF data
        return avif::decode(bytes);
    }
    let mut img = image::load_from_memory(bytes)?;
    let orientation = u8::try_from(read_exif_orientation(bytes))
        .ok()
        .and_then(Orientation::from_exif);
    if let Some(orientation) = orientation {
        img.apply_orientation(orientation);
    }
    Ok(img)
}

/// Saves a collection cover image: validates image, checks disk quota, crops to `200x200`,
/// and stores at `uploads/{user_id}/{20-char}.{ext}` (no leading slash).
pub fn save_collection_image(
    uploads_dir: &Path,
    user_id: &str,
    disk_space_allowed: i64,
    bytes: &[u8],
    filename: Option<&str>,
    content_type: Option<&str>,
) -> Result<String, ApiError> {
    check_disk_quota(uploads_dir, user_id, disk_space_allowed, bytes.len() as u64)?;

    let oriented = decode_image(bytes)
        .map_err(|_| ApiError::unprocessable("Invalid or unsupported image file.", vec![]))?;

    let cropped = oriented.resize_to_fill(200, 200, FilterType::Lanczos3);

    let ext = safe_extension(filename, content_type);
    let (format, final_ext) = resolve_output_format(&ext);
    let stem = generate_random_stem();
    let file_name = format!("{stem}.{final_ext}");
    let relative_path = format!("uploads/{user_id}/{file_name}");

    let user_dir = uploads_dir.join(user_id);
    fs::create_dir_all(&user_dir)
        .map_err(|err| ApiError::internal(format!("Failed to create uploads dir: {err}")))?;

    let disk_path = user_dir.join(&file_name);
    let encoded = encode_image(&cropped, format)?;
    fs::write(&disk_path, &encoded)
        .map_err(|err| ApiError::internal(format!("Failed to write uploaded image: {err}")))?;

    Ok(relative_path)
}

/// Saves an item image along with `300px` (`_small`) and `600px` (`_large`) thumbnails
/// matching Legacy PHP `ImageHandler` + `ThumbnailGenerator` parity.
pub fn save_item_image(
    uploads_dir: &Path,
    user_id: &str,
    disk_space_allowed: i64,
    bytes: &[u8],
    filename: Option<&str>,
    content_type: Option<&str>,
    configured_thumb_format: Option<&str>,
) -> Result<UploadedImagePaths, ApiError> {
    check_disk_quota(uploads_dir, user_id, disk_space_allowed, bytes.len() as u64)?;

    let oriented = decode_image(bytes)
        .map_err(|_| ApiError::unprocessable("Invalid or unsupported image file.", vec![]))?;

    let ext = safe_extension(filename, content_type);
    let stem = generate_random_stem();
    let file_name = format!("{stem}.{ext}");
    let relative_path = format!("uploads/{user_id}/{file_name}");

    let user_dir = uploads_dir.join(user_id);
    fs::create_dir_all(&user_dir)
        .map_err(|err| ApiError::internal(format!("Failed to create uploads dir: {err}")))?;

    let orig_disk_path = user_dir.join(&file_name);
    fs::write(&orig_disk_path, bytes)
        .map_err(|err| ApiError::internal(format!("Failed to write uploaded image: {err}")))?;

    let thumb_ext_raw = configured_thumb_format
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&ext);
    let (thumb_format, thumb_ext) = resolve_output_format(thumb_ext_raw);

    let mut saved = UploadedImagePaths {
        image: relative_path,
        small_thumbnail: None,
        large_thumbnail: None,
    };
    let thumbnail = |size: &str, width: u32| {
        generate_thumbnail_file(
            &oriented,
            bytes.len(),
            &user_dir,
            user_id,
            &format!("{stem}_{size}.{thumb_ext}"),
            width,
            thumb_format,
        )
    };
    let result = thumbnail("small", 300).and_then(|small| {
        saved.small_thumbnail = small;
        saved.large_thumbnail = thumbnail("large", 600)?;
        Ok(())
    });
    if let Err(err) = result {
        saved.unlink(uploads_dir);
        return Err(err);
    }
    Ok(saved)
}

/// Saves an image along with only a `300px` (`_small`) thumbnail (for entities like `Tag`, `Wish`, `Photo`).
pub fn save_image_with_small_thumbnail(
    uploads_dir: &Path,
    user_id: &str,
    disk_space_allowed: i64,
    bytes: &[u8],
    filename: Option<&str>,
    content_type: Option<&str>,
    configured_thumb_format: Option<&str>,
) -> Result<UploadedImagePaths, ApiError> {
    check_disk_quota(uploads_dir, user_id, disk_space_allowed, bytes.len() as u64)?;

    let oriented = decode_image(bytes)
        .map_err(|_| ApiError::unprocessable("Invalid or unsupported image file.", vec![]))?;

    let ext = safe_extension(filename, content_type);
    let stem = generate_random_stem();
    let file_name = format!("{stem}.{ext}");
    let relative_path = format!("uploads/{user_id}/{file_name}");

    let user_dir = uploads_dir.join(user_id);
    fs::create_dir_all(&user_dir)
        .map_err(|err| ApiError::internal(format!("Failed to create uploads dir: {err}")))?;

    let orig_disk_path = user_dir.join(&file_name);
    fs::write(&orig_disk_path, bytes)
        .map_err(|err| ApiError::internal(format!("Failed to write uploaded image: {err}")))?;

    let thumb_ext_raw = configured_thumb_format
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&ext);
    let (thumb_format, thumb_ext) = resolve_output_format(thumb_ext_raw);

    let small_thumbnail = generate_thumbnail_file(
        &oriented,
        bytes.len(),
        &user_dir,
        user_id,
        &format!("{stem}_small.{thumb_ext}"),
        300,
        thumb_format,
    )?;

    Ok(UploadedImagePaths {
        image: relative_path,
        small_thumbnail,
        large_thumbnail: None,
    })
}

/// Generates a resized thumbnail if `width > target_width` AND encoded byte size `< original_size`.
/// Returns `Ok(Some(relative_path))` when generated, or `Ok(None)` when skipped.
pub fn generate_thumbnail_file(
    img: &DynamicImage,
    original_size: usize,
    user_dir: &Path,
    user_id: &str,
    file_name: &str,
    target_width: u32,
    format: ImageFormat,
) -> Result<Option<String>, ApiError> {
    let width = img.width();
    let height = img.height();

    if width <= target_width || width == 0 || height == 0 {
        return Ok(None);
    }

    let target_height = ((height as f64) * (target_width as f64 / width as f64))
        .floor()
        .max(1.0) as u32;

    let resized = img.resize_exact(target_width, target_height, FilterType::Triangle);
    let encoded = encode_image(&resized, format)?;

    if encoded.len() >= original_size {
        return Ok(None);
    }

    let disk_path = user_dir.join(file_name);
    fs::write(&disk_path, &encoded)
        .map_err(|err| ApiError::internal(format!("Failed to write thumbnail: {err}")))?;

    Ok(Some(format!("uploads/{user_id}/{file_name}")))
}

pub fn resolve_output_format(ext: &str) -> (ImageFormat, &'static str) {
    match ext.to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" => (ImageFormat::Jpeg, "jpeg"),
        "webp" => (ImageFormat::WebP, "webp"),
        "png" => (ImageFormat::Png, "png"),
        "avif" => (ImageFormat::Avif, "avif"),
        // GIF and unknown formats
        _ => (ImageFormat::WebP, "webp"),
    }
}

fn encode_image(img: &DynamicImage, format: ImageFormat) -> Result<Vec<u8>, ApiError> {
    let mut buf = Cursor::new(Vec::new());
    let write_res = match format {
        ImageFormat::Jpeg => img.to_rgb8().write_to(&mut buf, ImageFormat::Jpeg),
        ImageFormat::Avif => {
            let encoder = AvifEncoder::new_with_speed_quality(&mut buf, AVIF_SPEED, AVIF_QUALITY);
            if img.color().has_alpha() {
                img.to_rgba8().write_with_encoder(encoder)
            } else {
                img.to_rgb8().write_with_encoder(encoder)
            }
        }
        _ => img.write_to(&mut buf, format),
    };
    write_res.map_err(|err| ApiError::internal(format!("Failed to encode image: {err}")))?;
    Ok(buf.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::codecs::jpeg::JpegEncoder;
    use image::codecs::png::PngEncoder;
    use image::codecs::webp::WebPEncoder;
    use image::{ImageBuffer, ImageEncoder, Rgb, RgbImage};
    use tempfile::tempdir;

    const CORNERS: [[u8; 3]; 4] = [[220, 30, 30], [30, 200, 30], [30, 30, 220], [230, 230, 230]];

    /// How a photo of `width` x `height` pixels is stored when a camera writes this EXIF orientation.
    /// Every corner of the photo has another color, so no two orientations look the same.
    fn stored_photo(orientation: u16, width: u32, height: u32) -> RgbImage {
        let (stored_width, stored_height) = match orientation {
            1..=4 => (width, height),
            _ => (height, width),
        };
        let (right, bottom) = (width - 1, height - 1);
        RgbImage::from_fn(stored_width, stored_height, |column, row| {
            // The EXIF standard says on which side of the photo row 0 and column 0 are
            let (x, y) = match orientation {
                1 => (column, row),                  // top, left
                2 => (right - column, row),          // top, right
                3 => (right - column, bottom - row), // bottom, right
                4 => (column, bottom - row),         // bottom, left
                5 => (row, column),                  // left, top
                6 => (right - row, column),          // right, top
                7 => (right - row, bottom - column), // right, bottom
                8 => (row, bottom - column),         // left, bottom
                _ => unreachable!(),
            };
            let corner = usize::from(x >= width / 2) + 2 * usize::from(y >= height / 2);
            Rgb(CORNERS[corner])
        })
    }

    #[track_caller]
    fn assert_upright(uploads_dir: &Path, relative_path: &str, label: &str) {
        let bytes = fs::read(resolve_upload_disk_path(uploads_dir, relative_path)).unwrap();
        let img = decode_image(&bytes).unwrap().to_rgb8();
        let (width, height) = img.dimensions();
        for (corner, color) in CORNERS.iter().enumerate() {
            let x = width / 4 + (corner as u32 % 2) * width / 2;
            let y = height / 4 + (corner as u32 / 2) * height / 2;
            let Rgb(found) = img.get_pixel(x, y);
            assert!(
                found.iter().zip(color).all(|(a, b)| a.abs_diff(*b) < 12),
                "{label}: corner {corner} is {found:?} instead of {color:?}"
            );
        }
    }

    #[test]
    fn thumbnails_and_covers_look_like_the_original_for_every_exif_orientation() {
        let dir = tempdir().unwrap();
        for orientation in 1..=8 {
            let photo = stored_photo(orientation, 640, 512);
            for format in [ImageFormat::Jpeg, ImageFormat::Png, ImageFormat::WebP] {
                let mut bytes = Vec::new();
                match format {
                    ImageFormat::Jpeg => {
                        with_exif(JpegEncoder::new(&mut bytes), &photo, orientation)
                    }
                    ImageFormat::Png => with_exif(PngEncoder::new(&mut bytes), &photo, orientation),
                    _ => with_exif(WebPEncoder::new_lossless(&mut bytes), &photo, orientation),
                }
                // Thumbnails are kept only if they are smaller than the original
                bytes.resize(bytes.len() + 100_000, 0);
                let mime = Some(format.to_mime_type());
                let label = format!("{format:?} with orientation {orientation}");

                let item = save_item_image(
                    dir.path(),
                    "user",
                    i64::MAX,
                    &bytes,
                    None,
                    mime,
                    Some("png"),
                )
                .unwrap();
                for (thumbnail, size) in [
                    (item.small_thumbnail, (300, 240)),
                    (item.large_thumbnail, (600, 480)),
                ] {
                    let thumbnail = thumbnail.unwrap();
                    let path = resolve_upload_disk_path(dir.path(), &thumbnail);
                    assert_eq!(image::image_dimensions(path).unwrap(), size, "{label}");
                    assert_upright(dir.path(), &thumbnail, &label);
                }

                let cover = save_collection_image(dir.path(), "user", i64::MAX, &bytes, None, mime)
                    .unwrap();
                assert_upright(dir.path(), &cover, &label);
            }
        }
    }

    #[test]
    fn avif_images_get_thumbnails_and_covers_as_avif() {
        let dir = tempdir().unwrap();
        let read = |path: &str| fs::read(resolve_upload_disk_path(dir.path(), path)).unwrap();
        let photo = DynamicImage::ImageRgb8(stored_photo(1, 640, 512));
        let png = encode_image(&photo, ImageFormat::Png).unwrap();
        let avif = encode_image(&photo, ImageFormat::Avif).unwrap();

        // The thumbnails have the format of the image, or the configured one
        for (bytes, mime, configured) in [
            (&avif, "image/avif", None),
            (&avif, "image/avif", Some("jpeg")),
            (&png, "image/png", Some("avif")),
        ] {
            let thumbnail_format = match configured {
                Some("jpeg") => ImageFormat::Jpeg,
                _ => ImageFormat::Avif,
            };
            let extension = configured.unwrap_or("avif");
            // Thumbnails are kept only if they are smaller than the original
            let mut bytes = bytes.clone();
            bytes.extend(b"\0\x01\x86\xA0free");
            bytes.resize(bytes.len() + 100_000 - 8, 0);

            let item = save_item_image(
                dir.path(),
                "user",
                i64::MAX,
                &bytes,
                None,
                Some(mime),
                configured,
            )
            .unwrap();
            assert_eq!(read(&item.image), bytes);
            for (thumbnail, size) in [
                (item.small_thumbnail, (300, 240)),
                (item.large_thumbnail, (600, 480)),
            ] {
                let thumbnail = thumbnail.unwrap();
                assert!(thumbnail.ends_with(&format!(".{extension}")), "{thumbnail}");
                let content = read(&thumbnail);
                assert_eq!(image::guess_format(&content).unwrap(), thumbnail_format);
                let image = decode_image(&content).unwrap();
                assert_eq!((image.width(), image.height()), size);
                assert_upright(dir.path(), &thumbnail, extension);
            }
        }

        let cover = save_collection_image(
            dir.path(),
            "user",
            i64::MAX,
            &avif,
            None,
            Some("image/avif"),
        )
        .unwrap();
        assert!(cover.ends_with(".avif"));
        assert_eq!(avif::dimensions(&read(&cover)).unwrap(), (200, 200));
        assert_upright(dir.path(), &cover, "cover");
    }

    #[test]
    fn damaged_avif_images_are_refused_and_leave_no_files_behind() {
        let dir = tempdir().unwrap();
        let photo = DynamicImage::ImageRgb8(stored_photo(1, 640, 512));
        let avif = encode_image(&photo, ImageFormat::Avif).unwrap();
        let damaged = &avif[..avif.len() - 20];

        let mime = Some("image/avif");
        let item = save_item_image(dir.path(), "user", i64::MAX, damaged, None, mime, None);
        let cover = save_collection_image(dir.path(), "user", i64::MAX, damaged, None, mime);
        for error in [
            item.map(|_| ()).unwrap_err(),
            cover.map(|_| ()).unwrap_err(),
        ] {
            assert_eq!(error.status, http::StatusCode::UNPROCESSABLE_ENTITY);
            assert_eq!(error.detail, "Invalid or unsupported image file.");
        }
        assert_eq!(user_used_disk_space(dir.path(), "user"), 0);
    }

    fn with_exif(mut encoder: impl ImageEncoder, photo: &RgbImage, orientation: u16) {
        let exif = [
            &b"MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01"[..],
            &orientation.to_be_bytes(),
            &[0; 6],
        ];
        encoder.set_exif_metadata(exif.concat()).unwrap();
        encoder
            .write_image(
                photo,
                photo.width(),
                photo.height(),
                image::ExtendedColorType::Rgb8,
            )
            .unwrap();
    }

    fn make_noisy_png(width: u32, height: u32) -> Vec<u8> {
        let img = ImageBuffer::from_fn(width, height, |x, y| {
            Rgb([
                ((x * 7 + y * 3) & 0xff) as u8,
                ((x * 11 + y * 13) & 0xff) as u8,
                ((x * 17 + y * 5) & 0xff) as u8,
            ])
        });
        let dyn_img = DynamicImage::ImageRgb8(img);
        encode_image(&dyn_img, ImageFormat::Png).unwrap()
    }

    #[test]
    fn safe_extension_enforces_allowlist_and_bin_fallback() {
        assert_eq!(safe_extension(Some("photo.PNG"), None), "png");
        assert_eq!(safe_extension(Some("evil.php"), None), "bin");
        assert_eq!(safe_extension(Some("unknown"), Some("image/jpeg")), "jpg");
    }

    #[test]
    fn generates_300px_thumbnail_and_skips_600px_for_400x400_png() {
        let dir = tempdir().unwrap();
        let png = make_noisy_png(400, 400);
        let user_id = "01950000-0000-7000-8000-000000000001";

        let paths = save_item_image(
            dir.path(),
            user_id,
            10_000_000,
            &png,
            Some("item.png"),
            Some("image/png"),
            None,
        )
        .unwrap();

        assert!(paths.image.starts_with(&format!("uploads/{user_id}/")));
        assert!(!paths.image.starts_with('/'));
        assert!(paths.small_thumbnail.is_some());
        assert!(paths.large_thumbnail.is_none());

        // Verify files exist and unlink works
        let small = paths.small_thumbnail.as_deref().unwrap();
        assert!(resolve_upload_disk_path(dir.path(), &paths.image).exists());
        assert!(resolve_upload_disk_path(dir.path(), small).exists());

        unlink_upload(dir.path(), Some(&paths.image));
        unlink_upload(dir.path(), Some(small));
        assert!(!resolve_upload_disk_path(dir.path(), &paths.image).exists());
        assert!(!resolve_upload_disk_path(dir.path(), small).exists());
    }

    #[test]
    fn a_failed_thumbnail_leaves_no_files_behind() {
        let dir = tempdir().unwrap();
        // The original is written first. Its thumbnail then fails, because WebP images can be at
        // most 16,383 pixels high
        let png = make_noisy_png(301, 16_500);

        let result = save_item_image(
            dir.path(),
            "user",
            10_000_000,
            &png,
            None,
            Some("image/png"),
            Some("webp"),
        );

        assert!(result.is_err());
        assert_eq!(user_used_disk_space(dir.path(), "user"), 0);
    }

    #[test]
    fn crops_collection_cover_to_200x200_and_enforces_quota() {
        let dir = tempdir().unwrap();
        let png = make_noisy_png(400, 300);
        let user_id = "01950000-0000-7000-8000-000000000002";

        // Quota too small
        assert!(save_collection_image(
            dir.path(),
            user_id,
            10,
            &png,
            Some("cover.png"),
            Some("image/png")
        )
        .is_err());

        // Quota sufficient
        let rel = save_collection_image(
            dir.path(),
            user_id,
            10_000_000,
            &png,
            Some("cover.png"),
            Some("image/png"),
        )
        .unwrap();
        assert!(rel.starts_with(&format!("uploads/{user_id}/")));

        let saved_bytes = fs::read(resolve_upload_disk_path(dir.path(), &rel)).unwrap();
        let saved_img = image::load_from_memory(&saved_bytes).unwrap();
        assert_eq!(saved_img.width(), 200);
        assert_eq!(saved_img.height(), 200);
    }
}
