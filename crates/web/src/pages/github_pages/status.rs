use koillection_shared::GITHUB_PAGES_MAX_SITE_SIZE;
use yew::prelude::*;

use super::actions::Actions;
use super::state::PageState;
use crate::formats::Formats;
use crate::logic::format::format_bytes;
use crate::logic::github_pages_labels::status_label;

/// How the last export ended.
pub fn view_status(state: &PageState, actions: &Actions, formats: &Formats) -> Html {
    let PageState { config, .. } = state.clone();
    let Actions {
        on_refresh_status, ..
    } = actions.clone();

    html! {
        <>
            if let Some(ref cfg) = *config {
                <section class="card" data-testid="gh-status-card">
                    <div style="display:flex;justify-content:space-between;align-items:center;">
                        <h2>{"Export Status"}</h2>
                        <button type="button" class="btn btn-secondary btn-sm" onclick={on_refresh_status}>
                            {"Refresh"}
                        </button>
                    </div>
                    <dl style="margin-top: 0.75rem; display:grid; grid-template-columns: 160px 1fr; gap: 0.4rem 1rem;">
                        <dt class="text-muted">{"Status"}</dt>
                        <dd>
                            <strong>{ status_label(cfg.last_export_status.as_deref()) }</strong>
                        </dd>
                        <dt class="text-muted">{"Last Export"}</dt>
                        <dd>{ formats.timestamp(cfg.last_export_at.as_deref().unwrap_or("—")) }</dd>
                        <dt class="text-muted">{"Commit SHA"}</dt>
                        <dd style="font-family:monospace;">
                            { cfg.last_export_commit.as_deref().unwrap_or("—") }
                        </dd>
                        if let Some(ref stats) = cfg.last_export_stats {
                            <dt class="text-muted">{"Exported Content"}</dt>
                            <dd>
                                { format!(
                                    "{} collections, {} items, {} wishlists, {} wishes, {} albums, {} photos ({} files written, {} non-public skipped)",
                                    stats.collections, stats.items, stats.wishlists, stats.wishes,
                                    stats.albums, stats.photos, stats.files_written, stats.skipped_non_public
                                ) }
                            </dd>
                            if let Some(size) = stats.site_size {
                                <dt class="text-muted">{"Site Size"}</dt>
                                <dd data-testid="gh-site-size">
                                    { format_bytes(size) }
                                    if size > GITHUB_PAGES_MAX_SITE_SIZE {
                                        <div style="color:var(--danger);" data-testid="gh-site-size-warning">
                                            {"GitHub Pages does not publish sites over 1 GB (954 MiB), so the site may be missing or outdated there although the export succeeded. Other servers may allow more. To make the site smaller, lower the maximum file size, publish thumbnails only or select less content."}
                                        </div>
                                    }
                                </dd>
                            }
                            if !stats.skipped_files.is_empty() {
                                <dt class="text-muted">{"Skipped Files"}</dt>
                                <dd data-testid="gh-skipped-files">
                                    {"These files were not published:"}
                                    <ul style="margin: 0.25rem 0 0; padding-left: 1.2rem; max-height: 260px; overflow-y: auto; overflow-wrap: anywhere;">
                                        { for stats.skipped_files.iter().map(|file| html! {
                                            <li>{ format!("{}: {}", file.name, file.reason) }</li>
                                        }) }
                                    </ul>
                                </dd>
                            }
                        }
                        if let Some(ref err) = cfg.last_export_error {
                            <dt class="text-muted">{"Last Error"}</dt>
                            <dd style="color:var(--danger);white-space:pre-wrap;">{ err }</dd>
                        }
                    </dl>
                </section>
            }
        </>
    }
}
