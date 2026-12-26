use koillection_shared::GITHUB_PAGES_MAX_FILE_SIZE_MIB_LIMIT;
use yew::prelude::*;

use crate::components::field::{Checkbox, SelectField, TextField};
use crate::components::form_state::Edited;
use crate::logic::git_export_form::ExportForm;

use super::set;

/// How the website looks, and when it is exported.
pub fn view_site_options(form: &Edited<ExportForm>) -> Html {
    let images = [
        ("full", "Thumbnails and full size"),
        ("thumbnails_only", "Thumbnails only, for a smaller website"),
    ];
    html! {
        <>
            <section>
                <h2>{"Website"}</h2>
                <div class="g2">
                    <TextField
                        id="gh-site-title"
                        label="Title"
                        optional=true
                        help="Leave empty for your name with \"'s Collection\"."
                        value={form.title.clone()}
                        oninput={set(form, |form, text| form.title = text)}
                    />
                    <TextField
                        id="gh-custom-domain"
                        label="Your own domain"
                        optional=true
                        placeholder="collection.example.com"
                        help="Leave empty to use the address of the host."
                        value={form.domain.clone()}
                        oninput={set(form, |form, text| form.domain = text)}
                    />
                    <SelectField
                        id="gh-image-mode"
                        label="Images"
                        value={form.image_mode.clone()}
                        onchange={set(form, |form, mode| form.image_mode = mode)}
                    >
                        { for images.into_iter().map(|(value, label)| html! {
                            <option {value} selected={form.image_mode == value}>{ label }</option>
                        }) }
                    </SelectField>
                    <TextField
                        id="gh-max-file-size"
                        kind="number"
                        label="Leave out files larger than, in MiB"
                        required=true
                        min="1"
                        max={GITHUB_PAGES_MAX_FILE_SIZE_MIB_LIMIT.to_string()}
                        value={form.max_file_size.clone()}
                        oninput={set(form, |form, text| form.max_file_size = text)}
                    />
                </div>
                <p class="help" data-testid="gh-max-file-size-note">
                    {"Files that are left out are listed at the top of this page. GitHub refuses files over 100 MiB. Other git servers may allow more."}
                </p>
                <p class="help" data-testid="gh-metadata-note">
                    {"Metadata such as the GPS position and the camera model is removed from published images and videos. Those from which it cannot be removed are left out and listed at the top. Other attachments, such as PDF, Office and audio files, are published unchanged. Files from earlier exports stay in the git history of the repository, with their metadata."}
                </p>
                <Checkbox
                    label="Search, tag filters and enlarged images"
                    help="They need JavaScript. Without them the website is plain pages and links."
                    checked={form.interactive}
                    onchange={set(form, |form, on| form.interactive = on)}
                />
            </section>
            <section>
                <h2>{"Automatic export"}</h2>
                <Checkbox
                    label="Export after every change"
                    help="Changes to your collections, items, wishlists and albums update the website by themselves."
                    checked={form.automatic}
                    onchange={set(form, |form, on| form.automatic = on)}
                    test_id="gh-pages-enabled"
                />
                <TextField
                    id="gh-debounce"
                    kind="number"
                    label="Wait after the last change, in seconds"
                    required=true
                    min="5"
                    max="3600"
                    value={form.delay.clone()}
                    oninput={set(form, |form, text| form.delay = text)}
                />
            </section>
        </>
    }
}
