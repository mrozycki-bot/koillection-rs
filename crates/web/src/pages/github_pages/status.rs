use koillection_shared::{
    GitHubPagesConfigDto, GitHubPagesExportStatsDto, GITHUB_PAGES_MAX_SITE_SIZE,
};
use yew::prelude::*;

use crate::components::button::{Button, ButtonKind};
use crate::components::icon::Icon;
use crate::components::marks::{view_status, StatusKind};
use crate::components::states::{Message, MessageKind};
use crate::formats::Formats;
use crate::logic::format::format_bytes;
use crate::logic::github_pages_labels::{error_text, files_text, short_commit, ExportState};

#[derive(Properties, PartialEq)]
pub struct ExportStatusProps {
    pub config: GitHubPagesConfigDto,
    pub formats: Formats,
    /// The export starts or runs.
    pub exporting: bool,
    /// The form has changes that an export does not know yet.
    pub unsaved: bool,
    pub on_export: Callback<bool>,
    pub on_refresh: Callback<()>,
}

/// How the last export ended, and what it published.
#[function_component(ExportStatus)]
pub fn export_status(props: &ExportStatusProps) -> Html {
    let ExportStatusProps {
        config, formats, ..
    } = props;
    let state = ExportState::of(config, props.exporting);
    let commit = config.last_export_commit.as_deref().map(short_commit);
    let stats = config.last_export_stats.as_ref();
    html! {
        <section class="box export-status" data-testid="gh-status-card">
            <div class="head-row">
                <div role="status">
                    <p class="big">{ view_status(status_kind(state), state.label()) }</p>
                    if state == ExportState::Running {
                        <div class="waiting-bar" aria-hidden="true"><i /></div>
                        <p>{"You can leave this page. The result appears here."}</p>
                    } else {
                        if let Some(ref time) = config.last_export_at {
                            <p>{ formats.timestamp(time) }</p>
                        }
                        if state.published() {
                            if let Some(commit) = commit {
                                <p>{"Commit "}<code>{ commit }</code></p>
                            }
                        }
                    }
                    if state == ExportState::Never {
                        <p>{"Fill in the form and save it, then export for the first time."}</p>
                    }
                </div>
                <div class="act">
                    <Button
                        kind={ButtonKind::Main}
                        icon={Icon::Branch}
                        busy={props.exporting}
                        disabled={!config.git_available || config.repo_url.is_empty()}
                        onclick={props.on_export.reform(|_: MouseEvent| false)}
                        test_id="gh-export-now-btn"
                    >
                        { if props.exporting { "Exporting..." } else { "Export now" } }
                    </Button>
                    <Button
                        icon={Icon::Reload}
                        icon_only=true
                        onclick={props.on_refresh.reform(|_: MouseEvent| ())}
                    >
                        {"Refresh"}
                    </Button>
                </div>
            </div>
            if props.unsaved {
                <p>{"The form below has changes that are not saved. An export does not contain them."}</p>
            }
            if state != ExportState::Running {
                if let Some(ref error) = config.last_export_error {
                    <p class="export-error">{ error_text(error) }</p>
                    if let Some(commit) = commit {
                        <p>{"The last website that was published is commit "}<code>{ commit }</code>{"."}</p>
                    }
                }
            }
            if let Some(stats) = stats {
                { view_stats(stats) }
            }
        </section>
    }
}

fn status_kind(state: ExportState) -> StatusKind {
    match state {
        ExportState::UpToDate | ExportState::Exported => StatusKind::Ok,
        ExportState::Failed => StatusKind::Bad,
        ExportState::Never
        | ExportState::Running
        | ExportState::NeedsConfirmation
        | ExportState::NeedsHostKey => StatusKind::Waiting,
    }
}

fn view_stats(stats: &GitHubPagesExportStatsDto) -> Html {
    let counts = [
        (stats.collections, "collection", "collections", true),
        (stats.items, "item", "items", true),
        (stats.wishlists, "wishlist", "wishlists", false),
        (stats.wishes, "wish", "wishes", false),
        (stats.albums, "album", "albums", false),
        (stats.photos, "photo", "photos", false),
    ];
    html! {
        <>
            <div class="kpi">
                { for counts.into_iter().filter(|(count, _, _, always)| *always || *count > 0).map(
                    |(count, one, many, _)| html! {
                        <div>
                            <b>{ count }</b>
                            <span>{ if count == 1 { one } else { many } }</span>
                        </div>
                    }
                ) }
                if let Some(size) = stats.site_size {
                    <div><b data-testid="gh-site-size">{ format_bytes(size) }</b><span>{"website"}</span></div>
                }
            </div>
            <p>{ files_text(stats) }</p>
            if stats.site_size.is_some_and(|size| size > GITHUB_PAGES_MAX_SITE_SIZE) {
                <Message
                    kind={MessageKind::Warning}
                    title="The website may be too large"
                    test_id="gh-site-size-warning"
                >
                    <p>{"GitHub Pages does not publish sites over 1 GB (954 MiB), so the site may be missing or outdated there although the export succeeded. Other servers may allow more. To make the site smaller, leave out more large files, publish thumbnails only or select less."}</p>
                </Message>
            }
            if !stats.skipped_files.is_empty() {
                <details open=true class="left-out">
                    <summary>
                        { match stats.skipped_files.len() {
                            1 => "1 file left out".to_string(),
                            count => format!("{count} files left out"),
                        } }
                    </summary>
                    <ul class="long-list" tabindex="0" aria-label="Files left out" data-testid="gh-skipped-files">
                        { for stats.skipped_files.iter().map(|file| html! {
                            <li>{ format!("{}: {}", file.name, file.reason) }</li>
                        }) }
                    </ul>
                </details>
            }
        </>
    }
}
