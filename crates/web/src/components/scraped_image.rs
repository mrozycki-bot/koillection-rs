//! Images that the server downloaded while scraping.

use js_sys::{Array, Uint8Array};
use web_sys::{File, FilePropertyBag};
use yew::prelude::*;

use crate::components::form_state::Edited;
use crate::logic::upload_choice::{self, read_data_url};

pub type ScrapedImage = upload_choice::ScrapedImage<File>;
pub type UploadChoice = upload_choice::UploadChoice<File>;

/// Turns the `data:` URL from the server into a file that can be uploaded.
pub fn scraped_image(data_url: &str) -> Option<ScrapedImage> {
    let (name, mime_type, bytes) = read_data_url(data_url)?;
    let parts = Array::of1(&Uint8Array::from(bytes.as_slice()));
    let options = FilePropertyBag::new();
    options.set_type(mime_type);
    let file = File::new_with_u8_array_sequence_and_options(&parts, name, &options).ok()?;
    Some(ScrapedImage {
        file,
        preview: data_url.into(),
    })
}

/// Offers the scraped main image to a form. Without one, the form keeps what it has.
pub fn apply_scraped_image(data_url: Option<&str>, image: &Edited<UploadChoice>) {
    if let Some(scraped) = data_url.and_then(scraped_image) {
        image.edit(move |image| image.set_scraped(Some(scraped)));
    }
}

/// Shows the scraped image that saving will upload.
pub fn view_scraped_image(choice: &UploadChoice, test_id: &str, on_discard: Callback<()>) -> Html {
    let Some(preview) = choice.preview() else {
        return Html::default();
    };
    html! {
        <div data-testid={test_id.to_string()}>
            <img src={AttrValue::from(preview.clone())} alt="Scraped" style="max-width: 160px; border-radius: 6px; display: block; margin: 0.5rem 0;" />
            <small class="text-muted">{"This scraped image is uploaded when you save."}</small>
            <button
                type="button"
                class="btn btn-secondary btn-sm"
                data-testid={format!("{test_id}-discard")}
                onclick={on_discard.reform(|_: MouseEvent| ())}
            >
                {"Do Not Use"}
            </button>
        </div>
    }
}
