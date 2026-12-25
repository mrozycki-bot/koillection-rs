use std::collections::BTreeMap;
use std::fs;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

use image::ImageFormat;
use zip::ZipArchive;

use crate::services::avif;
use crate::services::upload::generate_random_stem;

/// Maximum image width or height allowed inside an import archive (`ImportArchiveReader::MAX_DIMENSION`).
pub const MAX_DIMENSION: u32 = 8000;

/// Maximum total decompressed bytes relative to compressed archive size (`ImportArchiveReader::MAX_DECOMPRESSION_RATIO`).
pub const MAX_DECOMPRESSION_RATIO: u64 = 2;

/// Hard upper bound on total uncompressed bytes extracted from a single archive (100 MiB).
pub const MAX_UNCOMPRESSED_BYTES: u64 = 100 * 1024 * 1024;

const ALLOWED_EXTENSIONS: [&str; 5] = ["png", "jpg", "jpeg", "webp", "avif"];
const CHUNK_SIZE: usize = 8192;

#[derive(Debug, Clone)]
pub struct ExtractedArchiveEntry {
    pub path: Option<PathBuf>,
    pub mime_type: Option<String>,
    pub error: Option<String>,
}

/// Validates that a ZIP entry path cannot traverse outside the extraction directory.
/// Matches Legacy PHP `ImportArchiveReader::isSafeEntry`.
pub fn is_safe_zip_entry(entry: &str) -> bool {
    if entry.is_empty() || entry.starts_with('/') || entry.contains('\\') || entry.contains('\0') {
        return false;
    }

    !entry.split('/').any(|segment| segment == "..")
}

/// Extracts image files from a ZIP archive into `dest_dir` with hardened security checks:
/// - Rejects path traversal (`..`, absolute paths, backslashes, NUL bytes)
/// - Enforces ZIP-bomb decompression ratio (`MAX_DECOMPRESSION_RATIO = 2`) and hard byte cap
/// - Validates file extension, image magic bytes, and `MAX_DIMENSION = 8000`px
pub fn extract_images_zip(
    archive_bytes: &[u8],
    dest_dir: &Path,
) -> BTreeMap<String, ExtractedArchiveEntry> {
    let mut entries = BTreeMap::new();

    let Ok(mut archive) = ZipArchive::new(Cursor::new(archive_bytes)) else {
        return entries;
    };

    if fs::create_dir_all(dest_dir).is_err() {
        return entries;
    }

    let max_bytes = (archive_bytes.len() as u64)
        .saturating_mul(MAX_DECOMPRESSION_RATIO)
        .min(MAX_UNCOMPRESSED_BYTES);
    let mut bytes_read: u64 = 0;

    for index in 0..archive.len() {
        let Ok(mut file) = archive.by_index(index) else {
            continue;
        };

        let name = file.name().to_string();
        if name.ends_with('/') || !is_safe_zip_entry(&name) {
            continue;
        }

        let ext = Path::new(&name)
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();

        if !ALLOWED_EXTENSIONS.contains(&ext.as_str()) {
            entries.insert(
                name,
                ExtractedArchiveEntry {
                    path: None,
                    mime_type: None,
                    error: Some("error.import.invalid_image_type".to_string()),
                },
            );
            continue;
        }

        if bytes_read > max_bytes {
            entries.insert(
                name,
                ExtractedArchiveEntry {
                    path: None,
                    mime_type: None,
                    error: Some("error.import.archive_too_large".to_string()),
                },
            );
            continue;
        }

        let mut buf = Vec::new();
        let mut chunk = [0u8; CHUNK_SIZE];
        let mut error: Option<String> = None;

        loop {
            match file.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    bytes_read = bytes_read.saturating_add(n as u64);
                    if bytes_read > max_bytes {
                        error = Some("error.import.archive_too_large".to_string());
                        break;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                }
                Err(_) => {
                    error = Some("error.import.invalid_image_type".to_string());
                    break;
                }
            }
        }

        if let Some(err) = error {
            entries.insert(
                name,
                ExtractedArchiveEntry {
                    path: None,
                    mime_type: None,
                    error: Some(err),
                },
            );
            continue;
        }

        match validate_image_bytes(&buf) {
            Ok(mime_type) => {
                let disk_name = format!("{}.{ext}", generate_random_stem());
                let disk_path = dest_dir.join(disk_name);
                if fs::write(&disk_path, &buf).is_ok() {
                    entries.insert(
                        name,
                        ExtractedArchiveEntry {
                            path: Some(disk_path),
                            mime_type: Some(mime_type.to_string()),
                            error: None,
                        },
                    );
                } else {
                    entries.insert(
                        name,
                        ExtractedArchiveEntry {
                            path: None,
                            mime_type: None,
                            error: Some("error.import.invalid_image_type".to_string()),
                        },
                    );
                }
            }
            Err(err_code) => {
                entries.insert(
                    name,
                    ExtractedArchiveEntry {
                        path: None,
                        mime_type: None,
                        error: Some(err_code.to_string()),
                    },
                );
            }
        }
    }

    entries
}

/// Validates image magic bytes and checks dimensions against `MAX_DIMENSION`.
/// Returns the verified MIME type on success or an error code string on failure.
pub fn validate_image_bytes(bytes: &[u8]) -> Result<&'static str, &'static str> {
    let format = image::guess_format(bytes).map_err(|_| "error.import.invalid_image_type")?;
    let mime = match format {
        ImageFormat::Png => "image/png",
        ImageFormat::Jpeg => "image/jpeg",
        ImageFormat::WebP => "image/webp",
        ImageFormat::Avif => "image/avif",
        _ => return Err("error.import.invalid_image_type"),
    };

    let dimensions = match format {
        ImageFormat::Avif => avif::dimensions(bytes),
        _ => image::ImageReader::with_format(Cursor::new(bytes), format).into_dimensions(),
    };
    let (width, height) = dimensions.map_err(|_| "error.import.invalid_image_type")?;

    if width == 0 || height == 0 {
        return Err("error.import.invalid_image_type");
    }

    if width > MAX_DIMENSION || height > MAX_DIMENSION {
        return Err("error.import.image_too_large");
    }

    Ok(mime)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{DynamicImage, ImageBuffer, Rgb};
    use std::io::Write;
    use tempfile::tempdir;
    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, ZipWriter};

    fn make_png(width: u32, height: u32) -> Vec<u8> {
        let img = ImageBuffer::from_fn(width, height, |x, y| {
            Rgb([
                ((x * 13 + y * 7) & 0xff) as u8,
                ((x * 5 + y * 11) & 0xff) as u8,
                ((x * 17 + y * 3) & 0xff) as u8,
            ])
        });
        let dyn_img = DynamicImage::ImageRgb8(img);
        let mut cursor = Cursor::new(Vec::new());
        dyn_img.write_to(&mut cursor, ImageFormat::Png).unwrap();
        cursor.into_inner()
    }

    fn make_zip(files: &[(&str, &[u8], CompressionMethod)]) -> Vec<u8> {
        let cursor = Cursor::new(Vec::new());
        let mut zip = ZipWriter::new(cursor);
        for (name, data, method) in files {
            let opts = SimpleFileOptions::default().compression_method(*method);
            zip.start_file(*name, opts).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn safe_zip_entry_rejects_traversal_and_unsafe_paths() {
        assert!(is_safe_zip_entry("cover.png"));
        assert!(is_safe_zip_entry("sub/folder/cover.jpg"));
        assert!(!is_safe_zip_entry(""));
        assert!(!is_safe_zip_entry("/etc/passwd"));
        assert!(!is_safe_zip_entry("../evil.png"));
        assert!(!is_safe_zip_entry("a/../../evil.png"));
        assert!(!is_safe_zip_entry("sub\\evil.png"));
        assert!(!is_safe_zip_entry("cover\0.png"));
    }

    #[test]
    fn extracts_valid_image_zip() {
        let dir = tempdir().unwrap();
        let png = make_png(64, 64);
        let zip_bytes = make_zip(&[("cover.png", &png, CompressionMethod::Stored)]);

        let extracted = extract_images_zip(&zip_bytes, dir.path());
        assert_eq!(extracted.len(), 1);
        let entry = extracted.get("cover.png").unwrap();
        assert!(entry.error.is_none());
        assert_eq!(entry.mime_type.as_deref(), Some("image/png"));
        assert!(entry.path.as_ref().unwrap().exists());
    }

    #[test]
    fn rejects_zip_bomb_exceeding_decompression_ratio() {
        let dir = tempdir().unwrap();
        // Highly compressible payload (500 KB of zeroes) compresses to < 1 KB -> ratio >> 2
        let bomb = vec![0u8; 500_000];
        let zip_bytes = make_zip(&[("bomb.png", &bomb, CompressionMethod::Deflated)]);
        assert!((zip_bytes.len() as u64) * MAX_DECOMPRESSION_RATIO < bomb.len() as u64);

        let extracted = extract_images_zip(&zip_bytes, dir.path());
        let entry = extracted.get("bomb.png").unwrap();
        assert!(entry.path.is_none());
        assert_eq!(
            entry.error.as_deref(),
            Some("error.import.archive_too_large")
        );
    }

    #[test]
    fn skips_path_traversal_entries_and_rejects_non_images() {
        let dir = tempdir().unwrap();
        let png = make_png(16, 16);
        let zip_bytes = make_zip(&[
            ("../escape.png", &png, CompressionMethod::Stored),
            ("script.php", b"<?php echo 1;", CompressionMethod::Stored),
            ("fake.png", b"not actually a png", CompressionMethod::Stored),
        ]);

        let extracted = extract_images_zip(&zip_bytes, dir.path());
        assert!(!extracted.contains_key("../escape.png"));
        assert_eq!(
            extracted.get("script.php").unwrap().error.as_deref(),
            Some("error.import.invalid_image_type")
        );
        assert_eq!(
            extracted.get("fake.png").unwrap().error.as_deref(),
            Some("error.import.invalid_image_type")
        );
    }

    #[test]
    fn rejects_image_exceeding_max_dimension() {
        let oversized_png = make_png(8001, 1);
        let res = validate_image_bytes(&oversized_png);
        assert_eq!(res, Err("error.import.image_too_large"));
    }
}
