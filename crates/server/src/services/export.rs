use std::fs;
use std::io::{Cursor, Write};
use std::path::Path;

use koillection_shared::PrintableListDto;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::api::error::ApiError;
use crate::services::upload::IMPORT_DRAFTS_DIR;

/// Formats `(item_id, item_name, collection_title)` rows into RFC 4180 CSV bytes
/// matching Legacy PHP `ToolsController::exportCsv`.
pub fn build_csv_export(rows: &[(String, String, String)]) -> Result<Vec<u8>, ApiError> {
    let mut writer = csv::WriterBuilder::new()
        .has_headers(false)
        .from_writer(Vec::new());

    for (item_id, item_name, collection_title) in rows {
        writer
            .write_record([
                item_id.as_str(),
                item_name.as_str(),
                collection_title.as_str(),
            ])
            .map_err(|err| ApiError::internal(format!("Failed to write CSV record: {err}")))?;
    }

    writer
        .into_inner()
        .map_err(|err| ApiError::internal(format!("Failed to flush CSV writer: {err}")))
}

/// Builds a ZIP archive of all files inside `uploads_dir/{user_id}` matching
/// Legacy PHP `ToolsController::exportImages`.
pub fn build_images_zip(uploads_dir: &Path, user_id: &str) -> Result<Vec<u8>, ApiError> {
    let cursor = Cursor::new(Vec::new());
    let mut zip = ZipWriter::new(cursor);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    let user_dir = uploads_dir.join(user_id);
    if user_dir.is_dir() {
        add_dir_files_flat(&mut zip, &user_dir, options)?;
    }

    let finished = zip
        .finish()
        .map_err(|err| ApiError::internal(format!("Failed to finalize images ZIP: {err}")))?;
    Ok(finished.into_inner())
}

/// Builds a ZIP archive of all uploaded files across all users (excluding temporary import drafts).
pub fn build_all_images_zip(uploads_dir: &Path) -> Result<Vec<u8>, ApiError> {
    let cursor = Cursor::new(Vec::new());
    let mut zip = ZipWriter::new(cursor);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    if uploads_dir.is_dir() {
        add_dir_files_relative(&mut zip, uploads_dir, uploads_dir, options)?;
    }

    let finished = zip
        .finish()
        .map_err(|err| ApiError::internal(format!("Failed to finalize all-images ZIP: {err}")))?;
    Ok(finished.into_inner())
}

fn add_dir_files_relative(
    zip: &mut ZipWriter<Cursor<Vec<u8>>>,
    root: &Path,
    dir: &Path,
    options: SimpleFileOptions,
) -> Result<(), ApiError> {
    let entries = fs::read_dir(dir)
        .map_err(|err| ApiError::internal(format!("Failed to read uploads directory: {err}")))?;

    let mut paths: Vec<std::path::PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    paths.sort();

    for path in paths {
        if path.file_name().and_then(|n| n.to_str()) == Some(IMPORT_DRAFTS_DIR) {
            continue;
        }
        if path.is_dir() {
            add_dir_files_relative(zip, root, &path, options)?;
        } else if path.is_file() {
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            let bytes = fs::read(&path)
                .map_err(|err| ApiError::internal(format!("Failed to read upload file: {err}")))?;
            zip.start_file(&rel, options)
                .map_err(|err| ApiError::internal(format!("Failed to add ZIP entry: {err}")))?;
            zip.write_all(&bytes)
                .map_err(|err| ApiError::internal(format!("Failed to write ZIP entry: {err}")))?;
        }
    }

    Ok(())
}

fn add_dir_files_flat(
    zip: &mut ZipWriter<Cursor<Vec<u8>>>,
    dir: &Path,
    options: SimpleFileOptions,
) -> Result<(), ApiError> {
    let entries = fs::read_dir(dir)
        .map_err(|err| ApiError::internal(format!("Failed to read uploads directory: {err}")))?;

    let mut paths: Vec<std::path::PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    paths.sort();

    for path in paths {
        if path.is_dir() {
            add_dir_files_flat(zip, &path, options)?;
        } else if path.is_file() {
            let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let bytes = fs::read(&path)
                .map_err(|err| ApiError::internal(format!("Failed to read upload file: {err}")))?;
            zip.start_file(file_name, options)
                .map_err(|err| ApiError::internal(format!("Failed to add ZIP entry: {err}")))?;
            zip.write_all(&bytes)
                .map_err(|err| ApiError::internal(format!("Failed to write ZIP entry: {err}")))?;
        }
    }

    Ok(())
}

/// Renders a standalone printable HTML page for `GET /tools/export/printable-list`.
pub fn render_printable_list_html(list: &PrintableListDto) -> String {
    let mut html = String::from(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">\
         <title>Printable List - Koillection</title>\
         <style>\
         body{font-family:system-ui,-apple-system,sans-serif;margin:2rem;color:#111;}\
         h1{margin-bottom:0.25rem;}\
         .meta{color:#555;margin-bottom:1.5rem;}\
         section{margin-bottom:1.5rem;break-inside:avoid;}\
         h2{border-bottom:1px solid #ccc;padding-bottom:0.25rem;}\
         ul{padding-left:1.25rem;}\
         li{margin:0.25rem 0;}\
         @media print{.no-print{display:none;}}\
         </style></head><body>\
         <div class=\"no-print\"><button onclick=\"window.print()\">Print</button></div>\
         <h1>Printable List</h1>",
    );

    html.push_str(&format!(
        "<p class=\"meta\">{} collections, {} items</p>",
        list.total_collections, list.total_items
    ));

    for col in &list.collections {
        html.push_str("<section><h2>");
        html.push_str(&escape_html(&col.title));
        html.push_str("</h2>");

        if col.items.is_empty() {
            html.push_str("<p><em>No items</em></p>");
        } else {
            html.push_str("<ul>");
            for item in &col.items {
                html.push_str("<li>");
                html.push_str(&escape_html(&item.name));
                if item.quantity > 1 {
                    html.push_str(&format!(" (x{})", item.quantity));
                }
                if !item.tags.is_empty() {
                    let tags_str = item
                        .tags
                        .iter()
                        .map(|t| escape_html(t))
                        .collect::<Vec<_>>()
                        .join(", ");
                    html.push_str(&format!(" — [{}]", tags_str));
                }
                html.push_str("</li>");
            }
            html.push_str("</ul>");
        }

        html.push_str("</section>");
    }

    html.push_str("</body></html>");
    html
}

fn escape_html(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use tempfile::tempdir;
    use zip::ZipArchive;

    #[test]
    fn csv_export_formats_rows_and_escapes_commas_and_quotes() {
        let rows = vec![
            (
                "01950000-0000-7000-8000-000000000001".to_string(),
                "Export Item".to_string(),
                "Exportable".to_string(),
            ),
            (
                "01950000-0000-7000-8000-000000000002".to_string(),
                "Book, \"Deluxe\" Edition".to_string(),
                "Sci-Fi, Classics".to_string(),
            ),
        ];

        let bytes = build_csv_export(&rows).unwrap();
        let text = String::from_utf8(bytes).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(
            lines[0],
            "01950000-0000-7000-8000-000000000001,Export Item,Exportable"
        );
        assert_eq!(
            lines[1],
            "01950000-0000-7000-8000-000000000002,\"Book, \"\"Deluxe\"\" Edition\",\"Sci-Fi, Classics\""
        );
    }

    #[test]
    fn images_zip_packages_user_uploads_and_handles_empty_dir() {
        let dir = tempdir().unwrap();
        let empty_zip = build_images_zip(dir.path(), "missing-user").unwrap();
        let archive = ZipArchive::new(Cursor::new(empty_zip)).unwrap();
        assert_eq!(archive.len(), 0);

        let user_dir = dir.path().join("user-1");
        fs::create_dir_all(&user_dir).unwrap();
        fs::write(user_dir.join("a.png"), b"png-bytes").unwrap();
        fs::write(user_dir.join("b.jpg"), b"jpg-bytes").unwrap();

        let zip_bytes = build_images_zip(dir.path(), "user-1").unwrap();
        let mut archive = ZipArchive::new(Cursor::new(zip_bytes)).unwrap();
        assert_eq!(archive.len(), 2);

        let mut buf = Vec::new();
        archive
            .by_name("a.png")
            .unwrap()
            .read_to_end(&mut buf)
            .unwrap();
        assert_eq!(buf, b"png-bytes");
    }

    #[test]
    fn the_zip_of_all_images_leaves_out_import_drafts() {
        let dir = tempdir().unwrap();
        for path in ["user-1/a.png", ".import_drafts/draft-1/private.png"] {
            let path = dir.path().join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, b"image").unwrap();
        }
        let zip = build_all_images_zip(dir.path()).unwrap();
        let archive = ZipArchive::new(Cursor::new(zip)).unwrap();
        assert_eq!(archive.file_names().collect::<Vec<_>>(), ["user-1/a.png"]);
    }
}
