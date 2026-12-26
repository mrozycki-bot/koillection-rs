use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, Read};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use chrono::{DateTime, NaiveDateTime, Utc};
use koillection_shared::{GitHubPagesExportStatsDto, GitHubPagesSkippedFileDto};
use serde::Serialize;

use crate::services::github_pages::image_metadata::{detect, remove_metadata, DETECT_BYTES};
use crate::services::github_pages::site_pages::{
    count_of, esc, esc_lines, host_of, is_web_address, render_cover, render_facts, render_fields,
    render_filter, render_head, render_item_grid, render_nothing, render_round_grid,
    render_section, render_tags, Card, Enlargeable, Frame, Page, Section, FONTS, STATIC_CSS,
    STATIC_JS,
};
use crate::services::github_pages::site_sync::list_files;
use crate::services::github_pages::video_metadata;
use crate::services::upload::read_exif_orientation;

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
    image: Option<String>,
}

/// How much larger than the maximum an image may be before its metadata is removed. Larger ones are
/// not read into memory, because they are most likely too large without it as well.
const METADATA_ALLOWANCE: u64 = 32 * 1024 * 1024;

const MOST_TAGS_IN_LISTS: usize = 4;

const TOO_LARGE: &str = "The file is larger than the maximum file size of the export";

pub(super) struct AssetCopier<'a> {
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
    pub(super) fn copy_path(&mut self, db_path: &str, owner: &str) -> Option<String> {
        self.copy_upload(db_path, owner, false)
    }

    /// Like [`Self::copy_path`], for a file that is not published if it is not a video.
    pub(super) fn copy_video(&mut self, db_path: &str, owner: &str) -> Option<String> {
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
    pub(super) fn skipped_note(&self, paths: &[Option<&str>]) -> String {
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
    pub(super) fn copy_image_pair(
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
                format!("{cleaned}\n"),
                &mut files_written,
            )?;
        }
    }

    // Write CSS and fonts
    write_file_counted(
        out_dir.join("assets/style.css"),
        STATIC_CSS,
        &mut files_written,
    )?;
    for (name, content) in FONTS {
        let path = out_dir.join("assets/fonts").join(name);
        write_file_counted(path, content, &mut files_written)?;
    }

    // Build lookup maps
    let col_map: HashMap<&str, &ExportCollection> = dataset
        .collections
        .iter()
        .map(|c| (c.id.as_str(), c))
        .collect();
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

    let site_title = if options.site_title.trim().is_empty() {
        format!("{}'s Collection", options.username)
    } else {
        options.site_title.trim().to_string()
    };
    let frame = Frame {
        site_title: &site_title,
        sections: [
            (Section::Collections, dataset.collections.len()),
            (Section::Wishlists, dataset.wishlists.len()),
            (Section::Albums, dataset.albums.len()),
        ]
        .into_iter()
        .filter(|(_, count)| *count > 0)
        .map(|(section, _)| section)
        .collect(),
        interactive_js: options.interactive_js,
        generated_at: options.generated_at,
    };
    let mut write_page = |path: &str, page: &Page<'_>| {
        write_file_counted(out_dir.join(path), frame.render(page), &mut files_written)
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
            subtitle: count_of(count_in(&items_by_col, &c.id), "item", "items"),
            url: format!("collections/{}/index.html", c.id),
            tags: vec![],
            image: col_covers.get(&c.id).cloned().flatten(),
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
            image: item_images
                .get(&item.id)
                .and_then(|(thumb, _)| thumb.clone()),
        });
    }
    for w in &dataset.wishlists {
        search_entries.push(SearchEntry {
            kind: "Wishlist".to_string(),
            title: w.name.clone(),
            subtitle: count_of(count_in(&wishes_by_wl, &w.id), "wish", "wishes"),
            url: format!("wishlists/{}/index.html", w.id),
            tags: vec![],
            image: wl_covers.get(&w.id).cloned().flatten(),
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
            image: wish_images
                .get(&wish.id)
                .and_then(|(thumb, _)| thumb.clone()),
        });
    }
    for a in &dataset.albums {
        search_entries.push(SearchEntry {
            kind: "Album".to_string(),
            title: a.title.clone(),
            subtitle: count_of(count_in(&photos_by_album, &a.id), "photo", "photos"),
            url: format!("albums/{}/index.html", a.id),
            tags: vec![],
            image: album_covers.get(&a.id).cloned().flatten(),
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
            image: photo_images
                .get(&photo.id)
                .and_then(|(thumb, _)| thumb.clone()),
        });
    }

    // Links to all collections, wishlists and albums
    let collection_cards: HashMap<&str, Card<'_>> = dataset
        .collections
        .iter()
        .map(|c| {
            let card = Card {
                path: entry_path(Section::Collections, &c.id),
                name: &c.title,
                color: Some(&c.color),
                image: cover_of(&col_covers, &c.id),
                details: vec![count_of(count_in(&items_by_col, &c.id), "item", "items")],
                tags: vec![],
            };
            (c.id.as_str(), card)
        })
        .collect();
    let wishlist_cards: HashMap<&str, Card<'_>> = dataset
        .wishlists
        .iter()
        .map(|w| {
            let card = Card {
                path: entry_path(Section::Wishlists, &w.id),
                name: &w.name,
                color: Some(&w.color),
                image: cover_of(&wl_covers, &w.id),
                details: vec![count_of(count_in(&wishes_by_wl, &w.id), "wish", "wishes")],
                tags: vec![],
            };
            (w.id.as_str(), card)
        })
        .collect();
    let album_cards: HashMap<&str, Card<'_>> = dataset
        .albums
        .iter()
        .map(|a| {
            let card = Card {
                path: entry_path(Section::Albums, &a.id),
                name: &a.title,
                color: Some(&a.color),
                image: cover_of(&album_covers, &a.id),
                details: vec![count_of(
                    count_in(&photos_by_album, &a.id),
                    "photo",
                    "photos",
                )],
                tags: vec![],
            };
            (a.id.as_str(), card)
        })
        .collect();

    // 1. Home page and the overviews of the sections
    let mut home = String::new();
    for section in &frame.sections {
        let (root_ids, cards) = match section {
            Section::Collections => (&dataset.root_collection_ids, &collection_cards),
            Section::Wishlists => (&dataset.root_wishlist_ids, &wishlist_cards),
            Section::Albums => (&dataset.root_album_ids, &album_cards),
        };
        let roots = || root_ids.iter().filter_map(|id| cards.get(id.as_str()));
        let path = format!("{}/index.html", section.folder());
        let link_text = format!("All {}", section.folder());
        home.push_str(&render_section(
            section.title(),
            Some((&path, &link_text)),
            &render_round_grid(roots(), ""),
        ));
        let page = Page {
            title: section.title(),
            root: "../",
            section: Some(*section),
            is_overview: true,
            above: vec![],
            body: render_head("", section.title(), &[]) + &render_round_grid(roots(), "../"),
        };
        write_page(&path, &page)?;
    }
    if frame.sections.is_empty() {
        home = render_nothing("No collections, wishlists, or albums were selected for export.");
    }
    let facts: Vec<String> = [
        (dataset.collections.len(), "collection", "collections"),
        (dataset.items.len(), "item", "items"),
        (dataset.wishlists.len(), "wishlist", "wishlists"),
        (dataset.albums.len(), "album", "albums"),
    ]
    .into_iter()
    .filter(|(count, ..)| *count > 0)
    .map(|(count, one, many)| count_of(count, one, many))
    .collect();
    let page = Page {
        title: &site_title,
        root: "",
        section: None,
        is_overview: false,
        above: vec![],
        body: render_head("", &site_title, &facts) + &home,
    };
    write_page("index.html", &page)?;

    // All other pages are two folders below the root
    let root = "../../";

    let mut item_cards: HashMap<&str, Card<'_>> = HashMap::new();
    for item in &dataset.items {
        let mut details = Vec::new();
        if item.quantity > 1 {
            details.push(copies_of(item));
        }
        let tags: Vec<&str> = item.tags.iter().map(|tag| tag.label.as_str()).collect();
        if !tags.is_empty() {
            details.push(tags[..tags.len().min(MOST_TAGS_IN_LISTS)].join(", "));
        }
        let card = Card {
            path: format!("items/{}/index.html", item.id),
            name: &item.name,
            color: None,
            image: item_images
                .get(&item.id)
                .and_then(|(thumb, _)| thumb.as_deref()),
            details,
            tags,
        };
        item_cards.insert(&item.id, card);
    }

    // 2. Collections
    for col in &dataset.collections {
        let no_items = Vec::new();
        let items = items_by_col.get(&col.id).unwrap_or(&no_items);
        let children = child_collections
            .get(&col.id)
            .map_or(&[][..], Vec::as_slice);
        let mut facts = vec![count_of(items.len(), "item", "items")];
        if !children.is_empty() {
            facts.push(count_of(children.len(), "subcollection", "subcollections"));
        }
        let cover = render_cover(
            root,
            cover_of(&col_covers, &col.id),
            &col.title,
            Some(&col.color),
        );
        let mut body = render_head(&cover, &col.title, &facts);
        body.push_str(&render_fields(&col.data, root, &mut assets));
        if !children.is_empty() {
            let cards = children.iter().map(|c| &collection_cards[c.id.as_str()]);
            let grid = render_round_grid(cards, root);
            body.push_str(&render_section("Subcollections", None, &grid));
        }
        if !items.is_empty() {
            let used: HashSet<&str> = items
                .iter()
                .flat_map(|item| item.tags.iter().map(|tag| tag.label.as_str()))
                .collect();
            let labels: Vec<&str> = dataset
                .tag_labels
                .iter()
                .map(String::as_str)
                .filter(|label| used.contains(label))
                .collect();
            let with_filter = options.interactive_js && !labels.is_empty();
            let mut content = String::new();
            if with_filter {
                content.push_str(&render_filter(&labels));
            }
            let cards = items.iter().map(|item| &item_cards[item.id.as_str()]);
            content.push_str(&render_item_grid(cards, root, with_filter));
            body.push_str(&render_section("Items", None, &content));
        } else if children.is_empty() {
            body.push_str(&render_nothing("There are no items in this collection."));
        }

        let above = ancestors(&col_map, &col.id, col.parent_id.as_deref(), |c| {
            c.parent_id.as_deref()
        });
        let page = Page {
            title: &col.title,
            root,
            section: Some(Section::Collections),
            is_overview: false,
            above: above
                .iter()
                .map(|c| (entry_path(Section::Collections, &c.id), c.title.as_str()))
                .collect(),
            body,
        };
        write_page(&entry_path(Section::Collections, &col.id), &page)?;
    }

    // 3. Items
    for item in &dataset.items {
        let image = item_images
            .get(&item.id)
            .and_then(|(thumb, full)| full.as_deref().or(thumb.as_deref()));
        let cover = if let Some(image) = image {
            let picture = Enlargeable {
                class: "cover",
                root,
                file: image,
                title: &item.name,
                about: "",
            };
            picture.render(&format!(
                "<img src=\"{root}{}\" alt=\"{}\">",
                esc(image),
                esc(&item.name)
            ))
        } else {
            format!(
                "<div class=\"cover\">{}{}</div>",
                render_cover(root, None, &item.name, None),
                assets.skipped_note(&[
                    item.image.as_deref(),
                    item.image_large_thumbnail.as_deref(),
                    item.image_small_thumbnail.as_deref(),
                ])
            )
        };
        let description = item
            .description
            .as_deref()
            .filter(|text| !text.trim().is_empty())
            .map(|text| format!("<p class=\"about-text\">{}</p>", esc_lines(text)))
            .unwrap_or_default();
        let mut body = format!(
            "<div class=\"entry-page\">{cover}<div class=\"about\"><h1>{}</h1>{}{description}{}{}\
             </div></div>",
            esc(&item.name),
            render_facts(&[copies_of(item)]),
            render_tags(&item.tags),
            render_fields(&item.data, root, &mut assets)
        );
        // Only those that are published as well
        let related: Vec<&Card<'_>> = item
            .related_item_ids
            .iter()
            .filter_map(|id| item_cards.get(id.as_str()))
            .collect();
        if !related.is_empty() {
            let grid = render_item_grid(related, root, false);
            body.push_str(&render_section("Related items", None, &grid));
        }

        let collection = col_map.get(item.collection_id.as_str()).copied();
        let above = ancestors(&col_map, &item.id, collection.map(|c| c.id.as_str()), |c| {
            c.parent_id.as_deref()
        });
        let page = Page {
            title: &item.name,
            root,
            section: Some(Section::Collections),
            is_overview: false,
            above: above
                .iter()
                .map(|c| (entry_path(Section::Collections, &c.id), c.title.as_str()))
                .collect(),
            body,
        };
        write_page(&format!("items/{}/index.html", item.id), &page)?;
    }

    // 4. Wishlists
    for wl in &dataset.wishlists {
        let no_wishes = Vec::new();
        let wishes = wishes_by_wl.get(&wl.id).unwrap_or(&no_wishes);
        let children = child_wishlists.get(&wl.id).map_or(&[][..], Vec::as_slice);
        let cover = render_cover(
            root,
            cover_of(&wl_covers, &wl.id),
            &wl.name,
            Some(&wl.color),
        );
        let facts = [count_of(wishes.len(), "wish", "wishes")];
        let mut body = render_head(&cover, &wl.name, &facts);
        if !children.is_empty() {
            let cards = children.iter().map(|w| &wishlist_cards[w.id.as_str()]);
            let grid = render_round_grid(cards, root);
            body.push_str(&render_section("Sub-wishlists", None, &grid));
        }
        let wishes_html: String = wishes
            .iter()
            .map(|wish| {
                let image = wish_images.get(&wish.id);
                render_wish(wish, image, root, &assets)
            })
            .collect();
        let list = format!("<ul>{wishes_html}</ul>");
        if wishes.is_empty() {
            if children.is_empty() {
                body.push_str(&render_nothing("There are no wishes in this wishlist."));
            }
        } else if children.is_empty() {
            body.push_str(&list);
        } else {
            body.push_str(&render_section("Wishes", None, &list));
        }

        let above = ancestors(&wl_map, &wl.id, wl.parent_id.as_deref(), |w| {
            w.parent_id.as_deref()
        });
        let page = Page {
            title: &wl.name,
            root,
            section: Some(Section::Wishlists),
            is_overview: false,
            above: above
                .iter()
                .map(|w| (entry_path(Section::Wishlists, &w.id), w.name.as_str()))
                .collect(),
            body,
        };
        write_page(&entry_path(Section::Wishlists, &wl.id), &page)?;
    }

    // 5. Albums
    for album in &dataset.albums {
        let no_photos = Vec::new();
        let photos = photos_by_album.get(&album.id).unwrap_or(&no_photos);
        let children = child_albums.get(&album.id).map_or(&[][..], Vec::as_slice);
        let cover = render_cover(
            root,
            cover_of(&album_covers, &album.id),
            &album.title,
            Some(&album.color),
        );
        let facts = [count_of(photos.len(), "photo", "photos")];
        let mut body = render_head(&cover, &album.title, &facts);
        if !children.is_empty() {
            let cards = children.iter().map(|a| &album_cards[a.id.as_str()]);
            let grid = render_round_grid(cards, root);
            body.push_str(&render_section("Sub-albums", None, &grid));
        }
        let photos_html: String = photos
            .iter()
            .map(|photo| {
                let image = photo_images.get(&photo.id);
                render_photo(photo, image, root, &assets)
            })
            .collect();
        let list = format!("<ul class=\"photos\">{photos_html}</ul>");
        if photos.is_empty() {
            if children.is_empty() {
                body.push_str(&render_nothing("There are no photos in this album."));
            }
        } else if children.is_empty() {
            body.push_str(&list);
        } else {
            body.push_str(&render_section("Photos", None, &list));
        }
        body.push_str(&render_photo_comments(photos));

        let above = ancestors(&album_map, &album.id, album.parent_id.as_deref(), |a| {
            a.parent_id.as_deref()
        });
        let page = Page {
            title: &album.title,
            root,
            section: Some(Section::Albums),
            is_overview: false,
            above: above
                .iter()
                .map(|a| (entry_path(Section::Albums, &a.id), a.title.as_str()))
                .collect(),
            body,
        };
        write_page(&entry_path(Section::Albums, &album.id), &page)?;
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

/// Address of the page of a collection, wishlist or album from the root of the site.
fn entry_path(section: Section, id: &str) -> String {
    format!("{}/{id}/index.html", section.folder())
}

fn cover_of<'a>(covers: &'a HashMap<String, Option<String>>, id: &str) -> Option<&'a str> {
    covers.get(id).and_then(Option::as_deref)
}

fn count_in<T>(entries: &HashMap<String, Vec<T>>, id: &str) -> usize {
    entries.get(id).map_or(0, Vec::len)
}

fn copies_of(item: &ExportItem) -> String {
    let copies = usize::try_from(item.quantity).unwrap_or(0);
    count_of(copies, "copy", "copies")
}

/// The published entries above the one with the ID `of`, from the top down to its `parent`.
fn ancestors<'a, T>(
    entries: &HashMap<&str, &'a T>,
    of: &'a str,
    parent: Option<&'a str>,
    parent_of: impl Fn(&'a T) -> Option<&'a str>,
) -> Vec<&'a T> {
    let mut found = Vec::new();
    let mut seen = HashSet::from([of]);
    let mut next = parent;
    while let Some(id) = next.filter(|id| seen.insert(*id)) {
        let Some(entry) = entries.get(id) else { break };
        found.push(*entry);
        next = parent_of(entry);
    }
    found.reverse();
    found
}

type PublishedImage = (Option<String>, Option<String>);

fn render_wish(
    wish: &ExportWish,
    image: Option<&PublishedImage>,
    root: &str,
    assets: &AssetCopier<'_>,
) -> String {
    let (thumb, full) = image.map_or((None, None), |(t, f)| (t.as_deref(), f.as_deref()));
    let cover = render_cover(root, thumb.or(full), &wish.name, None);
    let cover = match full.or(thumb) {
        Some(file) => Enlargeable {
            class: "enlarge",
            root,
            file,
            title: &wish.name,
            about: "",
        }
        .render(&format!(
            "{cover}<span class=\"sr\">Enlarge {}</span>",
            esc(&wish.name)
        )),
        None => cover,
    };
    let price = wish
        .price
        .as_deref()
        .filter(|price| !price.trim().is_empty())
        .map(|price| {
            let currency = wish.currency.as_deref().unwrap_or("");
            esc(format!("{price} {currency}").trim_end())
        });
    let comment = wish
        .comment
        .as_deref()
        .filter(|comment| !comment.trim().is_empty())
        .map(esc_lines);
    let about: Vec<String> = price.into_iter().chain(comment).collect();
    let about = if about.is_empty() {
        String::new()
    } else {
        format!("<p>{}</p>", about.join(" · "))
    };
    let link = wish
        .url
        .as_deref()
        .map(str::trim)
        .filter(|url| is_web_address(url))
        .map(|url| {
            format!(
                "<a href=\"{}\" target=\"_blank\" rel=\"noopener noreferrer\">{}</a>",
                esc(url),
                esc(host_of(url))
            )
        })
        .unwrap_or_default();
    let note = if thumb.or(full).is_some() {
        String::new()
    } else {
        assets.skipped_note(&[wish.image.as_deref(), wish.image_small_thumbnail.as_deref()])
    };
    format!(
        "<li class=\"wish\" id=\"wish-{}\">{cover}<div><p class=\"wish-name\">{}</p>{about}{link}{note}</div></li>",
        wish.id,
        esc(&wish.name)
    )
}

fn render_photo(
    photo: &ExportPhoto,
    image: Option<&PublishedImage>,
    root: &str,
    assets: &AssetCopier<'_>,
) -> String {
    let (thumb, full) = image.map_or((None, None), |(t, f)| (t.as_deref(), f.as_deref()));
    let place = photo.place.as_deref().filter(|p| !p.trim().is_empty());
    let place_and_date: Vec<String> = place
        .map(str::to_string)
        .into_iter()
        .chain(photo.taken_at.map(|t| t.format("%Y-%m-%d").to_string()))
        .collect();
    let place_and_date = place_and_date.join(" · ");
    let small = if place_and_date.is_empty() {
        String::new()
    } else {
        format!("<small>{}</small>", esc(&place_and_date))
    };
    let title = esc(&photo.title);
    let id = &photo.id;
    let Some(file) = full.or(thumb) else {
        let note = assets.skipped_note(&[
            photo.image.as_deref(),
            photo.image_small_thumbnail.as_deref(),
        ]);
        return format!(
            "<li class=\"missing\" id=\"photo-{id}\"><div class=\"open\">{}\
             <div class=\"name\"><b>{title}</b>{small}{note}</div></div></li>",
            render_cover(root, None, &photo.title, None)
        );
    };
    let shown = thumb.unwrap_or(file);
    let style = photo_shape(&assets.out_dir.join(shown))
        .map(|shape| format!(" style=\"--shape:{shape:.2}\""))
        .unwrap_or_default();
    let about: Vec<&str> = [Some(place_and_date.as_str()), comment_of(photo)]
        .into_iter()
        .flatten()
        .filter(|text| !text.is_empty())
        .collect();
    let picture = Enlargeable {
        class: "open",
        root,
        file,
        title: &photo.title,
        about: &about.join("\n"),
    };
    let link = picture.render(&format!(
        "<img src=\"{root}{}\" alt=\"\" loading=\"lazy\">\
         <span class=\"name\"><b>{title}</b>{small}</span>",
        esc(shown)
    ));
    format!("<li id=\"photo-{id}\"{style}>{link}</li>")
}

fn comment_of(photo: &ExportPhoto) -> Option<&str> {
    photo.comment.as_deref().filter(|c| !c.trim().is_empty())
}

/// The comments of all photos as text. The script hides it, as it shows them with the enlarged
/// photos.
fn render_photo_comments(photos: &[&ExportPhoto]) -> String {
    let comments: String = photos
        .iter()
        .filter_map(|photo| {
            Some(format!(
                "<div><dt><a href=\"#photo-{}\">{}</a></dt><dd>{}</dd></div>",
                photo.id,
                esc(&photo.title),
                esc_lines(comment_of(photo)?)
            ))
        })
        .collect();
    if comments.is_empty() {
        return String::new();
    }
    format!(
        "<section data-without-js><div class=\"sh\"><h2>Comments</h2></div>\
         <dl class=\"fields\">{comments}</dl></section>"
    )
}

/// Width divided by height of a published image, as a browser shows it. Within limits, so that
/// panoramas do not fill a page.
fn photo_shape(path: &Path) -> Option<f64> {
    let (width, height) = image::ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()?;
    let is_turned = fs::read(path).is_ok_and(|bytes| read_exif_orientation(&bytes) >= 5);
    let (width, height) = if is_turned {
        (height, width)
    } else {
        (width, height)
    };
    (width > 0 && height > 0).then(|| (f64::from(width) / f64::from(height)).clamp(0.5, 3.0))
}

fn write_file_counted(
    path: PathBuf,
    content: impl AsRef<[u8]>,
    count: &mut usize,
) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create parent dir: {e}"))?;
    }
    fs::write(&path, content).map_err(|e| format!("Failed to write {}: {e}", path.display()))?;
    *count += 1;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::github_pages::image_metadata::test_images;
    use crate::services::github_pages::site_pages::render_list;
    use crate::services::github_pages::test_videos;
    use crate::services::upload::{save_image_with_small_thumbnail, save_raw_file};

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
    fn photos_keep_their_shape() {
        let dir = tempfile::tempdir().unwrap();
        let shape = |name: &str, content: Vec<u8>| {
            let path = dir.path().join(name);
            fs::write(&path, content).unwrap();
            photo_shape(&path)
        };
        let png = |width, height| {
            let mut content = io::Cursor::new(Vec::new());
            image::DynamicImage::new_rgb8(width, height)
                .write_to(&mut content, image::ImageFormat::Png)
                .unwrap();
            content.into_inner()
        };
        assert_eq!(shape("wide.png", png(30, 20)), Some(1.5));
        assert_eq!(shape("panorama.png", png(100, 10)), Some(3.0));
        assert_eq!(shape("tower.png", png(10, 100)), Some(0.5));
        assert_eq!(shape("text.png", b"text".to_vec()), None);
        assert_eq!(photo_shape(&dir.path().join("missing.png")), None);
        // A browser turns this one by the orientation in its metadata
        let upright = shape("upright.jpg", test_images::jpeg(1)).unwrap();
        let turned = shape("turned.jpg", test_images::jpeg(6)).unwrap();
        assert!(upright != 1.0 && (upright * turned - 1.0).abs() < 0.01);
    }

    #[test]
    fn texts_of_users_are_escaped_everywhere() {
        const EVIL: &str = "<b x=\"'&";
        let evil = || Some(EVIL.to_string());
        let uploads = tempfile::tempdir().unwrap();
        let mut dataset = dataset_with_files();
        dataset.tag_labels = vec![EVIL.to_string()];
        for c in &mut dataset.collections {
            c.title = EVIL.to_string();
            c.color = EVIL.to_string();
        }
        for item in &mut dataset.items {
            item.name = EVIL.to_string();
            item.description = evil();
            for tag in &mut item.tags {
                tag.label = EVIL.to_string();
                tag.color = evil();
            }
            for datum in &mut item.data {
                datum.label = evil();
                datum.value = evil();
                datum.currency = evil();
            }
        }
        for w in &mut dataset.wishlists {
            w.name = EVIL.to_string();
            w.color = EVIL.to_string();
        }
        for wish in &mut dataset.wishes {
            wish.name = EVIL.to_string();
            wish.price = evil();
            wish.currency = evil();
            wish.comment = evil();
            wish.url = Some(format!("https://{EVIL}/{EVIL}"));
        }
        for a in &mut dataset.albums {
            a.title = EVIL.to_string();
            a.color = EVIL.to_string();
        }
        for photo in &mut dataset.photos {
            photo.title = EVIL.to_string();
            photo.comment = evil();
            photo.place = evil();
        }
        for interactive_js in [true, false] {
            let out = tempfile::tempdir().unwrap();
            let options = SiteBuildOptions {
                site_title: EVIL.to_string(),
                username: "alice".to_string(),
                custom_domain: None,
                image_mode: ImageMode::Full,
                interactive_js,
                max_file_size: MIB,
                skipped_non_public: 0,
                generated_at: Utc::now(),
            };
            build_static_site(&dataset, uploads.path(), out.path(), &options).unwrap();
            let pages: Vec<_> = list_files(out.path())
                .unwrap()
                .into_iter()
                .filter(|file| file.ends_with(".html"))
                .collect();
            assert_eq!(pages.len(), 8);
            for page in pages {
                let html = fs::read_to_string(out.path().join(&page)).unwrap();
                assert!(html.contains("&lt;b x=&quot;&#39;&amp;"), "{page}");
                assert!(!html.contains("<b x") && !html.contains("x=\"'"), "{page}");
            }
        }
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
