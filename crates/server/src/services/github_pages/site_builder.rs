use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, Read};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use chrono::{DateTime, NaiveDateTime, Utc};
use koillection_shared::{
    shown_list_entries, GitHubPagesExportStatsDto, GitHubPagesSkippedFileDto,
};
use serde::Serialize;

use crate::services::github_pages::image_metadata::{detect, remove_metadata, DETECT_BYTES};
use crate::services::github_pages::page_time::time_element;
use crate::services::github_pages::site_sync::list_files;
use crate::services::github_pages::video_metadata;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageMode {
    Full,
    ThumbnailsOnly,
}

impl ImageMode {
    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "thumbnails_only" => Self::ThumbnailsOnly,
            _ => Self::Full,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SiteBuildOptions {
    pub site_title: String,
    pub username: String,
    pub custom_domain: Option<String>,
    pub image_mode: ImageMode,
    pub interactive_js: bool,
    /// In bytes. Larger files are left out.
    pub max_file_size: u64,
    pub skipped_non_public: usize,
    /// Shown in the footer of every page
    pub generated_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct ExportCollection {
    /// Place among the subcollections of the same collection.
    pub position: usize,
    pub id: String,
    pub parent_id: Option<String>,
    pub title: String,
    pub color: String,
    pub image: Option<String>,
    pub data: Vec<ExportDatum>,
    pub visibility: String,
}

#[derive(Debug, Clone)]
pub struct ExportItem {
    /// Place among the items of the same collection.
    pub position: usize,
    pub id: String,
    pub collection_id: String,
    pub name: String,
    pub quantity: i32,
    pub description: Option<String>,
    pub image: Option<String>,
    pub image_small_thumbnail: Option<String>,
    pub image_large_thumbnail: Option<String>,
    pub tags: Vec<ExportTag>,
    pub data: Vec<ExportDatum>,
    pub related_item_ids: Vec<String>,
    pub visibility: String,
}

#[derive(Debug, Clone)]
pub struct ExportTag {
    pub id: String,
    pub label: String,
    pub color: Option<String>,
    pub visibility: String,
}

#[derive(Debug, Clone)]
pub struct ExportDatum {
    pub id: String,
    pub datum_type: String,
    pub label: Option<String>,
    pub value: Option<String>,
    pub currency: Option<String>,
    pub image: Option<String>,
    pub image_small_thumbnail: Option<String>,
    pub image_large_thumbnail: Option<String>,
    pub file: Option<String>,
    pub video: Option<String>,
    pub original_filename: Option<String>,
    pub visibility: String,
}

#[derive(Debug, Clone)]
pub struct ExportWishlist {
    pub id: String,
    pub parent_id: Option<String>,
    pub name: String,
    pub color: String,
    pub image: Option<String>,
    pub visibility: String,
}

#[derive(Debug, Clone)]
pub struct ExportWish {
    pub id: String,
    pub wishlist_id: String,
    pub name: String,
    pub url: Option<String>,
    pub price: Option<String>,
    pub currency: Option<String>,
    pub comment: Option<String>,
    pub image: Option<String>,
    pub image_small_thumbnail: Option<String>,
    pub visibility: String,
}

#[derive(Debug, Clone)]
pub struct ExportAlbum {
    pub id: String,
    pub parent_id: Option<String>,
    pub title: String,
    pub color: String,
    pub image: Option<String>,
    pub visibility: String,
}

#[derive(Debug, Clone)]
pub struct ExportPhoto {
    pub id: String,
    pub album_id: String,
    pub title: String,
    pub comment: Option<String>,
    pub place: Option<String>,
    pub image: Option<String>,
    pub image_small_thumbnail: Option<String>,
    pub taken_at: Option<NaiveDateTime>,
    pub visibility: String,
}

#[derive(Debug, Clone, Default)]
pub struct ExportDataset {
    pub root_collection_ids: Vec<String>,
    pub collections: Vec<ExportCollection>,
    pub items: Vec<ExportItem>,
    /// The labels of all tags of the items, in the order in which lists show them.
    pub tag_labels: Vec<String>,
    pub root_wishlist_ids: Vec<String>,
    pub wishlists: Vec<ExportWishlist>,
    pub wishes: Vec<ExportWish>,
    pub root_album_ids: Vec<String>,
    pub albums: Vec<ExportAlbum>,
    pub photos: Vec<ExportPhoto>,
}

#[derive(Serialize)]
struct SearchEntry {
    kind: String,
    title: String,
    subtitle: String,
    url: String,
    tags: Vec<String>,
}

/// How much larger than the maximum an image may be before its metadata is removed. Larger ones are
/// not read into memory, because they are most likely too large without it as well.
const METADATA_ALLOWANCE: u64 = 32 * 1024 * 1024;

const TOO_LARGE: &str = "The file is larger than the maximum file size of the export";

struct AssetCopier<'a> {
    uploads_dir: &'a Path,
    out_dir: &'a Path,
    /// The published path of each file, or why the file was skipped.
    handled: HashMap<String, Result<String, &'static str>>,
    skipped: Vec<GitHubPagesSkippedFileDto>,
    image_mode: ImageMode,
    max_file_size: u64,
}

impl<'a> AssetCopier<'a> {
    fn new(uploads_dir: &'a Path, out_dir: &'a Path, options: &SiteBuildOptions) -> Self {
        Self {
            uploads_dir,
            out_dir,
            handled: HashMap::new(),
            skipped: Vec::new(),
            image_mode: options.image_mode.clone(),
            max_file_size: options.max_file_size,
        }
    }

    /// Copies a single upload file into `assets/media/<safe_name>` and returns its site-root-relative path.
    /// Images and videos are published without their metadata. A file for which that fails, or which is missing
    /// or too large, is skipped, and reported to the user as part of `owner`, the name of what it
    /// belongs to.
    fn copy_path(&mut self, db_path: &str, owner: &str) -> Option<String> {
        self.copy_upload(db_path, owner, false)
    }

    /// Like [`Self::copy_path`], for a file that is not published if it is not a video.
    fn copy_video(&mut self, db_path: &str, owner: &str) -> Option<String> {
        self.copy_upload(db_path, owner, true)
    }

    fn copy_upload(&mut self, db_path: &str, owner: &str, must_be_video: bool) -> Option<String> {
        let trimmed = db_path.trim();
        if trimmed.is_empty() {
            return None;
        }
        if let Some(handled) = self.handled.get(trimmed) {
            return handled.clone().ok();
        }

        let stripped = trimmed
            .trim_start_matches('/')
            .strip_prefix("uploads/")
            .unwrap_or(trimmed.trim_start_matches('/'));
        if stripped.is_empty() || stripped.contains("..") {
            return None;
        }

        let src_path = self.uploads_dir.join(stripped);

        // Flatten user_id/file.ext into a unique deterministic filename inside assets/media/
        let flat_name = stripped.replace(['/', '\\'], "_");
        let rel_out = format!("assets/media/{flat_name}");
        let dst_path = self.out_dir.join(&rel_out);
        if let Some(parent) = dst_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let published = match publish_file(&src_path, &dst_path, self.max_file_size, must_be_video)
        {
            Ok(()) => Ok(rel_out),
            Err(reason) => {
                // Do not publish a part of the file
                let _ = fs::remove_file(&dst_path);
                let file_name = stripped.rsplit('/').next().unwrap_or(stripped);
                self.skipped.push(GitHubPagesSkippedFileDto {
                    name: format!("{owner} ({file_name})"),
                    reason: reason.to_string(),
                });
                Err(reason)
            }
        };
        self.handled.insert(trimmed.to_string(), published.clone());
        published.ok()
    }

    /// The note to show if nothing of a file was published. `paths` are the file and its thumbnails.
    /// Empty if there is no file.
    fn skipped_note(&self, paths: &[Option<&str>]) -> String {
        paths
            .iter()
            .flatten()
            .find_map(|path| self.handled.get(path.trim())?.as_ref().err())
            .map(|reason| {
                format!(
                    "<p class=\"skipped-file\">Not published: {}.</p>",
                    esc(reason)
                )
            })
            .unwrap_or_default()
    }

    fn copied_count(&self) -> usize {
        self.handled.values().filter(|file| file.is_ok()).count()
    }

    /// Picks `(thumb_path, full_path)` respecting `image_mode`.
    fn copy_image_pair(
        &mut self,
        full: Option<&str>,
        large_thumb: Option<&str>,
        small_thumb: Option<&str>,
        owner: &str,
    ) -> (Option<String>, Option<String>) {
        let is_avif = |path: &&str| path.trim().to_ascii_lowercase().ends_with(".avif");
        match self.image_mode {
            // AVIF images are not published. The original must not take the place of the thumbnail
            // then, because the user chose not to publish originals.
            ImageMode::ThumbnailsOnly
                if small_thumb.or(large_thumb).is_some_and(|p| is_avif(&p)) =>
            {
                let chosen = small_thumb
                    .and_then(|p| self.copy_path(p, owner))
                    .or_else(|| large_thumb.and_then(|p| self.copy_path(p, owner)));
                (chosen.clone(), chosen)
            }
            ImageMode::ThumbnailsOnly => {
                let chosen = small_thumb
                    .and_then(|p| self.copy_path(p, owner))
                    .or_else(|| large_thumb.and_then(|p| self.copy_path(p, owner)))
                    .or_else(|| full.and_then(|p| self.copy_path(p, owner)));
                (chosen.clone(), chosen)
            }
            ImageMode::Full => {
                // The original is published instead, so these are not reported as missing
                let small_thumb = small_thumb.filter(|path| !is_avif(path));
                let large_thumb = large_thumb.filter(|path| !is_avif(path));
                let thumb = small_thumb
                    .and_then(|p| self.copy_path(p, owner))
                    .or_else(|| large_thumb.and_then(|p| self.copy_path(p, owner)))
                    .or_else(|| full.and_then(|p| self.copy_path(p, owner)));
                let detail = full
                    .and_then(|p| self.copy_path(p, owner))
                    .or_else(|| large_thumb.and_then(|p| self.copy_path(p, owner)))
                    .or_else(|| thumb.clone());
                (thumb, detail)
            }
        }
    }
}

/// Copies an upload, without the metadata if it is an image or a video. Returns why that is not
/// possible. `max_size` applies to what is published.
fn publish_file(
    src: &Path,
    dst: &Path,
    max_size: u64,
    must_be_video: bool,
) -> Result<(), &'static str> {
    let size = match fs::metadata(src) {
        Ok(metadata) if metadata.is_file() => metadata.len(),
        _ => return Err("The file is missing"),
    };
    let copy_error = |error: io::Error| {
        tracing::warn!(path = %src.display(), %error, "Failed to copy a file for the export");
        "The file could not be copied"
    };

    let mut head = Vec::new();
    fs::File::open(src)
        .and_then(|file| file.take(DETECT_BYTES as u64).read_to_end(&mut head))
        .map_err(copy_error)?;
    if let Some(kind) = detect(&head) {
        if size > max_size.saturating_add(METADATA_ALLOWANCE) {
            return Err(TOO_LARGE);
        }
        let image = remove_metadata(kind, &fs::read(src).map_err(copy_error)?)?;
        if image.len() as u64 > max_size {
            return Err(TOO_LARGE);
        }
        return fs::write(dst, image).map_err(copy_error);
    }
    if has_image_extension(src) {
        return Err("The file is not a valid image, so it may contain metadata");
    }
    let video = video_metadata::detect(&head);
    if video.is_none() && (must_be_video || video_metadata::has_video_extension(src)) {
        return Err(video_metadata::NO_VIDEO);
    }
    // Removing the metadata of a video does not change its size
    if size > max_size {
        return Err(TOO_LARGE);
    }
    fs::copy(src, dst).map_err(copy_error)?;
    if let Some(kind) = video {
        // The upload can be read-only
        fs::set_permissions(dst, fs::Permissions::from_mode(0o644)).map_err(copy_error)?;
        video_metadata::remove_metadata(kind, dst)?;
    }
    Ok(())
}

fn has_image_extension(path: &Path) -> bool {
    let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    ["jpg", "jpeg", "png", "webp", "gif", "avif"]
        .iter()
        .any(|image| extension.eq_ignore_ascii_case(image))
}

/// Builds the complete static HTML site inside `out_dir`.
pub fn build_static_site(
    dataset: &ExportDataset,
    uploads_dir: &Path,
    out_dir: &Path,
    options: &SiteBuildOptions,
) -> Result<GitHubPagesExportStatsDto, String> {
    fs::create_dir_all(out_dir.join("assets"))
        .map_err(|e| format!("Failed to create site assets directory: {e}"))?;

    let mut files_written: usize = 0;
    let mut assets = AssetCopier::new(uploads_dir, out_dir, options);

    // Write .nojekyll
    write_file_counted(out_dir.join(".nojekyll"), "", &mut files_written)?;

    // Write optional CNAME
    if let Some(ref domain) = options.custom_domain {
        let cleaned = domain.trim();
        if !cleaned.is_empty() {
            write_file_counted(
                out_dir.join("CNAME"),
                &format!("{cleaned}\n"),
                &mut files_written,
            )?;
        }
    }

    // Write CSS
    write_file_counted(
        out_dir.join("assets/style.css"),
        STATIC_CSS,
        &mut files_written,
    )?;

    // Build lookup maps
    let col_map: HashMap<&str, &ExportCollection> = dataset
        .collections
        .iter()
        .map(|c| (c.id.as_str(), c))
        .collect();
    let item_map: HashMap<&str, &ExportItem> =
        dataset.items.iter().map(|i| (i.id.as_str(), i)).collect();
    let wl_map: HashMap<&str, &ExportWishlist> = dataset
        .wishlists
        .iter()
        .map(|w| (w.id.as_str(), w))
        .collect();
    let album_map: HashMap<&str, &ExportAlbum> =
        dataset.albums.iter().map(|a| (a.id.as_str(), a)).collect();

    let mut child_collections: HashMap<String, Vec<&ExportCollection>> = HashMap::new();
    for c in &dataset.collections {
        if let Some(ref pid) = c.parent_id {
            if col_map.contains_key(pid.as_str()) {
                child_collections.entry(pid.clone()).or_default().push(c);
            }
        }
    }
    for children in child_collections.values_mut() {
        children.sort_by_key(|c| c.position);
    }
    let mut items_by_col: HashMap<String, Vec<&ExportItem>> = HashMap::new();
    for item in &dataset.items {
        items_by_col
            .entry(item.collection_id.clone())
            .or_default()
            .push(item);
    }
    for items in items_by_col.values_mut() {
        items.sort_by_key(|i| i.position);
    }

    let mut child_wishlists: HashMap<String, Vec<&ExportWishlist>> = HashMap::new();
    for w in &dataset.wishlists {
        if let Some(ref pid) = w.parent_id {
            if wl_map.contains_key(pid.as_str()) {
                child_wishlists.entry(pid.clone()).or_default().push(w);
            }
        }
    }
    let mut wishes_by_wl: HashMap<String, Vec<&ExportWish>> = HashMap::new();
    for wish in &dataset.wishes {
        wishes_by_wl
            .entry(wish.wishlist_id.clone())
            .or_default()
            .push(wish);
    }

    let mut child_albums: HashMap<String, Vec<&ExportAlbum>> = HashMap::new();
    for a in &dataset.albums {
        if let Some(ref pid) = a.parent_id {
            if album_map.contains_key(pid.as_str()) {
                child_albums.entry(pid.clone()).or_default().push(a);
            }
        }
    }
    let mut photos_by_album: HashMap<String, Vec<&ExportPhoto>> = HashMap::new();
    for photo in &dataset.photos {
        photos_by_album
            .entry(photo.album_id.clone())
            .or_default()
            .push(photo);
    }

    let has_collections = !dataset.collections.is_empty();
    let has_wishlists = !dataset.wishlists.is_empty();
    let has_albums = !dataset.albums.is_empty();

    let site_title = if options.site_title.trim().is_empty() {
        format!("{}'s Collection", options.username)
    } else {
        options.site_title.trim().to_string()
    };

    let nav_ctx = NavContext {
        site_title: &site_title,
        has_collections,
        has_wishlists,
        has_albums,
        interactive_js: options.interactive_js,
        generated_at: options.generated_at,
    };

    let mut search_entries: Vec<SearchEntry> = Vec::new();

    // Pre-resolve collection covers
    let mut col_covers: HashMap<String, Option<String>> = HashMap::new();
    for c in &dataset.collections {
        let cover = c
            .image
            .as_deref()
            .and_then(|p| assets.copy_path(p, &c.title));
        col_covers.insert(c.id.clone(), cover);
    }

    // Pre-resolve item images
    let mut item_images: HashMap<String, (Option<String>, Option<String>)> = HashMap::new();
    for item in &dataset.items {
        let pair = assets.copy_image_pair(
            item.image.as_deref(),
            item.image_large_thumbnail.as_deref(),
            item.image_small_thumbnail.as_deref(),
            &item.name,
        );
        item_images.insert(item.id.clone(), pair);
    }

    // Pre-resolve wishlist covers & wish images
    let mut wl_covers: HashMap<String, Option<String>> = HashMap::new();
    for w in &dataset.wishlists {
        let cover = w
            .image
            .as_deref()
            .and_then(|p| assets.copy_path(p, &w.name));
        wl_covers.insert(w.id.clone(), cover);
    }
    let mut wish_images: HashMap<String, (Option<String>, Option<String>)> = HashMap::new();
    for wish in &dataset.wishes {
        let pair = assets.copy_image_pair(
            wish.image.as_deref(),
            None,
            wish.image_small_thumbnail.as_deref(),
            &wish.name,
        );
        wish_images.insert(wish.id.clone(), pair);
    }

    // Pre-resolve album covers & photo images
    let mut album_covers: HashMap<String, Option<String>> = HashMap::new();
    for a in &dataset.albums {
        let cover = a
            .image
            .as_deref()
            .and_then(|p| assets.copy_path(p, &a.title));
        album_covers.insert(a.id.clone(), cover);
    }
    let mut photo_images: HashMap<String, (Option<String>, Option<String>)> = HashMap::new();
    for photo in &dataset.photos {
        let pair = assets.copy_image_pair(
            photo.image.as_deref(),
            None,
            photo.image_small_thumbnail.as_deref(),
            &photo.title,
        );
        photo_images.insert(photo.id.clone(), pair);
    }

    // Collect search entries
    for c in &dataset.collections {
        search_entries.push(SearchEntry {
            kind: "Collection".to_string(),
            title: c.title.clone(),
            subtitle: format!(
                "{} items",
                items_by_col.get(&c.id).map(|v| v.len()).unwrap_or(0)
            ),
            url: format!("collections/{}/index.html", c.id),
            tags: vec![],
        });
    }
    for item in &dataset.items {
        let col_title = col_map
            .get(item.collection_id.as_str())
            .map(|c| c.title.clone())
            .unwrap_or_default();
        search_entries.push(SearchEntry {
            kind: "Item".to_string(),
            title: item.name.clone(),
            subtitle: col_title,
            url: format!("items/{}/index.html", item.id),
            tags: item.tags.iter().map(|t| t.label.clone()).collect(),
        });
    }
    for w in &dataset.wishlists {
        search_entries.push(SearchEntry {
            kind: "Wishlist".to_string(),
            title: w.name.clone(),
            subtitle: format!(
                "{} wishes",
                wishes_by_wl.get(&w.id).map(|v| v.len()).unwrap_or(0)
            ),
            url: format!("wishlists/{}/index.html", w.id),
            tags: vec![],
        });
    }
    for wish in &dataset.wishes {
        let wl_name = wl_map
            .get(wish.wishlist_id.as_str())
            .map(|w| w.name.clone())
            .unwrap_or_default();
        search_entries.push(SearchEntry {
            kind: "Wish".to_string(),
            title: wish.name.clone(),
            subtitle: wl_name,
            url: format!("wishlists/{}/index.html#wish-{}", wish.wishlist_id, wish.id),
            tags: vec![],
        });
    }
    for a in &dataset.albums {
        search_entries.push(SearchEntry {
            kind: "Album".to_string(),
            title: a.title.clone(),
            subtitle: format!(
                "{} photos",
                photos_by_album.get(&a.id).map(|v| v.len()).unwrap_or(0)
            ),
            url: format!("albums/{}/index.html", a.id),
            tags: vec![],
        });
    }
    for photo in &dataset.photos {
        let album_title = album_map
            .get(photo.album_id.as_str())
            .map(|a| a.title.clone())
            .unwrap_or_default();
        search_entries.push(SearchEntry {
            kind: "Photo".to_string(),
            title: photo.title.clone(),
            subtitle: album_title,
            url: format!("albums/{}/index.html#photo-{}", photo.album_id, photo.id),
            tags: vec![],
        });
    }

    // 1. Home page (`index.html`)
    {
        let mut body = String::new();
        body.push_str(&format!(
            "<section class=\"hero\"><h1>{}</h1>\
             <div class=\"stats-bar\">\
             <div class=\"stat\"><span class=\"stat-num\">{}</span><span class=\"stat-label\">Collections</span></div>\
             <div class=\"stat\"><span class=\"stat-num\">{}</span><span class=\"stat-label\">Items</span></div>\
             <div class=\"stat\"><span class=\"stat-num\">{}</span><span class=\"stat-label\">Wishlists</span></div>\
             <div class=\"stat\"><span class=\"stat-num\">{}</span><span class=\"stat-label\">Albums</span></div>\
             </div></section>",
            esc(&site_title),
            dataset.collections.len(),
            dataset.items.len(),
            dataset.wishlists.len(),
            dataset.albums.len()
        ));

        if has_collections {
            body.push_str("<section class=\"section\"><div class=\"section-header\"><h2>Collections</h2><a href=\"collections/index.html\" class=\"link-more\">View all &rarr;</a></div><div class=\"card-grid\">");
            let roots: Vec<&ExportCollection> = dataset
                .root_collection_ids
                .iter()
                .filter_map(|id| col_map.get(id.as_str()).copied())
                .collect();
            for c in roots {
                let count = items_by_col.get(&c.id).map(|v| v.len()).unwrap_or(0);
                let cover = col_covers.get(&c.id).and_then(|o| o.as_deref());
                body.push_str(&render_entity_card(
                    &format!("collections/{}/index.html", c.id),
                    &c.title,
                    &format!("{count} item{}", if count == 1 { "" } else { "s" }),
                    &c.color,
                    cover,
                    "",
                ));
            }
            body.push_str("</div></section>");
        }

        if has_wishlists {
            body.push_str("<section class=\"section\"><div class=\"section-header\"><h2>Wishlists</h2><a href=\"wishlists/index.html\" class=\"link-more\">View all &rarr;</a></div><div class=\"card-grid\">");
            let roots: Vec<&ExportWishlist> = dataset
                .root_wishlist_ids
                .iter()
                .filter_map(|id| wl_map.get(id.as_str()).copied())
                .collect();
            for w in roots {
                let count = wishes_by_wl.get(&w.id).map(|v| v.len()).unwrap_or(0);
                let cover = wl_covers.get(&w.id).and_then(|o| o.as_deref());
                body.push_str(&render_entity_card(
                    &format!("wishlists/{}/index.html", w.id),
                    &w.name,
                    &format!("{count} wish{}", if count == 1 { "" } else { "es" }),
                    &w.color,
                    cover,
                    "",
                ));
            }
            body.push_str("</div></section>");
        }

        if has_albums {
            body.push_str("<section class=\"section\"><div class=\"section-header\"><h2>Albums</h2><a href=\"albums/index.html\" class=\"link-more\">View all &rarr;</a></div><div class=\"card-grid\">");
            let roots: Vec<&ExportAlbum> = dataset
                .root_album_ids
                .iter()
                .filter_map(|id| album_map.get(id.as_str()).copied())
                .collect();
            for a in roots {
                let count = photos_by_album.get(&a.id).map(|v| v.len()).unwrap_or(0);
                let cover = album_covers.get(&a.id).and_then(|o| o.as_deref());
                body.push_str(&render_entity_card(
                    &format!("albums/{}/index.html", a.id),
                    &a.title,
                    &format!("{count} photo{}", if count == 1 { "" } else { "s" }),
                    &a.color,
                    cover,
                    "",
                ));
            }
            body.push_str("</div></section>");
        }

        if !has_collections && !has_wishlists && !has_albums {
            body.push_str("<div class=\"empty-state\"><p>No collections, wishlists, or albums were selected for export.</p></div>");
        }

        let html = render_page(&nav_ctx, &site_title, "", "home", &body);
        write_file_counted(out_dir.join("index.html"), &html, &mut files_written)?;
    }

    // 2. Collections index & detail pages
    if has_collections {
        let mut idx_body = String::from("<h1>Collections</h1><div class=\"card-grid\">");
        for id in &dataset.root_collection_ids {
            if let Some(c) = col_map.get(id.as_str()) {
                let count = items_by_col.get(&c.id).map(|v| v.len()).unwrap_or(0);
                let cover = col_covers.get(&c.id).and_then(|o| o.as_deref());
                idx_body.push_str(&render_entity_card(
                    &format!("{}/index.html", c.id),
                    &c.title,
                    &format!("{count} item{}", if count == 1 { "" } else { "s" }),
                    &c.color,
                    cover,
                    "../",
                ));
            }
        }
        idx_body.push_str("</div>");
        let html = render_page(&nav_ctx, "Collections", "../", "collections", &idx_body);
        write_file_counted(
            out_dir.join("collections/index.html"),
            &html,
            &mut files_written,
        )?;

        for col in &dataset.collections {
            let prefix = "../../";
            let mut body = String::new();

            // Breadcrumbs
            let mut chain = Vec::new();
            let mut cursor = col.parent_id.as_deref();
            let mut seen = HashSet::new();
            seen.insert(col.id.as_str());
            while let Some(pid) = cursor {
                if !seen.insert(pid) {
                    break;
                }
                if let Some(parent) = col_map.get(pid) {
                    chain.push(*parent);
                    cursor = parent.parent_id.as_deref();
                } else {
                    break;
                }
            }
            chain.reverse();

            body.push_str("<nav class=\"breadcrumbs\"><a href=\"../../index.html\">Home</a> &rsaquo; <a href=\"../index.html\">Collections</a>");
            for ancestor in &chain {
                body.push_str(&format!(
                    " &rsaquo; <a href=\"../{}/index.html\">{}</a>",
                    ancestor.id,
                    esc(&ancestor.title)
                ));
            }
            body.push_str(&format!(" &rsaquo; <span>{}</span></nav>", esc(&col.title)));

            // Header
            body.push_str("<div class=\"detail-header\">");
            if let Some(Some(ref cover)) = col_covers.get(&col.id) {
                body.push_str(&format!(
                    "<img class=\"detail-cover\" src=\"{prefix}{}\" alt=\"{}\" loading=\"lazy\">",
                    esc(cover),
                    esc(&col.title)
                ));
            }
            body.push_str(&format!("<div><h1>{}</h1></div></div>", esc(&col.title)));

            // Collection custom data
            if !col.data.is_empty() {
                body.push_str(&render_data_table(&col.data, prefix, &mut assets));
            }

            // Sub-collections
            if let Some(children) = child_collections.get(&col.id) {
                if !children.is_empty() {
                    body.push_str("<section class=\"section\"><h2>Sub-collections</h2><div class=\"card-grid\">");
                    for child in children {
                        let count = items_by_col.get(&child.id).map(|v| v.len()).unwrap_or(0);
                        let cover = col_covers.get(&child.id).and_then(|o| o.as_deref());
                        body.push_str(&render_entity_card(
                            &format!("../{}/index.html", child.id),
                            &child.title,
                            &format!("{count} item{}", if count == 1 { "" } else { "s" }),
                            &child.color,
                            cover,
                            prefix,
                        ));
                    }
                    body.push_str("</div></section>");
                }
            }

            // Items in this collection
            if let Some(items) = items_by_col.get(&col.id) {
                if !items.is_empty() {
                    body.push_str(&format!(
                        "<section class=\"section\"><h2>Items ({})</h2>",
                        items.len()
                    ));

                    // Tag filter bar when interactive_js is enabled
                    if options.interactive_js {
                        let used: HashSet<&str> = items
                            .iter()
                            .flat_map(|i| i.tags.iter().map(|t| t.label.as_str()))
                            .collect();
                        let tag_labels: Vec<&String> = dataset
                            .tag_labels
                            .iter()
                            .filter(|label| used.contains(label.as_str()))
                            .collect();
                        if !tag_labels.is_empty() {
                            body.push_str("<div class=\"tag-filter-bar\" data-tag-filter-bar><button type=\"button\" class=\"tag-chip active\" data-tag-filter=\"\">All</button>");
                            for label in tag_labels {
                                body.push_str(&format!(
                                    "<button type=\"button\" class=\"tag-chip\" data-tag-filter=\"{}\">{}</button>",
                                    esc(label),
                                    esc(label)
                                ));
                            }
                            body.push_str("</div>");
                        }
                    }

                    body.push_str("<div class=\"card-grid\" data-filterable-grid>");
                    for item in items {
                        let thumb = item_images.get(&item.id).and_then(|(t, _)| t.as_deref());
                        let tag_attr = item
                            .tags
                            .iter()
                            .map(|t| t.label.as_str())
                            .collect::<Vec<_>>()
                            .join("|");
                        body.push_str(&format!(
                            "<a class=\"card\" href=\"../../items/{}/index.html\" data-tags=\"{}\">",
                            item.id,
                            esc(&tag_attr)
                        ));
                        if let Some(t) = thumb {
                            body.push_str(&format!(
                                "<div class=\"card-thumb\"><img src=\"{prefix}{}\" alt=\"{}\" loading=\"lazy\"></div>",
                                esc(t),
                                esc(&item.name)
                            ));
                        } else {
                            body.push_str("<div class=\"card-thumb card-thumb-placeholder\"><span>No image</span></div>");
                        }
                        body.push_str(&format!(
                            "<div class=\"card-body\"><div class=\"card-title\">{}</div>",
                            esc(&item.name)
                        ));
                        if item.quantity > 1 {
                            body.push_str(&format!(
                                "<div class=\"card-meta\">Qty: {}</div>",
                                item.quantity
                            ));
                        }
                        if !item.tags.is_empty() {
                            body.push_str("<div class=\"card-tags\">");
                            for t in item.tags.iter().take(4) {
                                body.push_str(&format!(
                                    "<span class=\"badge\">{}</span>",
                                    esc(&t.label)
                                ));
                            }
                            body.push_str("</div>");
                        }
                        body.push_str("</div></a>");
                    }
                    body.push_str("</div></section>");
                }
            }

            let html = render_page(&nav_ctx, &col.title, prefix, "collections", &body);
            write_file_counted(
                out_dir.join(format!("collections/{}/index.html", col.id)),
                &html,
                &mut files_written,
            )?;
        }
    }

    // 3. Item detail pages
    for item in &dataset.items {
        let prefix = "../../";
        let mut body = String::new();

        body.push_str("<nav class=\"breadcrumbs\"><a href=\"../../index.html\">Home</a> &rsaquo; <a href=\"../../collections/index.html\">Collections</a>");
        if let Some(col) = col_map.get(item.collection_id.as_str()) {
            body.push_str(&format!(
                " &rsaquo; <a href=\"../../collections/{}/index.html\">{}</a>",
                col.id,
                esc(&col.title)
            ));
        }
        body.push_str(&format!(" &rsaquo; <span>{}</span></nav>", esc(&item.name)));

        body.push_str("<div class=\"item-detail\">");
        if let Some((thumb, full)) = item_images.get(&item.id) {
            let display = full.as_deref().or(thumb.as_deref());
            if let Some(img_rel) = display {
                let lb_attr = if options.interactive_js {
                    format!(" data-lightbox=\"{prefix}{}\"", esc(img_rel))
                } else {
                    String::new()
                };
                body.push_str(&format!(
                    "<div class=\"item-image-wrap\"><a href=\"{prefix}{}\" target=\"_blank\" rel=\"noopener\"{lb_attr}><img src=\"{prefix}{}\" alt=\"{}\" class=\"item-main-image\"></a></div>",
                    esc(img_rel),
                    esc(img_rel),
                    esc(&item.name)
                ));
            } else {
                body.push_str(&assets.skipped_note(&[
                    item.image.as_deref(),
                    item.image_large_thumbnail.as_deref(),
                    item.image_small_thumbnail.as_deref(),
                ]));
            }
        }

        body.push_str("<div class=\"item-info\">");
        body.push_str(&format!("<h1>{}</h1>", esc(&item.name)));
        body.push_str(&format!(
            "<p class=\"item-meta\">Quantity: <strong>{}</strong></p>",
            item.quantity
        ));

        if !item.tags.is_empty() {
            body.push_str("<div class=\"tag-list\">");
            for tag in &item.tags {
                let style = tag
                    .color
                    .as_deref()
                    .filter(|c| !c.is_empty())
                    .map(|c| format!(" style=\"border-left: 3px solid {}\"", esc(c)))
                    .unwrap_or_default();
                body.push_str(&format!(
                    "<span class=\"badge\"{style}>{}</span>",
                    esc(&tag.label)
                ));
            }
            body.push_str("</div>");
        }

        if let Some(ref desc) = item.description {
            if !desc.trim().is_empty() {
                body.push_str(&format!(
                    "<div class=\"item-description\">{}</div>",
                    esc(desc).replace('\n', "<br>")
                ));
            }
        }

        if !item.data.is_empty() {
            body.push_str(&render_data_table(&item.data, prefix, &mut assets));
        }
        body.push_str("</div></div>");

        // Related items (only those included in the exported dataset)
        let exported_related: Vec<&ExportItem> = item
            .related_item_ids
            .iter()
            .filter_map(|rid| item_map.get(rid.as_str()).copied())
            .collect();
        if !exported_related.is_empty() {
            body.push_str(
                "<section class=\"section\"><h2>Related Items</h2><div class=\"card-grid\">",
            );
            for rel in exported_related {
                let thumb = item_images.get(&rel.id).and_then(|(t, _)| t.as_deref());
                body.push_str(&render_entity_card(
                    &format!("../{}/index.html", rel.id),
                    &rel.name,
                    "",
                    "6366f1",
                    thumb,
                    prefix,
                ));
            }
            body.push_str("</div></section>");
        }

        let html = render_page(&nav_ctx, &item.name, prefix, "collections", &body);
        write_file_counted(
            out_dir.join(format!("items/{}/index.html", item.id)),
            &html,
            &mut files_written,
        )?;
    }

    // 4. Wishlists index & detail pages
    if has_wishlists {
        let mut idx_body = String::from("<h1>Wishlists</h1><div class=\"card-grid\">");
        for id in &dataset.root_wishlist_ids {
            if let Some(w) = wl_map.get(id.as_str()) {
                let count = wishes_by_wl.get(&w.id).map(|v| v.len()).unwrap_or(0);
                let cover = wl_covers.get(&w.id).and_then(|o| o.as_deref());
                idx_body.push_str(&render_entity_card(
                    &format!("{}/index.html", w.id),
                    &w.name,
                    &format!("{count} wish{}", if count == 1 { "" } else { "es" }),
                    &w.color,
                    cover,
                    "../",
                ));
            }
        }
        idx_body.push_str("</div>");
        let html = render_page(&nav_ctx, "Wishlists", "../", "wishlists", &idx_body);
        write_file_counted(
            out_dir.join("wishlists/index.html"),
            &html,
            &mut files_written,
        )?;

        for wl in &dataset.wishlists {
            let prefix = "../../";
            let mut body = String::new();
            body.push_str(&format!(
                "<nav class=\"breadcrumbs\"><a href=\"../../index.html\">Home</a> &rsaquo; <a href=\"../index.html\">Wishlists</a> &rsaquo; <span>{}</span></nav>",
                esc(&wl.name)
            ));
            body.push_str(&format!("<h1>{}</h1>", esc(&wl.name)));

            if let Some(children) = child_wishlists.get(&wl.id) {
                if !children.is_empty() {
                    body.push_str("<section class=\"section\"><h2>Sub-wishlists</h2><div class=\"card-grid\">");
                    for child in children {
                        let count = wishes_by_wl.get(&child.id).map(|v| v.len()).unwrap_or(0);
                        let cover = wl_covers.get(&child.id).and_then(|o| o.as_deref());
                        body.push_str(&render_entity_card(
                            &format!("../{}/index.html", child.id),
                            &child.name,
                            &format!("{count} wish{}", if count == 1 { "" } else { "es" }),
                            &child.color,
                            cover,
                            prefix,
                        ));
                    }
                    body.push_str("</div></section>");
                }
            }

            if let Some(wishes) = wishes_by_wl.get(&wl.id) {
                if !wishes.is_empty() {
                    body.push_str(&format!(
                        "<section class=\"section\"><h2>Wishes ({})</h2><div class=\"wish-list\">",
                        wishes.len()
                    ));
                    for wish in wishes {
                        body.push_str(&format!(
                            "<article class=\"wish-card\" id=\"wish-{}\">",
                            wish.id
                        ));
                        if let Some((thumb, full)) = wish_images.get(&wish.id) {
                            if let Some(img) = thumb.as_deref().or(full.as_deref()) {
                                let target = full.as_deref().unwrap_or(img);
                                let lb_attr = if options.interactive_js {
                                    format!(" data-lightbox=\"{prefix}{}\"", esc(target))
                                } else {
                                    String::new()
                                };
                                body.push_str(&format!(
                                    "<a class=\"wish-thumb\" href=\"{prefix}{}\" target=\"_blank\" rel=\"noopener\"{lb_attr}><img src=\"{prefix}{}\" alt=\"{}\" loading=\"lazy\"></a>",
                                    esc(target),
                                    esc(img),
                                    esc(&wish.name)
                                ));
                            } else {
                                body.push_str(&assets.skipped_note(&[
                                    wish.image.as_deref(),
                                    wish.image_small_thumbnail.as_deref(),
                                ]));
                            }
                        }
                        body.push_str("<div class=\"wish-body\">");
                        body.push_str(&format!("<h3>{}</h3>", esc(&wish.name)));
                        if let Some(ref price) = wish.price {
                            if !price.trim().is_empty() {
                                let cur = wish.currency.as_deref().unwrap_or("");
                                body.push_str(&format!(
                                    "<div class=\"wish-price\">{} {}</div>",
                                    esc(price),
                                    esc(cur)
                                ));
                            }
                        }
                        if let Some(ref comment) = wish.comment {
                            if !comment.trim().is_empty() {
                                body.push_str(&format!(
                                    "<p class=\"wish-comment\">{}</p>",
                                    esc(comment).replace('\n', "<br>")
                                ));
                            }
                        }
                        if let Some(ref url) = wish.url {
                            let trimmed = url.trim();
                            if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
                                body.push_str(&format!(
                                    "<a class=\"btn-link\" href=\"{}\" target=\"_blank\" rel=\"noopener noreferrer\">Open link &nearr;</a>",
                                    esc(trimmed)
                                ));
                            }
                        }
                        body.push_str("</div></article>");
                    }
                    body.push_str("</div></section>");
                }
            }

            let html = render_page(&nav_ctx, &wl.name, prefix, "wishlists", &body);
            write_file_counted(
                out_dir.join(format!("wishlists/{}/index.html", wl.id)),
                &html,
                &mut files_written,
            )?;
        }
    }

    // 5. Albums index & detail pages
    if has_albums {
        let mut idx_body = String::from("<h1>Albums</h1><div class=\"card-grid\">");
        for id in &dataset.root_album_ids {
            if let Some(a) = album_map.get(id.as_str()) {
                let count = photos_by_album.get(&a.id).map(|v| v.len()).unwrap_or(0);
                let cover = album_covers.get(&a.id).and_then(|o| o.as_deref());
                idx_body.push_str(&render_entity_card(
                    &format!("{}/index.html", a.id),
                    &a.title,
                    &format!("{count} photo{}", if count == 1 { "" } else { "s" }),
                    &a.color,
                    cover,
                    "../",
                ));
            }
        }
        idx_body.push_str("</div>");
        let html = render_page(&nav_ctx, "Albums", "../", "albums", &idx_body);
        write_file_counted(out_dir.join("albums/index.html"), &html, &mut files_written)?;

        for album in &dataset.albums {
            let prefix = "../../";
            let mut body = String::new();
            body.push_str(&format!(
                "<nav class=\"breadcrumbs\"><a href=\"../../index.html\">Home</a> &rsaquo; <a href=\"../index.html\">Albums</a> &rsaquo; <span>{}</span></nav>",
                esc(&album.title)
            ));
            body.push_str(&format!("<h1>{}</h1>", esc(&album.title)));

            if let Some(children) = child_albums.get(&album.id) {
                if !children.is_empty() {
                    body.push_str(
                        "<section class=\"section\"><h2>Sub-albums</h2><div class=\"card-grid\">",
                    );
                    for child in children {
                        let count = photos_by_album.get(&child.id).map(|v| v.len()).unwrap_or(0);
                        let cover = album_covers.get(&child.id).and_then(|o| o.as_deref());
                        body.push_str(&render_entity_card(
                            &format!("../{}/index.html", child.id),
                            &child.title,
                            &format!("{count} photo{}", if count == 1 { "" } else { "s" }),
                            &child.color,
                            cover,
                            prefix,
                        ));
                    }
                    body.push_str("</div></section>");
                }
            }

            if let Some(photos) = photos_by_album.get(&album.id) {
                if !photos.is_empty() {
                    body.push_str(&format!(
                        "<section class=\"section\"><h2>Photos ({})</h2><div class=\"photo-grid\">",
                        photos.len()
                    ));
                    for photo in photos {
                        body.push_str(&format!(
                            "<figure class=\"photo-card\" id=\"photo-{}\">",
                            photo.id
                        ));
                        if let Some((thumb, full)) = photo_images.get(&photo.id) {
                            if let Some(img) = thumb.as_deref().or(full.as_deref()) {
                                let target = full.as_deref().unwrap_or(img);
                                let lb_attr = if options.interactive_js {
                                    format!(" data-lightbox=\"{prefix}{}\"", esc(target))
                                } else {
                                    String::new()
                                };
                                body.push_str(&format!(
                                    "<a href=\"{prefix}{}\" target=\"_blank\" rel=\"noopener\"{lb_attr}><img src=\"{prefix}{}\" alt=\"{}\" loading=\"lazy\"></a>",
                                    esc(target),
                                    esc(img),
                                    esc(&photo.title)
                                ));
                            } else {
                                body.push_str(&assets.skipped_note(&[
                                    photo.image.as_deref(),
                                    photo.image_small_thumbnail.as_deref(),
                                ]));
                            }
                        }
                        body.push_str("<figcaption>");
                        body.push_str(&format!("<strong>{}</strong>", esc(&photo.title)));
                        let mut meta = Vec::new();
                        if let Some(ref place) = photo.place {
                            if !place.trim().is_empty() {
                                meta.push(esc(place));
                            }
                        }
                        if let Some(taken) = photo.taken_at {
                            meta.push(taken.format("%Y-%m-%d").to_string());
                        }
                        if !meta.is_empty() {
                            body.push_str(&format!(
                                "<div class=\"photo-meta\">{}</div>",
                                meta.join(" &middot; ")
                            ));
                        }
                        if let Some(ref comment) = photo.comment {
                            if !comment.trim().is_empty() {
                                body.push_str(&format!(
                                    "<p class=\"photo-comment\">{}</p>",
                                    esc(comment)
                                ));
                            }
                        }
                        body.push_str("</figcaption></figure>");
                    }
                    body.push_str("</div></section>");
                }
            }

            let html = render_page(&nav_ctx, &album.title, prefix, "albums", &body);
            write_file_counted(
                out_dir.join(format!("albums/{}/index.html", album.id)),
                &html,
                &mut files_written,
            )?;
        }
    }

    // 6. Optional lightweight JS & search index
    if options.interactive_js {
        let index_json = serde_json::to_string(&search_entries)
            .map_err(|e| format!("Failed to serialize search index: {e}"))?;
        write_file_counted(
            out_dir.join("assets/search-index.json"),
            &index_json,
            &mut files_written,
        )?;
        write_file_counted(out_dir.join("assets/app.js"), STATIC_JS, &mut files_written)?;
    }

    Ok(GitHubPagesExportStatsDto {
        collections: dataset.collections.len(),
        items: dataset.items.len(),
        wishlists: dataset.wishlists.len(),
        wishes: dataset.wishes.len(),
        albums: dataset.albums.len(),
        photos: dataset.photos.len(),
        assets: assets.copied_count(),
        files_written: files_written + assets.copied_count(),
        skipped_non_public: options.skipped_non_public,
        skipped_files: assets.skipped,
        site_size: Some(site_size(out_dir)?),
    })
}

/// The size of all files of the site in bytes.
fn site_size(out_dir: &Path) -> Result<u64, String> {
    list_files(out_dir)?
        .iter()
        .map(|file| fs::metadata(out_dir.join(file)).map(|metadata| metadata.len()))
        .sum::<io::Result<u64>>()
        .map_err(|e| format!("Failed to read the size of the site: {e}"))
}

struct NavContext<'a> {
    site_title: &'a str,
    has_collections: bool,
    has_wishlists: bool,
    has_albums: bool,
    interactive_js: bool,
    generated_at: DateTime<Utc>,
}

fn render_page(
    nav: &NavContext<'_>,
    page_title: &str,
    root_prefix: &str,
    active_section: &str,
    body_html: &str,
) -> String {
    let full_title = if page_title == nav.site_title {
        esc(nav.site_title)
    } else {
        format!("{} — {}", esc(page_title), esc(nav.site_title))
    };

    let mut links = String::new();
    if nav.has_collections {
        let cls = if active_section == "collections" {
            " class=\"active\""
        } else {
            ""
        };
        links.push_str(&format!(
            "<a href=\"{root_prefix}collections/index.html\"{cls}>Collections</a>"
        ));
    }
    if nav.has_wishlists {
        let cls = if active_section == "wishlists" {
            " class=\"active\""
        } else {
            ""
        };
        links.push_str(&format!(
            "<a href=\"{root_prefix}wishlists/index.html\"{cls}>Wishlists</a>"
        ));
    }
    if nav.has_albums {
        let cls = if active_section == "albums" {
            " class=\"active\""
        } else {
            ""
        };
        links.push_str(&format!(
            "<a href=\"{root_prefix}albums/index.html\"{cls}>Albums</a>"
        ));
    }

    let search_box = if nav.interactive_js {
        format!(
            "<div class=\"search-wrap\">\
             <input type=\"search\" id=\"site-search\" placeholder=\"Search...\" aria-label=\"Search\" data-root=\"{root_prefix}\">\
             <div id=\"site-search-results\" class=\"search-results\" hidden></div>\
             </div>"
        )
    } else {
        String::new()
    };

    let script_tag = if nav.interactive_js {
        format!(
            "<div id=\"lightbox\" class=\"lightbox\" hidden><button type=\"button\" id=\"lightbox-close\" aria-label=\"Close\">&times;</button><img id=\"lightbox-img\" src=\"\" alt=\"\"></div>\
             <script src=\"{root_prefix}assets/app.js\" defer></script>"
        )
    } else {
        String::new()
    };

    format!(
        "<!DOCTYPE html>\n\
         <html lang=\"en\">\n\
         <head>\n\
         <meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <title>{full_title}</title>\n\
         <link rel=\"stylesheet\" href=\"{root_prefix}assets/style.css\">\n\
         </head>\n\
         <body>\n\
         <header class=\"topbar\">\n\
           <div class=\"topbar-inner\">\n\
             <a class=\"brand\" href=\"{root_prefix}index.html\">{}</a>\n\
             <nav class=\"nav-links\">{links}</nav>\n\
             {search_box}\n\
           </div>\n\
         </header>\n\
         <main class=\"container\">{body_html}</main>\n\
         <footer class=\"footer\">Generated by Koillection &middot; {}</footer>\n\
         {script_tag}\n\
         </body>\n\
         </html>\n",
        esc(nav.site_title),
        time_element(nav.generated_at)
    )
}

fn render_entity_card(
    href: &str,
    title: &str,
    subtitle: &str,
    color_hex: &str,
    cover_rel: Option<&str>,
    root_prefix: &str,
) -> String {
    let safe_color = sanitize_hex_color(color_hex);
    let mut s = format!("<a class=\"card\" href=\"{href}\">");
    if let Some(cover) = cover_rel {
        s.push_str(&format!(
            "<div class=\"card-thumb\"><img src=\"{root_prefix}{}\" alt=\"{}\" loading=\"lazy\"></div>",
            esc(cover),
            esc(title)
        ));
    } else {
        let initial = title
            .chars()
            .next()
            .map(|c| c.to_uppercase().to_string())
            .unwrap_or_else(|| "?".to_string());
        s.push_str(&format!(
            "<div class=\"card-thumb card-thumb-color\" style=\"background:#{safe_color}\"><span>{}</span></div>",
            esc(&initial)
        ));
    }
    s.push_str(&format!(
        "<div class=\"card-body\"><div class=\"card-title\">{}</div>",
        esc(title)
    ));
    if !subtitle.is_empty() {
        s.push_str(&format!("<div class=\"card-meta\">{}</div>", esc(subtitle)));
    }
    s.push_str("</div></a>");
    s
}

fn render_data_table(
    data: &[ExportDatum],
    root_prefix: &str,
    assets: &mut AssetCopier<'_>,
) -> String {
    let mut s =
        String::from("<section class=\"datum-section\"><h2>Details</h2><dl class=\"datum-list\">");
    for d in data {
        let label = d.label.as_deref().unwrap_or(&d.datum_type);
        s.push_str(&format!(
            "<div class=\"datum-row\"><dt>{}</dt><dd>",
            esc(label)
        ));
        match d.datum_type.as_str() {
            "image" | "sign" => {
                let (thumb, full) = assets.copy_image_pair(
                    d.image.as_deref(),
                    d.image_large_thumbnail.as_deref(),
                    d.image_small_thumbnail.as_deref(),
                    label,
                );
                if let Some(img) = thumb.as_deref().or(full.as_deref()) {
                    let target = full.as_deref().unwrap_or(img);
                    s.push_str(&format!(
                        "<a href=\"{root_prefix}{}\" target=\"_blank\" rel=\"noopener\"><img class=\"datum-img\" src=\"{root_prefix}{}\" alt=\"{}\" loading=\"lazy\"></a>",
                        esc(target),
                        esc(img),
                        esc(label)
                    ));
                } else {
                    s.push_str(&assets.skipped_note(&[
                        d.image.as_deref(),
                        d.image_large_thumbnail.as_deref(),
                        d.image_small_thumbnail.as_deref(),
                    ]));
                }
            }
            "file" => {
                if let Some(ref f) = d.file {
                    let owner = d.original_filename.as_deref().unwrap_or(label);
                    if let Some(rel) = assets.copy_path(f, owner) {
                        let name = d.original_filename.as_deref().unwrap_or("Download file");
                        s.push_str(&format!(
                            "<a href=\"{root_prefix}{}\" download>{}</a>",
                            esc(&rel),
                            esc(name)
                        ));
                    } else {
                        s.push_str(&assets.skipped_note(&[Some(f)]));
                    }
                }
            }
            "video" => {
                if let Some(ref video) = d.video {
                    if let Some(rel) = assets.copy_video(video, label) {
                        s.push_str(&format!(
                            "<video class=\"datum-video\" src=\"{root_prefix}{}\" controls preload=\"metadata\"></video>",
                            esc(&rel)
                        ));
                    } else {
                        s.push_str(&assets.skipped_note(&[Some(video)]));
                    }
                }
            }
            "link" => {
                if let Some(ref val) = d.value {
                    let trimmed = val.trim();
                    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
                        s.push_str(&format!(
                            "<a href=\"{}\" target=\"_blank\" rel=\"noopener noreferrer\">{}</a>",
                            esc(trimmed),
                            esc(trimmed)
                        ));
                    } else {
                        s.push_str(&esc(trimmed));
                    }
                }
            }
            "price" => {
                let val = d.value.as_deref().unwrap_or("");
                let cur = d.currency.as_deref().unwrap_or("");
                s.push_str(&format!("{} {}", esc(val), esc(cur)));
            }
            "checkbox" => {
                let checked = matches!(
                    d.value
                        .as_deref()
                        .map(|v| v.to_ascii_lowercase())
                        .as_deref(),
                    Some("1" | "true" | "yes")
                );
                s.push_str(if checked { "Yes" } else { "No" });
            }
            "rating" => {
                let val = d.value.as_deref().unwrap_or("0");
                s.push_str(&format!("{} / 10", esc(val)));
            }
            "list" | "choice-list" => s.push_str(&render_list(d.value.as_deref().unwrap_or(""))),
            _ => s.push_str(&esc_lines(d.value.as_deref().unwrap_or(""))),
        }
        s.push_str("</dd></div>");
    }
    s.push_str("</dl></section>");
    s
}

/// Several entries as a list and a single one as plain text, like Legacy PHP.
fn render_list(value: &str) -> String {
    let entries = shown_list_entries(value);
    match entries.as_slice() {
        [] => String::new(),
        [entry] => esc_lines(entry),
        _ => {
            let entries: String = entries
                .iter()
                .map(|entry| format!("<li>{}</li>", esc_lines(entry)))
                .collect();
            format!("<ul class=\"datum-entries\">{entries}</ul>")
        }
    }
}

fn sanitize_hex_color(raw: &str) -> String {
    let hex: String = raw
        .trim()
        .trim_start_matches('#')
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .take(6)
        .collect();
    if hex.len() == 6 || hex.len() == 3 {
        hex
    } else {
        "4f46e5".to_string()
    }
}

fn write_file_counted(path: PathBuf, content: &str, count: &mut usize) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create parent dir: {e}"))?;
    }
    fs::write(&path, content).map_err(|e| format!("Failed to write {}: {e}", path.display()))?;
    *count += 1;
    Ok(())
}

fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Escaped text that keeps its line breaks.
fn esc_lines(s: &str) -> String {
    esc(s).replace('\n', "<br>")
}

const STATIC_CSS: &str = r#":root {
  --bg: #f8fafc;
  --surface: #ffffff;
  --text: #0f172a;
  --muted: #64748b;
  --border: #e2e8f0;
  --accent: #4f46e5;
  --accent-soft: #eef2ff;
  --radius: 10px;
}
@media (prefers-color-scheme: dark) {
  :root {
    --bg: #0f172a;
    --surface: #1e293b;
    --text: #f1f5f9;
    --muted: #94a3b8;
    --border: #334155;
    --accent: #818cf8;
    --accent-soft: #1e1b4b;
  }
}
* { box-sizing: border-box; }
body {
  margin: 0;
  font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif;
  background: var(--bg);
  color: var(--text);
  line-height: 1.5;
}
a { color: var(--accent); text-decoration: none; }
a:hover { text-decoration: underline; }
.topbar {
  background: var(--surface);
  border-bottom: 1px solid var(--border);
  position: sticky;
  top: 0;
  z-index: 20;
}
.topbar-inner {
  max-width: 1180px;
  margin: 0 auto;
  padding: 0.75rem 1.25rem;
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 1rem;
}
.brand {
  font-weight: 700;
  font-size: 1.15rem;
  color: var(--text);
}
.nav-links {
  display: flex;
  gap: 1rem;
  margin-right: auto;
}
.nav-links a {
  color: var(--muted);
  font-weight: 500;
}
.nav-links a.active, .nav-links a:hover {
  color: var(--accent);
  text-decoration: none;
}
.search-wrap { position: relative; min-width: 220px; }
.search-wrap input {
  width: 100%;
  padding: 0.45rem 0.75rem;
  border-radius: 999px;
  border: 1px solid var(--border);
  background: var(--bg);
  color: var(--text);
}
.search-results {
  position: absolute;
  right: 0;
  top: calc(100% + 6px);
  width: 320px;
  max-height: 360px;
  overflow-y: auto;
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius);
  box-shadow: 0 12px 30px rgba(0,0,0,0.18);
  z-index: 40;
}
.search-result-item {
  display: block;
  padding: 0.6rem 0.85rem;
  border-bottom: 1px solid var(--border);
  color: var(--text);
}
.search-result-item:hover { background: var(--accent-soft); text-decoration: none; }
.search-result-kind { font-size: 0.72rem; text-transform: uppercase; color: var(--muted); }
.container {
  max-width: 1180px;
  margin: 0 auto;
  padding: 1.5rem 1.25rem 3rem;
}
.hero {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius);
  padding: 1.75rem;
  margin-bottom: 2rem;
}
.hero h1 { margin: 0 0 1rem; font-size: 1.85rem; }
.stats-bar { display: flex; flex-wrap: wrap; gap: 1.5rem; }
.stat { display: flex; flex-direction: column; }
.stat-num { font-size: 1.5rem; font-weight: 700; color: var(--accent); }
.stat-label { font-size: 0.85rem; color: var(--muted); }
.section { margin-bottom: 2.25rem; }
.section-header {
  display: flex;
  justify-content: space-between;
  align-items: baseline;
  margin-bottom: 1rem;
}
.breadcrumbs { font-size: 0.9rem; color: var(--muted); margin-bottom: 1rem; }
.card-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(200px, 1fr));
  gap: 1.1rem;
}
.card {
  display: flex;
  flex-direction: column;
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius);
  overflow: hidden;
  color: var(--text);
  transition: transform 0.12s ease, box-shadow 0.12s ease;
}
.card:hover {
  transform: translateY(-2px);
  box-shadow: 0 8px 20px rgba(0,0,0,0.08);
  text-decoration: none;
}
.card-thumb {
  aspect-ratio: 4 / 3;
  background: var(--bg);
  overflow: hidden;
  display: flex;
  align-items: center;
  justify-content: center;
}
.card-thumb img { width: 100%; height: 100%; object-fit: cover; display: block; }
.card-thumb-color { color: #fff; font-size: 2.2rem; font-weight: 700; }
.card-thumb-placeholder { color: var(--muted); font-size: 0.85rem; }
.card-body { padding: 0.8rem 0.9rem; }
.card-title { font-weight: 600; margin-bottom: 0.2rem; }
.card-meta { font-size: 0.85rem; color: var(--muted); }
.card-tags, .tag-list { display: flex; flex-wrap: wrap; gap: 0.35rem; margin-top: 0.5rem; }
.badge {
  display: inline-block;
  font-size: 0.76rem;
  padding: 0.15rem 0.5rem;
  border-radius: 999px;
  background: var(--accent-soft);
  color: var(--accent);
}
.tag-filter-bar { display: flex; flex-wrap: wrap; gap: 0.4rem; margin-bottom: 1rem; }
.tag-chip {
  cursor: pointer;
  border: 1px solid var(--border);
  background: var(--surface);
  color: var(--text);
  padding: 0.3rem 0.7rem;
  border-radius: 999px;
  font-size: 0.85rem;
}
.tag-chip.active { background: var(--accent); color: #fff; border-color: var(--accent); }
.detail-header { display: flex; align-items: center; gap: 1.25rem; margin-bottom: 1.5rem; }
.detail-cover { width: 88px; height: 88px; object-fit: cover; border-radius: var(--radius); border: 1px solid var(--border); }
.item-detail {
  display: grid;
  grid-template-columns: minmax(260px, 380px) 1fr;
  gap: 2rem;
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius);
  padding: 1.5rem;
  margin-bottom: 2rem;
}
@media (max-width: 760px) { .item-detail { grid-template-columns: 1fr; } }
.item-main-image { width: 100%; border-radius: var(--radius); border: 1px solid var(--border); display: block; }
.item-description { margin: 1rem 0; }
.datum-section { margin-top: 1.5rem; }
.datum-list { margin: 0; border-top: 1px solid var(--border); }
.datum-row {
  display: grid;
  grid-template-columns: 180px 1fr;
  gap: 1rem;
  padding: 0.6rem 0;
  border-bottom: 1px solid var(--border);
}
.datum-row dt { font-weight: 600; color: var(--muted); }
.datum-row dd { margin: 0; }
.datum-entries { margin: 0; padding-left: 1.25rem; }
.datum-img { max-width: 240px; max-height: 180px; border-radius: 6px; border: 1px solid var(--border); }
.datum-video { max-width: 100%; max-height: 360px; border-radius: 6px; }
.skipped-file { margin: 0; color: var(--muted); font-style: italic; }
.photo-card .skipped-file { padding: 0.75rem 0.75rem 0; }
.wish-list { display: flex; flex-direction: column; gap: 1rem; }
.wish-card {
  display: flex;
  gap: 1rem;
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius);
  padding: 1rem;
}
.wish-thumb img { width: 110px; height: 110px; object-fit: cover; border-radius: 8px; }
.wish-body h3 { margin: 0 0 0.35rem; }
.wish-price { font-weight: 600; color: var(--accent); margin-bottom: 0.35rem; }
.photo-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(240px, 1fr));
  gap: 1.1rem;
}
.photo-card {
  margin: 0;
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius);
  overflow: hidden;
}
.photo-card img { width: 100%; aspect-ratio: 4/3; object-fit: cover; display: block; }
.photo-card figcaption { padding: 0.75rem; }
.photo-meta { font-size: 0.8rem; color: var(--muted); margin-top: 0.2rem; }
.empty-state {
  text-align: center;
  padding: 3rem 1rem;
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius);
  color: var(--muted);
}
.footer {
  text-align: center;
  padding: 1.5rem;
  color: var(--muted);
  font-size: 0.85rem;
  border-top: 1px solid var(--border);
}
.lightbox {
  position: fixed;
  inset: 0;
  background: rgba(0, 0, 0, 0.88);
  display: flex;
  align-items: center;
  justify-content: center;
  z-index: 100;
  padding: 2rem;
}
.lightbox[hidden] { display: none; }
.lightbox img { max-width: 92vw; max-height: 90vh; border-radius: 8px; }
#lightbox-close {
  position: absolute;
  top: 1rem;
  right: 1.5rem;
  background: transparent;
  border: none;
  color: #fff;
  font-size: 2.2rem;
  cursor: pointer;
}
"#;

const STATIC_JS: &str = r#"(function () {
  // 1. Client-side search
  const input = document.getElementById("site-search");
  const results = document.getElementById("site-search-results");
  if (input && results) {
    let index = null;
    const root = input.getAttribute("data-root") || "";
    async function loadIndex() {
      if (index) return index;
      try {
        const res = await fetch(root + "assets/search-index.json");
        index = await res.json();
      } catch (_) {
        index = [];
      }
      return index;
    }
    input.addEventListener("input", async function () {
      const q = input.value.trim().toLowerCase();
      if (!q) {
        results.hidden = true;
        results.innerHTML = "";
        return;
      }
      const data = await loadIndex();
      const matches = data
        .filter((e) =>
          (e.title && e.title.toLowerCase().includes(q)) ||
          (e.subtitle && e.subtitle.toLowerCase().includes(q)) ||
          (e.tags && e.tags.some((t) => t.toLowerCase().includes(q)))
        )
        .slice(0, 15);
      if (matches.length === 0) {
        results.innerHTML = '<div class="search-result-item">No results</div>';
      } else {
        results.innerHTML = matches
          .map(
            (m) =>
              '<a class="search-result-item" href="' +
              root +
              m.url +
              '"><div class="search-result-kind">' +
              m.kind +
              "</div><div><strong>" +
              escapeHtml(m.title) +
              "</strong></div>" +
              (m.subtitle
                ? '<div class="card-meta">' + escapeHtml(m.subtitle) + "</div>"
                : "") +
              "</a>"
          )
          .join("");
      }
      results.hidden = false;
    });
    document.addEventListener("click", function (ev) {
      if (!results.contains(ev.target) && ev.target !== input) {
        results.hidden = true;
      }
    });
  }

  // 2. Tag filter chips on collection pages
  const bar = document.querySelector("[data-tag-filter-bar]");
  const grid = document.querySelector("[data-filterable-grid]");
  if (bar && grid) {
    bar.addEventListener("click", function (ev) {
      const btn = ev.target.closest("[data-tag-filter]");
      if (!btn) return;
      const tag = btn.getAttribute("data-tag-filter");
      bar.querySelectorAll("[data-tag-filter]").forEach((b) => b.classList.remove("active"));
      btn.classList.add("active");
      grid.querySelectorAll(".card").forEach((card) => {
        if (!tag) {
          card.style.display = "";
        } else {
          const tags = (card.getAttribute("data-tags") || "").split("|");
          card.style.display = tags.includes(tag) ? "" : "none";
        }
      });
    });
  }

  // 3. Lightbox
  const lb = document.getElementById("lightbox");
  const lbImg = document.getElementById("lightbox-img");
  const lbClose = document.getElementById("lightbox-close");
  if (lb && lbImg && lbClose) {
    document.addEventListener("click", function (ev) {
      const trigger = ev.target.closest("[data-lightbox]");
      if (!trigger) return;
      ev.preventDefault();
      lbImg.src = trigger.getAttribute("data-lightbox");
      lb.hidden = false;
    });
    const closeLb = () => {
      lb.hidden = true;
      lbImg.src = "";
    };
    lbClose.addEventListener("click", closeLb);
    lb.addEventListener("click", function (ev) {
      if (ev.target === lb) closeLb();
    });
    document.addEventListener("keydown", function (ev) {
      if (ev.key === "Escape" && !lb.hidden) closeLb();
    });
  }

  function escapeHtml(str) {
    return String(str)
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;");
  }
})();
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::github_pages::image_metadata::test_images;
    use crate::services::github_pages::test_videos;
    use crate::services::upload::{
        read_exif_orientation, save_image_with_small_thumbnail, save_raw_file,
    };

    const MIB: u64 = 1024 * 1024;

    fn sample_dataset() -> ExportDataset {
        ExportDataset {
            root_collection_ids: vec!["col-1".to_string()],
            collections: vec![ExportCollection {
                position: 0,
                id: "col-1".to_string(),
                parent_id: None,
                title: "Retro Games".to_string(),
                color: "4f46e5".to_string(),
                image: None,
                data: vec![],
                visibility: "public".to_string(),
            }],
            items: vec![ExportItem {
                position: 0,
                id: "item-1".to_string(),
                collection_id: "col-1".to_string(),
                name: "Chrono Trigger".to_string(),
                quantity: 1,
                description: Some("SNES classic".to_string()),
                image: Some("uploads/u1/full.jpg".to_string()),
                image_small_thumbnail: Some("uploads/u1/small.jpg".to_string()),
                image_large_thumbnail: None,
                tags: vec![ExportTag {
                    id: "t1".to_string(),
                    label: "RPG".to_string(),
                    color: Some("#ff0000".to_string()),
                    visibility: "public".to_string(),
                }],
                data: vec![ExportDatum {
                    id: "d1".to_string(),
                    datum_type: "text".to_string(),
                    label: Some("Platform".to_string()),
                    value: Some("SNES".to_string()),
                    currency: None,
                    image: None,
                    image_small_thumbnail: None,
                    image_large_thumbnail: None,
                    file: None,
                    video: None,
                    original_filename: None,
                    visibility: "public".to_string(),
                }],
                related_item_ids: vec![],
                visibility: "public".to_string(),
            }],
            tag_labels: vec!["RPG".to_string()],
            ..Default::default()
        }
    }

    #[test]
    fn builds_interactive_site_with_full_images() {
        let tmp = tempfile::tempdir().unwrap();
        let uploads = tmp.path().join("uploads");
        let out = tmp.path().join("out");
        fs::create_dir_all(uploads.join("u1")).unwrap();
        fs::write(uploads.join("u1/full.jpg"), test_images::jpeg(1)).unwrap();
        fs::write(uploads.join("u1/small.jpg"), test_images::png(1)).unwrap();

        let opts = SiteBuildOptions {
            site_title: "My Vault".to_string(),
            username: "alice".to_string(),
            custom_domain: Some("vault.example.com".to_string()),
            image_mode: ImageMode::Full,
            interactive_js: true,
            max_file_size: MIB,
            skipped_non_public: 0,
            generated_at: Utc::now(),
        };

        let stats = build_static_site(&sample_dataset(), &uploads, &out, &opts).unwrap();
        assert_eq!(stats.collections, 1);
        assert_eq!(stats.items, 1);
        assert_eq!(stats.assets, 2);
        assert!(out.join("index.html").is_file());
        assert!(out.join(".nojekyll").is_file());
        assert_eq!(
            fs::read_to_string(out.join("CNAME")).unwrap().trim(),
            "vault.example.com"
        );
        assert!(out.join("assets/app.js").is_file());
        assert!(out.join("assets/search-index.json").is_file());
        let index_html = fs::read_to_string(out.join("index.html")).unwrap();
        assert!(index_html.contains("Retro Games"));
        assert!(index_html.contains("assets/app.js"));
    }

    #[test]
    fn builds_zero_js_site_with_thumbnails_only() {
        let tmp = tempfile::tempdir().unwrap();
        let uploads = tmp.path().join("uploads");
        let out = tmp.path().join("out");
        fs::create_dir_all(uploads.join("u1")).unwrap();
        fs::write(uploads.join("u1/full.jpg"), test_images::jpeg(1)).unwrap();
        fs::write(uploads.join("u1/small.jpg"), test_images::png(1)).unwrap();

        let opts = SiteBuildOptions {
            site_title: String::new(),
            username: "alice".to_string(),
            custom_domain: None,
            image_mode: ImageMode::ThumbnailsOnly,
            interactive_js: false,
            max_file_size: MIB,
            skipped_non_public: 2,
            generated_at: Utc::now(),
        };

        let stats = build_static_site(&sample_dataset(), &uploads, &out, &opts).unwrap();
        assert_eq!(stats.assets, 1); // only small.jpg copied, not full.jpg
        assert_eq!(stats.skipped_non_public, 2);
        assert!(!out.join("assets/app.js").exists());
        assert!(!out.join("assets/search-index.json").exists());
        assert!(!out.join("CNAME").exists());
        let item_html = fs::read_to_string(out.join("items/item-1/index.html")).unwrap();
        assert!(!item_html.contains("<script"));
        assert!(item_html.contains("Chrono Trigger"));
        assert!(item_html.contains("SNES"));
    }

    /// Builds a site with a photo and with an item that has a "file" field for each file.
    fn export(
        image_mode: ImageMode,
        uploads: &Path,
        out: &Path,
        photo: (Option<String>, Option<String>),
        files: &[(&str, &str)],
    ) -> GitHubPagesExportStatsDto {
        let mut dataset = sample_dataset();
        dataset.items[0].image = None;
        dataset.items[0].image_small_thumbnail = None;
        let datum = dataset.items[0].data[0].clone();
        for (path, name) in files {
            dataset.items[0].data.push(ExportDatum {
                datum_type: "file".to_string(),
                file: Some(path.to_string()),
                original_filename: Some(name.to_string()),
                ..datum.clone()
            });
        }
        dataset.photos.push(ExportPhoto {
            id: "photo-1".to_string(),
            album_id: "album-1".to_string(),
            title: "Garden".to_string(),
            comment: None,
            place: None,
            image: photo.0,
            image_small_thumbnail: photo.1,
            taken_at: None,
            visibility: "public".to_string(),
        });
        let options = SiteBuildOptions {
            site_title: String::new(),
            username: "alice".to_string(),
            custom_domain: None,
            image_mode,
            interactive_js: true,
            max_file_size: MIB,
            skipped_non_public: 0,
            generated_at: Utc::now(),
        };
        build_static_site(&dataset, uploads, out, &options).unwrap()
    }

    #[test]
    fn publishes_images_without_metadata_and_leaves_the_uploads_alone() {
        for image_mode in [ImageMode::Full, ImageMode::ThumbnailsOnly] {
            for (image, extension) in [
                (test_images::jpeg(6), "jpg"),
                (test_images::png(6), "png"),
                (test_images::webp(6), "webp"),
            ] {
                let tmp = tempfile::tempdir().unwrap();
                let uploads = tmp.path().join("uploads");
                let out = tmp.path().join("out");
                let name = format!("photo.{extension}");
                // The image is too small to get a thumbnail
                let photo = save_image_with_small_thumbnail(
                    &uploads,
                    "u1",
                    1_000_000,
                    &image,
                    Some(&name),
                    None,
                    None,
                )
                .unwrap();
                assert_eq!(photo.small_thumbnail, None);
                // Without a known extension, only the content shows that this is an image
                let file =
                    save_raw_file(&uploads, "u1", 1_000_000, &image, Some("photo.xyz"), None)
                        .unwrap();
                assert!(file.ends_with(".bin"));

                let stats = export(
                    image_mode.clone(),
                    &uploads,
                    &out,
                    (Some(photo.image.clone()), None),
                    &[(&file, "photo.xyz")],
                );
                assert_eq!(stats.assets, 2);
                assert_eq!(stats.skipped_files, []);
                for path in [photo.image, file] {
                    let upload = uploads.join(path.strip_prefix("uploads/").unwrap());
                    assert_eq!(fs::read(upload).unwrap(), image);
                    let flat_name = path.replacen("uploads/", "", 1).replace('/', "_");
                    let published = fs::read(out.join("assets/media").join(flat_name)).unwrap();
                    let secret = test_images::SECRET.as_bytes();
                    assert!(!test_images::contains(&published, secret));
                    assert!(test_images::contains(&published, test_images::ICC_PROFILE));
                    assert_eq!(read_exif_orientation(&published), 6);
                }
            }
        }
    }

    #[test]
    fn skips_and_reports_images_that_cannot_be_cleaned() {
        let tmp = tempfile::tempdir().unwrap();
        let uploads = tmp.path().join("uploads");
        let out = tmp.path().join("out");
        fs::create_dir_all(uploads.join("u1")).unwrap();
        let jpeg = test_images::jpeg(1);
        for (name, content) in [
            ("damaged.jpg", &jpeg[..jpeg.len() / 2]),
            ("small.jpg", &jpeg),
            ("unknown.png", b"SECRET"),
            ("photo.avif", b"\0\0\0\x14ftypavif\0\0\0\0mif1SECRET"),
            ("manual.pdf", b"%PDF-1.7 unchanged"),
        ] {
            fs::write(uploads.join("u1").join(name), content).unwrap();
        }

        let stats = export(
            ImageMode::Full,
            &uploads,
            &out,
            (
                Some("uploads/u1/damaged.jpg".to_string()),
                Some("uploads/u1/small.jpg".to_string()),
            ),
            &[
                ("uploads/u1/unknown.png", "map.png"),
                ("uploads/u1/photo.avif", "beach.avif"),
                ("uploads/u1/photo.avif", "again.avif"),
                ("uploads/u1/manual.pdf", "manual.pdf"),
            ],
        );
        let skipped: Vec<_> = stats
            .skipped_files
            .iter()
            .map(|file| file.name.as_str())
            .collect();
        assert_eq!(
            skipped,
            [
                "Garden (damaged.jpg)",
                "map.png (unknown.png)",
                "beach.avif (photo.avif)"
            ]
        );
        assert!(stats.skipped_files[0].reason.contains("damaged"));
        assert!(stats.skipped_files[2].reason.contains("format"));

        let mut published: Vec<_> = fs::read_dir(out.join("assets/media"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        published.sort();
        assert_eq!(published, ["u1_manual.pdf", "u1_small.jpg"]);
        assert_eq!(stats.assets, 2);
        assert_eq!(
            fs::read(out.join("assets/media/u1_manual.pdf")).unwrap(),
            b"%PDF-1.7 unchanged"
        );
        let page = fs::read_to_string(out.join("items/item-1/index.html")).unwrap();
        assert!(!page.contains("beach.avif"));
    }

    #[test]
    fn avif_thumbnails_are_never_replaced_by_the_original_in_thumbnails_only_mode() {
        for (image_mode, published, skipped) in
            [(ImageMode::Full, 1, 0), (ImageMode::ThumbnailsOnly, 0, 1)]
        {
            let tmp = tempfile::tempdir().unwrap();
            let uploads = tmp.path().join("uploads");
            let out = tmp.path().join("out");
            fs::create_dir_all(uploads.join("u1")).unwrap();
            fs::write(uploads.join("u1/a.jpg"), test_images::jpeg(1)).unwrap();
            let thumbnail = b"\0\0\0\x14ftypavif\0\0\0\0mif1";
            fs::write(uploads.join("u1/a_small.avif"), thumbnail).unwrap();

            let photo = (
                Some("uploads/u1/a.jpg".to_string()),
                Some("uploads/u1/a_small.avif".to_string()),
            );
            let stats = export(image_mode, &uploads, &out, photo, &[]);
            assert_eq!(stats.assets, published);
            assert_eq!(stats.skipped_files.len(), skipped);
            assert_eq!(out.join("assets/media/u1_a.jpg").exists(), published == 1);
        }
    }

    #[test]
    fn lists_show_their_entries() {
        for (value, expected) in [
            // Several entries, in the stored order
            (
                r#"["C, D","A"]"#,
                r#"<ul class="datum-entries"><li>C, D</li><li>A</li></ul>"#,
            ),
            (
                r#"["caf\u00e9","<b>x</b>"]"#,
                r#"<ul class="datum-entries"><li>café</li><li>&lt;b&gt;x&lt;/b&gt;</li></ul>"#,
            ),
            // One or none
            (r#"["One, <i>"]"#, "One, &lt;i&gt;"),
            ("[]", ""),
            ("", ""),
            // Not JSON
            ("Red; <Blue>\nGreen", "Red; &lt;Blue&gt;<br>Green"),
            // Numbers keep their digits
            (
                r#"["a", -1, 2.50, 12345678901234567890123]"#,
                "<ul class=\"datum-entries\"><li>a</li><li>-1</li><li>2.50</li>\
                 <li>12345678901234567890123</li></ul>",
            ),
            ("[7]", "7"),
            // Other contents are shown as they are stored
            (r#"["a",null]"#, "[&quot;a&quot;,null]"),
            ("[1,true]", "[1,true]"),
            (r#"[["a"],"b"]"#, "[[&quot;a&quot;],&quot;b&quot;]"),
            (r#"{"a":"<b>"}"#, "{&quot;a&quot;:&quot;&lt;b&gt;&quot;}"),
        ] {
            assert_eq!(render_list(value), expected, "{value}");
        }
    }

    #[test]
    fn item_and_collection_pages_show_lists() {
        let tmp = tempfile::tempdir().unwrap();
        let mut dataset = sample_dataset();
        let datum = dataset.items[0].data[0].clone();
        let list = |datum_type: &str, value: Option<&str>| ExportDatum {
            datum_type: datum_type.to_string(),
            value: value.map(str::to_string),
            ..datum.clone()
        };
        dataset.items[0].data = vec![
            list("choice-list", Some(r#"["Mint","Boxed"]"#)),
            list("list", None),
        ];
        dataset.collections[0].data = vec![list("list", Some(r#"["A, B","C"]"#))];
        let options = SiteBuildOptions {
            site_title: String::new(),
            username: "alice".to_string(),
            custom_domain: None,
            image_mode: ImageMode::Full,
            interactive_js: true,
            max_file_size: MIB,
            skipped_non_public: 0,
            generated_at: Utc::now(),
        };
        build_static_site(&dataset, tmp.path(), &tmp.path().join("out"), &options).unwrap();

        let page = |path: &str| fs::read_to_string(tmp.path().join("out").join(path)).unwrap();
        let item = page("items/item-1/index.html");
        assert!(item.contains("<li>Mint</li><li>Boxed</li></ul></dd>"));
        assert!(item.contains("<dd></dd>"));
        let collection = page("collections/col-1/index.html");
        assert!(collection.contains("<li>A, B</li><li>C</li></ul></dd>"));
    }

    /// A dataset with every kind of file. The names of the uploads are the keys below `u1/`.
    fn dataset_with_files() -> ExportDataset {
        let path = |name: &str| Some(format!("uploads/u1/{name}"));
        let mut dataset = sample_dataset();
        let datum = dataset.items[0].data[0].clone();
        let field = |datum_type: &str, label: &str| ExportDatum {
            datum_type: datum_type.to_string(),
            label: Some(label.to_string()),
            value: None,
            ..datum.clone()
        };
        dataset.collections[0].image = path("cover.png");
        dataset.collections[0].data = vec![ExportDatum {
            video: path("shelf.webm"),
            ..field("video", "Tour")
        }];
        dataset.items[0].image = path("item.png");
        dataset.items[0].image_small_thumbnail = None;
        dataset.items[0].data = vec![
            ExportDatum {
                video: path("item.mp4"),
                ..field("video", "Clip")
            },
            ExportDatum {
                file: path("manual.pdf"),
                original_filename: Some("manual.pdf".to_string()),
                ..field("file", "Manual")
            },
            ExportDatum {
                image: path("scan.png"),
                ..field("image", "Scan")
            },
            field("video", "Empty"),
        ];
        dataset.root_album_ids = vec!["album-1".to_string()];
        dataset.albums = vec![ExportAlbum {
            id: "album-1".to_string(),
            parent_id: None,
            title: "Trips".to_string(),
            color: String::new(),
            image: None,
            visibility: "public".to_string(),
        }];
        dataset.photos = vec![ExportPhoto {
            id: "photo-1".to_string(),
            album_id: "album-1".to_string(),
            title: "Garden".to_string(),
            comment: None,
            place: None,
            image: path("photo.png"),
            image_small_thumbnail: None,
            taken_at: None,
            visibility: "public".to_string(),
        }];
        dataset.root_wishlist_ids = vec!["wishlist-1".to_string()];
        dataset.wishlists = vec![ExportWishlist {
            id: "wishlist-1".to_string(),
            parent_id: None,
            name: "Later".to_string(),
            color: String::new(),
            image: None,
            visibility: "public".to_string(),
        }];
        dataset.wishes = vec![ExportWish {
            id: "wish-1".to_string(),
            wishlist_id: "wishlist-1".to_string(),
            name: "Lamp".to_string(),
            url: None,
            price: None,
            currency: None,
            comment: None,
            image: path("wish.png"),
            image_small_thumbnail: None,
            visibility: "public".to_string(),
        }];
        dataset
    }

    struct Site {
        stats: GitHubPagesExportStatsDto,
        out: tempfile::TempDir,
    }

    impl Site {
        fn build(uploads: &Path, image_mode: ImageMode, max_file_size: u64) -> Self {
            let out = tempfile::tempdir().unwrap();
            let options = SiteBuildOptions {
                site_title: String::new(),
                username: "alice".to_string(),
                custom_domain: None,
                image_mode,
                interactive_js: false,
                max_file_size,
                skipped_non_public: 0,
                generated_at: Utc::now(),
            };
            let stats =
                build_static_site(&dataset_with_files(), uploads, out.path(), &options).unwrap();
            Self { stats, out }
        }

        fn page(&self, path: &str) -> String {
            fs::read_to_string(self.out.path().join(path).join("index.html")).unwrap()
        }

        fn notes(&self) -> Vec<usize> {
            [
                "items/item-1",
                "collections/col-1",
                "albums/album-1",
                "wishlists/wishlist-1",
            ]
            .iter()
            .map(|path| self.page(path).matches("Not published: ").count())
            .collect()
        }

        fn skipped(&self) -> Vec<(&str, &str)> {
            self.stats
                .skipped_files
                .iter()
                .map(|file| (file.name.as_str(), file.reason.as_str()))
                .collect()
        }
    }

    #[test]
    fn publishes_videos_of_items_and_collections() {
        let uploads = tempfile::tempdir().unwrap();
        fs::create_dir(uploads.path().join("u1")).unwrap();
        for name in ["cover.png", "item.png", "scan.png", "photo.png", "wish.png"] {
            fs::write(uploads.path().join("u1").join(name), test_images::png(1)).unwrap();
        }
        let videos = [
            ("item.mp4", test_videos::phone_video(true, b"mp42").0),
            ("shelf.webm", test_videos::webm_video(false).0),
        ];
        for (name, content) in &videos {
            fs::write(uploads.path().join("u1").join(name), content).unwrap();
        }
        fs::write(uploads.path().join("u1/manual.pdf"), "manual.pdf").unwrap();
        for image_mode in [ImageMode::Full, ImageMode::ThumbnailsOnly] {
            let site = Site::build(uploads.path(), image_mode, MIB);
            assert_eq!(site.skipped(), []);
            assert_eq!(site.notes(), [0, 0, 0, 0]);
            for (page, video) in [
                ("items/item-1", "item.mp4"),
                ("collections/col-1", "shelf.webm"),
            ] {
                let html = site.page(page);
                assert!(html.contains(&format!(
                    "<video class=\"datum-video\" src=\"../../assets/media/u1_{video}\" controls \
                     preload=\"metadata\"></video>"
                )));
                assert!(!html.contains("<script"));
                let published = site.out.path().join(format!("assets/media/u1_{video}"));
                let published = fs::read(published).unwrap();
                let secret = test_videos::SECRET.as_bytes();
                assert!(!test_images::contains(&published, secret));
                let upload = fs::read(uploads.path().join("u1").join(video)).unwrap();
                assert_eq!(published.len(), upload.len());
                assert!(videos.contains(&(video, upload)), "the upload is unchanged");
            }
            assert!(site
                .page("items/item-1")
                .contains("<dt>Empty</dt><dd></dd>"));
            // The images are smaller without their metadata
            let paths = list_files(site.out.path()).unwrap();
            let published = paths
                .iter()
                .map(|path| fs::read(site.out.path().join(path)).unwrap().len() as u64)
                .sum();
            assert_eq!(site.stats.site_size, Some(published));
        }
    }

    #[test]
    fn skips_and_reports_videos_that_cannot_be_cleaned() {
        let tmp = tempfile::tempdir().unwrap();
        let uploads = tmp.path().join("uploads");
        let out = tmp.path().join("out");
        fs::create_dir_all(uploads.join("u1")).unwrap();
        let (movie, _) = test_videos::phone_video(true, b"qt  ");
        for (name, content) in [
            // Uploads with other extensions than those allowed get this one
            ("movie.bin", &movie[..]),
            ("cut.mp4", &movie[..movie.len() - 1]),
            ("cut.bin", &movie[..movie.len() / 2]),
            ("camera.bin", b"RIFF\0\0\0\0AVI LISTSECRET"),
            ("text.webm", b"SECRET"),
            ("sound.mp3", b"ID3 unchanged"),
        ] {
            fs::write(uploads.join("u1").join(name), content).unwrap();
        }
        // As in a folder with restored backups
        let read_only = fs::Permissions::from_mode(0o444);
        fs::set_permissions(uploads.join("u1/movie.bin"), read_only).unwrap();

        let stats = export(
            ImageMode::Full,
            &uploads,
            &out,
            (None, None),
            &[
                ("uploads/u1/movie.bin", "movie.mov"),
                ("uploads/u1/cut.mp4", "cut.mp4"),
                ("uploads/u1/cut.bin", "cut.mov"),
                ("uploads/u1/camera.bin", "camera.avi"),
                ("uploads/u1/text.webm", "text.webm"),
                ("uploads/u1/sound.mp3", "sound.mp3"),
            ],
        );
        let skipped: Vec<_> = stats
            .skipped_files
            .iter()
            .map(|file| (file.name.as_str(), file.reason.as_str()))
            .collect();
        assert_eq!(
            skipped,
            [
                ("cut.mp4 (cut.mp4)", video_metadata::DAMAGED),
                ("cut.mov (cut.bin)", video_metadata::DAMAGED),
                ("camera.avi (camera.bin)", video_metadata::UNSUPPORTED),
                ("text.webm (text.webm)", video_metadata::NO_VIDEO),
            ]
        );
        let media = out.join("assets/media");
        assert_eq!(fs::read_dir(&media).unwrap().count(), 2);
        let published = fs::read(media.join("u1_movie.bin")).unwrap();
        assert!(!test_images::contains(&published, b"SECRET"));
        assert_eq!(fs::read(uploads.join("u1/movie.bin")).unwrap(), movie);
        assert_eq!(
            fs::read(media.join("u1_sound.mp3")).unwrap(),
            b"ID3 unchanged"
        );
    }

    #[test]
    fn the_size_of_the_site_counts_every_file_once() {
        let uploads = tempfile::tempdir().unwrap();
        fs::create_dir(uploads.path().join("u1")).unwrap();
        fs::write(uploads.path().join("u1/a.pdf"), vec![b'x'; 100_000]).unwrap();
        let size = |files: &[(&str, &str)]| {
            let out = tempfile::tempdir().unwrap();
            let no_photo = (None, None);
            let stats = export(ImageMode::Full, uploads.path(), out.path(), no_photo, files);
            stats.site_size.unwrap()
        };
        let none = size(&[]);
        let once = size(&[("uploads/u1/a.pdf", "a.pdf")]);
        let twice = size(&[
            ("uploads/u1/a.pdf", "a.pdf"),
            ("/uploads/u1/a.pdf", "b.pdf"),
        ]);
        assert!((100_000..110_000).contains(&(once - none)));
        // Only the page gets larger
        assert!((1..1000).contains(&(twice - once)));
    }

    #[test]
    fn a_video_field_needs_a_video() {
        let tmp = tempfile::tempdir().unwrap();
        let (src, dst) = (tmp.path().join("a.bin"), tmp.path().join("b.bin"));
        fs::write(&src, "SECRET").unwrap();
        let no_video = Err(video_metadata::NO_VIDEO);
        assert_eq!(publish_file(&src, &dst, MIB, true), no_video);
        assert!(!dst.exists());
        assert_eq!(publish_file(&src, &dst, MIB, false), Ok(()));
    }

    #[test]
    fn leaves_out_files_over_the_maximum_size() {
        let uploads = tempfile::tempdir().unwrap();
        let dir = uploads.path().join("u1");
        fs::create_dir(&dir).unwrap();
        let image = test_images::png(1);
        let clean_size = remove_metadata(detect(&image).unwrap(), &image)
            .unwrap()
            .len() as u64;
        assert!(clean_size < image.len() as u64);
        for name in ["cover.png", "item.png", "scan.png", "photo.png", "wish.png"] {
            fs::write(dir.join(name), &image).unwrap();
        }
        let video_size = test_videos::CLIP_MP4.len() as u64;
        assert!(video_size > clean_size);
        for (name, content) in [
            ("item.mp4", test_videos::CLIP_MP4),
            ("shelf.webm", test_videos::CLIP_WEBM),
            ("manual.pdf", &vec![b'x'; clean_size as usize + 1]),
        ] {
            fs::write(dir.join(name), content).unwrap();
        }

        // The size of an image counts without its metadata
        let site = Site::build(uploads.path(), ImageMode::Full, clean_size);
        assert_eq!(
            site.skipped(),
            [
                ("Tour (shelf.webm)", TOO_LARGE),
                ("Clip (item.mp4)", TOO_LARGE),
                ("manual.pdf (manual.pdf)", TOO_LARGE),
            ]
        );
        assert_eq!(site.notes(), [2, 1, 0, 0]);
        assert_eq!(site.stats.assets, 5);
        let item = site.page("items/item-1");
        assert!(!item.contains("<video") && !item.contains("download"));

        for image_mode in [ImageMode::Full, ImageMode::ThumbnailsOnly] {
            let site = Site::build(uploads.path(), image_mode, clean_size - 1);
            assert_eq!(site.stats.skipped_files.len(), 8);
            assert_eq!(site.stats.assets, 0);
            // No note for the cover of the collection
            assert_eq!(site.notes(), [4, 1, 1, 1]);
            let media = site.out.path().join("assets/media");
            assert_eq!(fs::read_dir(media).unwrap().count(), 0);
        }

        let site = Site::build(uploads.path(), ImageMode::Full, video_size - 1);
        assert_eq!(site.skipped(), [("Clip (item.mp4)", TOO_LARGE)]);
        let site = Site::build(uploads.path(), ImageMode::Full, video_size);
        assert_eq!(site.skipped(), []);
    }

    #[test]
    fn huge_images_are_skipped_without_reading_them() {
        let tmp = tempfile::tempdir().unwrap();
        let (src, dst) = (tmp.path().join("a.jpg"), tmp.path().join("b.jpg"));
        fs::write(&src, &test_images::jpeg(1)[..100]).unwrap();
        let file = fs::OpenOptions::new().write(true).open(&src).unwrap();
        // Reading it would show that it is damaged
        file.set_len(METADATA_ALLOWANCE + 11).unwrap();
        assert_eq!(publish_file(&src, &dst, 10, false), Err(TOO_LARGE));
        file.set_len(METADATA_ALLOWANCE + 10).unwrap();
        assert_ne!(publish_file(&src, &dst, 10, false), Err(TOO_LARGE));
        assert!(!dst.exists());
    }

    #[test]
    fn missing_files_are_reported_and_do_not_stop_the_export() {
        let uploads = tempfile::tempdir().unwrap();
        let site = Site::build(uploads.path(), ImageMode::Full, MIB);
        assert_eq!(site.stats.assets, 0);
        assert_eq!(site.stats.skipped_files.len(), 8);
        assert!(site
            .skipped()
            .contains(&("Clip (item.mp4)", "The file is missing")));
        assert!(site.page("items/item-1").contains(
            "<dt>Clip</dt><dd><p class=\"skipped-file\">Not published: The file is missing.</p></dd>"
        ));
        assert_eq!(site.notes(), [4, 1, 1, 1]);
    }
}
