use std::fs::{self, File};
use std::io::{self, Write};
use std::mem;
use std::path::{Path, PathBuf};

use axum::body::{Body, Bytes};
use futures_util::stream;
use koillection_shared::PrintableListDto;
use tokio::sync::mpsc;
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

/// A file for a ZIP archive, and its name in there.
pub struct ZipEntry {
    name: String,
    path: PathBuf,
}

/// Lists all files inside `uploads_dir/{user_id}`, matching Legacy PHP `ToolsController::exportImages`.
pub fn list_user_files(uploads_dir: &Path, user_id: &str) -> Result<Vec<ZipEntry>, ApiError> {
    let mut entries = Vec::new();
    let user_dir = uploads_dir.join(user_id);
    if user_dir.is_dir() {
        list_files(&user_dir, &mut entries, &|path| {
            path.file_name()?.to_str().map(str::to_string)
        })?;
    }
    Ok(entries)
}

/// Lists all uploaded files across all users (excluding temporary import drafts).
pub fn list_all_files(uploads_dir: &Path) -> Result<Vec<ZipEntry>, ApiError> {
    let mut entries = Vec::new();
    if uploads_dir.is_dir() {
        list_files(uploads_dir, &mut entries, &|path| {
            let relative = path.strip_prefix(uploads_dir).unwrap_or(path);
            Some(relative.to_string_lossy().replace('\\', "/"))
        })?;
    }
    Ok(entries)
}

fn list_files(
    dir: &Path,
    entries: &mut Vec<ZipEntry>,
    name: &impl Fn(&Path) -> Option<String>,
) -> Result<(), ApiError> {
    let mut paths = fs::read_dir(dir)
        .and_then(|found| {
            found
                .map(|entry| Ok(entry?.path()))
                .collect::<io::Result<Vec<_>>>()
        })
        .map_err(|err| ApiError::internal(format!("Failed to read uploads directory: {err}")))?;
    paths.sort();

    for path in paths {
        if path
            .file_name()
            .is_some_and(|name| name == IMPORT_DRAFTS_DIR)
        {
            continue;
        }
        if path.is_dir() {
            list_files(&path, entries, name)?;
        } else if path.is_file() {
            if let Some(name) = name(&path) {
                entries.push(ZipEntry { name, path });
            }
        }
    }
    Ok(())
}

const CHUNK_SIZE: usize = 64 * 1024;
/// Chunks that wait for a slow client. The archive is written no faster than it is downloaded.
const WAITING_CHUNKS: usize = 4;

/// Packs the files while they are downloaded, so that neither memory nor disk has to hold the
/// archive. The size is not known in advance. After an error the connection breaks off, which clients
/// report as a failed download.
pub fn stream_zip(entries: Vec<ZipEntry>) -> Body {
    stream_blocking(move |chunks| write_zip(&entries, chunks))
}

/// Sends what `write` writes on a thread of its own. When the client goes away, writing fails.
fn stream_blocking(
    write: impl FnOnce(&mut ChunkWriter) -> io::Result<()> + Send + 'static,
) -> Body {
    let (sender, receiver) = mpsc::channel(WAITING_CHUNKS);
    let task = tokio::task::spawn_blocking(move || {
        let mut chunks = ChunkWriter {
            sender,
            chunk: Vec::with_capacity(CHUNK_SIZE),
        };
        write(&mut chunks)?;
        chunks.send()
    });
    Body::from_stream(stream::unfold(Some((receiver, task)), |state| async {
        let (mut receiver, task) = state?;
        if let Some(chunk) = receiver.recv().await {
            return Some((Ok(chunk), Some((receiver, task))));
        }
        // Nothing more will come, but only the result says whether that was everything
        let error = match task.await {
            Ok(Ok(())) => return None,
            Ok(Err(error)) => error,
            Err(error) => io::Error::other(error),
        };
        tracing::error!(%error, "A download broke off");
        Some((Err(error), None))
    }))
}

/// Collects what is written into chunks. The last one is sent only by `send`, never by writing:
/// `ZipWriter` also writes the end of the archive when it is dropped after an error, and without its
/// last bytes such an archive cannot be mistaken for a complete one.
struct ChunkWriter {
    sender: mpsc::Sender<Bytes>,
    chunk: Vec<u8>,
}

impl ChunkWriter {
    fn send(&mut self) -> io::Result<()> {
        let chunk = mem::replace(&mut self.chunk, Vec::with_capacity(CHUNK_SIZE));
        self.sender
            .blocking_send(chunk.into())
            .map_err(|_| io::ErrorKind::BrokenPipe.into())
    }
}

impl Write for ChunkWriter {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if self.chunk.len() >= CHUNK_SIZE {
            self.send()?;
        }
        let part = &data[..data.len().min(CHUNK_SIZE - self.chunk.len())];
        self.chunk.extend_from_slice(part);
        Ok(part.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn write_zip(entries: &[ZipEntry], output: impl Write) -> io::Result<()> {
    let mut zip = ZipWriter::new_stream(output);
    for ZipEntry { name, path } in entries {
        let mut file = match File::open(path) {
            Ok(file) => file,
            // Deleted since the download started
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            // Needed from 4 GiB. Data that cannot be compressed becomes slightly larger.
            .large_file(file.metadata()?.len() >= 4_000_000_000);
        zip.start_file(name, options)?;
        io::copy(&mut file, &mut zip)?;
    }
    zip.finish()?;
    Ok(())
}

/// Black on white, with the fonts of the app. Paper needs no colours.
const PRINTABLE_LIST_CSS: &str = "\
@font-face{font-family:'Cooper Hewitt';font-weight:700;src:url('/fonts/cooper-hewitt-bold.woff2')}\
@font-face{font-family:Figtree;font-weight:300 900;src:url('/fonts/figtree.woff2')}\
:root{color-scheme:light}\
body{max-width:820px;margin:2rem auto;padding:0 1rem;background:#fff;color:#000;\
font:16px/1.4 Figtree,system-ui,sans-serif;overflow-wrap:anywhere}\
h1,h2{margin:0;font-family:'Cooper Hewitt',Figtree,system-ui,sans-serif;line-height:1.12}\
h1{font-size:36px}\
h2{margin:1.8rem 0 .3rem;font-size:22px;break-after:avoid}\
p{margin:.3rem 0}\
table{width:100%;border-collapse:collapse}\
th,td{padding:.3rem .8rem .3rem 0;border-bottom:1px solid #999;text-align:left;vertical-align:top}\
th{border-color:#000;font-weight:600}\
tr{break-inside:avoid}\
th:nth-child(2),td:nth-child(2){width:32%}\
.r{width:5rem;padding-right:0;text-align:right;font-variant-numeric:tabular-nums}\
button{min-height:44px;margin-bottom:1.5rem;padding:0 1.2rem;background:#fff;color:#000;\
border:2px solid #000;border-radius:22px;font:600 16px Figtree,system-ui,sans-serif;cursor:pointer}\
@media print{body{max-width:none;margin:0;padding:0;font-size:11pt}button{display:none}}";

/// Renders a standalone printable HTML page for `GET /tools/export/printable-list`.
pub fn render_printable_list_html(list: &PrintableListDto) -> String {
    let mut html = format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
         <title>List for printing</title><style>{PRINTABLE_LIST_CSS}</style></head><body>\
         <button type=\"button\" onclick=\"window.print()\">Print</button>\
         <h1>List for printing</h1><p>{}, {}</p>",
        counted(list.total_collections, "collection"),
        counted(list.total_items, "item"),
    );

    for collection in &list.collections {
        html.push_str(&format!("<h2>{}</h2>", escape_html(&collection.title)));
        if collection.items.is_empty() {
            html.push_str("<p>No items</p>");
            continue;
        }
        html.push_str(
            "<table><thead><tr><th>Name</th><th>Tags</th><th class=\"r\">Quantity</th></tr></thead><tbody>",
        );
        for item in &collection.items {
            html.push_str(&format!(
                "<tr><td>{}</td><td>{}</td><td class=\"r\">{}</td></tr>",
                escape_html(&item.name),
                escape_html(&item.tags.join(", ")),
                item.quantity,
            ));
        }
        html.push_str("</tbody></table>");
    }

    html.push_str("</body></html>");
    html
}

fn counted(count: i64, noun: &str) -> String {
    let ending = if count == 1 { "" } else { "s" };
    format!("{count} {noun}{ending}")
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
    use crate::services::test_support::serve;
    use axum::body::to_bytes;
    use axum::{routing, Router};
    use futures_util::StreamExt;
    use koillection_shared::{PrintableCollectionDto, PrintableItemDto};
    use rand::RngCore;
    use std::io::{Cursor, Read};
    use std::time::Duration;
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
    fn the_printable_list_escapes_what_users_enter() {
        let evil = "<script>alert(\"1\")</script> & 'more'";
        let list = PrintableListDto {
            collections: vec![
                PrintableCollectionDto {
                    id: "1".to_string(),
                    title: evil.to_string(),
                    parent_id: None,
                    items: vec![PrintableItemDto {
                        id: "2".to_string(),
                        name: evil.to_string(),
                        quantity: 3,
                        visibility: "private".to_string(),
                        tags: vec!["folk".to_string(), evil.to_string()],
                    }],
                },
                PrintableCollectionDto {
                    id: "3".to_string(),
                    title: "Empty".to_string(),
                    parent_id: None,
                    items: Vec::new(),
                },
            ],
            total_collections: 2,
            total_items: 1,
        };
        let html = render_printable_list_html(&list);
        let escaped = "&lt;script&gt;alert(&quot;1&quot;)&lt;/script&gt; &amp; &#39;more&#39;";
        assert!(!html.contains("<script"));
        assert!(html.contains(&format!("<h2>{escaped}</h2>")));
        assert!(html.contains(&format!(
            "<tr><td>{escaped}</td><td>folk, {escaped}</td><td class=\"r\">3</td></tr>"
        )));
        assert!(html.contains("<h2>Empty</h2><p>No items</p>"));
        assert!(html.contains("<p>2 collections, 1 item</p>"));
    }

    fn unpack(zip: &[u8]) -> Vec<(String, Vec<u8>)> {
        let mut archive = ZipArchive::new(Cursor::new(zip)).unwrap();
        (0..archive.len())
            .map(|index| {
                let mut file = archive.by_index(index).unwrap();
                let mut content = Vec::new();
                file.read_to_end(&mut content).unwrap();
                (file.name().to_string(), content)
            })
            .collect()
    }

    async fn download(entries: Vec<ZipEntry>) -> Vec<(String, Vec<u8>)> {
        let body = to_bytes(stream_zip(entries), usize::MAX).await.unwrap();
        unpack(&body)
    }

    fn expected(files: &[(&str, &[u8])]) -> Vec<(String, Vec<u8>)> {
        let files = files.iter();
        files
            .map(|(name, content)| (name.to_string(), content.to_vec()))
            .collect()
    }

    #[tokio::test]
    async fn zips_contain_the_uploads_without_import_drafts() {
        let dir = tempdir().unwrap();
        let uploads = dir.path();
        assert_eq!(
            download(list_user_files(uploads, "missing").unwrap()).await,
            []
        );
        assert_eq!(
            download(list_all_files(&uploads.join("missing")).unwrap()).await,
            []
        );

        let large = vec![7; 3 * CHUNK_SIZE];
        for (path, content) in [
            ("user-1/b.jpg", &b"jpg-bytes"[..]),
            ("user-1/a.png", &large),
            ("user-2/c.webp", b""),
            ("branding/logo.png", b"logo"),
        ] {
            let path = uploads.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, content).unwrap();
        }
        let draft = uploads.join(IMPORT_DRAFTS_DIR).join("draft-1");
        fs::create_dir_all(&draft).unwrap();
        fs::write(draft.join("private.png"), b"draft").unwrap();

        assert_eq!(
            download(list_user_files(uploads, "user-1").unwrap()).await,
            expected(&[("a.png", &large), ("b.jpg", b"jpg-bytes")])
        );
        assert_eq!(
            download(list_all_files(uploads).unwrap()).await,
            expected(&[
                ("branding/logo.png", b"logo"),
                ("user-1/a.png", &large),
                ("user-1/b.jpg", b"jpg-bytes"),
                ("user-2/c.webp", b""),
            ])
        );
    }

    /// Files that deflate cannot make smaller.
    fn random_files(dir: &Path, count: usize, size: usize) {
        for index in 0..count {
            let mut content = vec![0; size];
            rand::thread_rng().fill_bytes(&mut content);
            fs::write(dir.join(format!("{index:03}.jpg")), content).unwrap();
        }
    }

    #[tokio::test]
    async fn files_are_read_only_as_fast_as_they_are_downloaded() {
        let dir = tempdir().unwrap();
        random_files(dir.path(), 40, CHUNK_SIZE);
        let mut body = stream_zip(list_all_files(dir.path()).unwrap()).into_data_stream();
        let mut zip = body.next().await.unwrap().unwrap().to_vec();

        // Nothing is downloaded meanwhile, so the archive must not reach the later files
        tokio::time::sleep(Duration::from_millis(300)).await;
        for index in 20..40 {
            fs::remove_file(dir.path().join(format!("{index:03}.jpg"))).unwrap();
        }
        while let Some(chunk) = body.next().await {
            let chunk = chunk.unwrap();
            assert!(chunk.len() <= CHUNK_SIZE);
            zip.extend_from_slice(&chunk);
        }
        // Files that were deleted since the start are left out
        assert_eq!(unpack(&zip).len(), 20);
    }

    #[tokio::test]
    async fn a_cancelled_download_ends_the_work() {
        let (sender, ended) = tokio::sync::oneshot::channel();
        let body = stream_blocking(move |chunks| {
            let result = loop {
                if let Err(error) = chunks.write_all(&[0; 1000]) {
                    break Err(error);
                }
            };
            sender.send(()).unwrap();
            result
        });
        let mut body = body.into_data_stream();
        body.next().await.unwrap().unwrap();
        drop(body);
        let ended = tokio::time::timeout(Duration::from_secs(10), ended);
        ended.await.unwrap().unwrap();
    }

    type End = fn() -> io::Result<()>;

    /// An archive with three files that calls `end` before it is completed.
    fn zip_with_end(dir: &Path, end: End) -> Body {
        let entries = list_all_files(dir).unwrap();
        stream_blocking(move |chunks| {
            // An error or a panic drops the `ZipWriter`, which then completes the archive
            let mut zip = ZipWriter::new_stream(chunks);
            for entry in &entries {
                zip.start_file(&entry.name, SimpleFileOptions::default())?;
                io::copy(&mut File::open(&entry.path)?, &mut zip)?;
            }
            end()?;
            zip.finish()?;
            Ok(())
        })
    }

    #[tokio::test]
    async fn an_error_halfway_breaks_the_download_off() {
        let dir = tempdir().unwrap();
        random_files(dir.path(), 3, CHUNK_SIZE);
        let ends: [(End, bool); 3] = [
            (|| Ok(()), true),
            (|| Err(io::Error::other("disk error")), false),
            (|| panic!("expected by this test"), false),
        ];
        for (end, complete) in ends {
            let uploads = dir.path().to_path_buf();
            let router = Router::new().route(
                "/",
                routing::get(move || async move { zip_with_end(&uploads, end) }),
            );
            let server = serve(router).await;
            let mut response = reqwest::get(format!("http://{server}/")).await.unwrap();
            let mut received = Vec::new();
            let result = loop {
                match response.chunk().await {
                    Ok(Some(chunk)) => received.extend_from_slice(&chunk),
                    Ok(None) => break Ok(()),
                    Err(error) => break Err(error),
                }
            };
            assert_eq!(result.is_ok(), complete);
            // Clients that do not notice the broken connection cannot open the file either
            assert_eq!(ZipArchive::new(Cursor::new(received)).is_ok(), complete);
        }
    }
}
