use koillection_shared::GITHUB_PAGES_MAX_FILE_SIZE_MIB_LIMIT;
use web_sys::{HtmlInputElement, HtmlSelectElement};
use yew::prelude::*;

use super::state::PageState;

/// How the site looks.
pub fn view_site_options(state: &PageState) -> Html {
    let PageState {
        site_title,
        custom_domain,
        image_mode,
        interactive_js,
        max_file_size,
        ..
    } = state.clone();

    html! {
        <section class="card" style="margin-bottom: 1.5rem;">
            <h2>{"Static Site Output Options"}</h2>

            <div style="display:grid;grid-template-columns:repeat(auto-fit, minmax(240px, 1fr));gap:1rem;margin-top:1rem;">
                <div class="form-group">
                    <label for="gh-site-title">{"Site Title (optional)"}</label>
                    <input
                        id="gh-site-title"
                        type="text"
                        class="form-control"
                        placeholder="Defaults to '<username>'s Collection'"
                        value={(*site_title).clone()}
                        oninput={
                            let site_title = site_title.clone();
                            Callback::from(move |ev: InputEvent| {
                                let input: HtmlInputElement = ev.target_unchecked_into();
                                site_title.set(input.value());
                            })
                        }
                    />
                </div>

                <div class="form-group">
                    <label for="gh-custom-domain">{"Custom Domain / CNAME (optional)"}</label>
                    <input
                        id="gh-custom-domain"
                        type="text"
                        class="form-control"
                        placeholder="e.g. collection.example.com"
                        value={(*custom_domain).clone()}
                        oninput={
                            let custom_domain = custom_domain.clone();
                            Callback::from(move |ev: InputEvent| {
                                let input: HtmlInputElement = ev.target_unchecked_into();
                                custom_domain.set(input.value());
                            })
                        }
                    />
                </div>

                <div class="form-group">
                    <label for="gh-image-mode">{"Image Handling"}</label>
                    <select
                        id="gh-image-mode"
                        class="form-control"
                        value={(*image_mode).clone()}
                        onchange={
                            let image_mode = image_mode.clone();
                            Callback::from(move |ev: Event| {
                                let sel: HtmlSelectElement = ev.target_unchecked_into();
                                image_mode.set(sel.value());
                            })
                        }
                    >
                        <option value="full" selected={*image_mode == "full"}>
                            {"Thumbnails + Full Images"}
                        </option>
                        <option value="thumbnails_only" selected={*image_mode == "thumbnails_only"}>
                            {"Thumbnails Only (smaller repository)"}
                        </option>
                    </select>
                    <small class="text-muted" data-testid="gh-metadata-note">
                        {"Metadata such as the GPS position and the camera model is removed from published images and videos. Those from which it cannot be removed are left out and listed in the export status. Other attachments, such as PDF, Office and audio files, are published unchanged. Files from earlier exports stay in the git history of the repository, with their metadata."}
                    </small>
                </div>

                <div class="form-group">
                    <label for="gh-max-file-size">{"Maximum File Size (MiB)"}</label>
                    <input
                        id="gh-max-file-size"
                        type="number"
                        min="1"
                        max={GITHUB_PAGES_MAX_FILE_SIZE_MIB_LIMIT.to_string()}
                        required=true
                        class="form-control"
                        value={(*max_file_size).clone()}
                        oninput={
                            let max_file_size = max_file_size.clone();
                            Callback::from(move |ev: InputEvent| {
                                let input: HtmlInputElement = ev.target_unchecked_into();
                                max_file_size.set(input.value());
                            })
                        }
                    />
                    <small class="text-muted" data-testid="gh-max-file-size-note">
                        {"Larger images, videos and other files are left out and listed in the export status. GitHub refuses files over 100 MiB. Other git servers may allow more."}
                    </small>
                </div>

                <div class="form-group">
                    <label for="gh-interactivity">{"Site Interactivity"}</label>
                    <select
                        id="gh-interactivity"
                        class="form-control"
                        value={if *interactive_js { "js" } else { "nojs" }}
                        onchange={
                            let interactive_js = interactive_js.clone();
                            Callback::from(move |ev: Event| {
                                let sel: HtmlSelectElement = ev.target_unchecked_into();
                                interactive_js.set(sel.value() == "js");
                            })
                        }
                    >
                        <option value="js" selected={*interactive_js}>
                            {"HTML/CSS + Lightweight JS (search, tag filters, lightbox)"}
                        </option>
                        <option value="nojs" selected={!*interactive_js}>
                            {"Pure HTML/CSS (zero JavaScript)"}
                        </option>
                    </select>
                </div>
            </div>
        </section>
    }
}
