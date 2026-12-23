//! The file that an image field uploads when the form is saved.

use std::rc::Rc;

use base64::prelude::{Engine, BASE64_STANDARD};

/// An image that the server downloaded while scraping.
#[derive(Debug, Clone, PartialEq)]
pub struct ScrapedImage<F> {
    pub file: F,
    /// The image as a `data:` URL.
    pub preview: Rc<str>,
}

/// A file chosen by the user wins over a scraped image, whichever came first.
#[derive(Debug, Clone, PartialEq)]
pub struct UploadChoice<F> {
    chosen: Option<F>,
    scraped: Option<ScrapedImage<F>>,
}

impl<F> Default for UploadChoice<F> {
    fn default() -> Self {
        Self {
            chosen: None,
            scraped: None,
        }
    }
}

impl<F> UploadChoice<F> {
    /// The file to upload.
    pub fn file(&self) -> Option<&F> {
        self.chosen
            .as_ref()
            .or(self.scraped.as_ref().map(|image| &image.file))
    }

    /// The scraped image, if it is the one to upload.
    pub fn preview(&self) -> Option<&Rc<str>> {
        self.scraped
            .as_ref()
            .filter(|_| self.chosen.is_none())
            .map(|image| &image.preview)
    }

    /// Records the file that the user chose, `None` if the user cleared the file input.
    pub fn choose(&mut self, file: Option<F>) {
        self.chosen = file;
    }

    /// Offers a scraped image, or removes it with `None`.
    pub fn set_scraped(&mut self, image: Option<ScrapedImage<F>>) {
        self.scraped = image;
    }
}

impl<F: PartialEq> UploadChoice<F> {
    /// Forgets an uploaded file, unless the user chose another one in the meantime.
    pub fn mark_uploaded(&mut self, file: &F) {
        if self.file() == Some(file) {
            *self = Self::default();
        }
    }
}

/// Name, type and content of a file from the `data:` URL of a scraped image.
pub fn read_data_url(data_url: &str) -> Option<(&'static str, &str, Vec<u8>)> {
    let (mime_type, data) = data_url.strip_prefix("data:")?.split_once(";base64,")?;
    let name = match mime_type {
        "image/png" => "scraped.png",
        "image/jpeg" => "scraped.jpg",
        "image/webp" => "scraped.webp",
        "image/avif" => "scraped.avif",
        _ => return None,
    };
    Some((name, mime_type, BASE64_STANDARD.decode(data).ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scraped(file: &'static str) -> Option<ScrapedImage<&'static str>> {
        Some(ScrapedImage {
            file,
            preview: file.into(),
        })
    }

    #[test]
    fn a_file_chosen_by_the_user_wins() {
        let mut choice = UploadChoice::default();
        assert_eq!(choice.file(), None);

        choice.set_scraped(scraped("scraped"));
        assert_eq!(choice.file(), Some(&"scraped"));
        assert_eq!(choice.preview().map(|p| &**p), Some("scraped"));

        choice.choose(Some("chosen"));
        assert_eq!(choice.file(), Some(&"chosen"));
        assert_eq!(choice.preview(), None);

        choice.set_scraped(scraped("later"));
        assert_eq!(choice.file(), Some(&"chosen"));

        choice.choose(None);
        assert_eq!(choice.file(), Some(&"later"));
        choice.set_scraped(None);
        assert_eq!(choice.file(), None);
    }

    #[test]
    fn an_uploaded_file_is_not_uploaded_again() {
        let mut choice = UploadChoice::default();
        choice.set_scraped(scraped("scraped"));
        choice.choose(Some("chosen"));
        choice.mark_uploaded(&"chosen");
        assert_eq!(choice, UploadChoice::default());

        choice.set_scraped(scraped("scraped"));
        choice.choose(Some("chosen during the upload"));
        choice.mark_uploaded(&"scraped");
        assert_eq!(choice.file(), Some(&"chosen during the upload"));
    }

    #[test]
    fn data_urls_of_images_are_read() {
        assert_eq!(
            read_data_url("data:image/jpeg;base64,AAH/"),
            Some(("scraped.jpg", "image/jpeg", vec![0, 1, 255]))
        );
        for other in [
            "https://a.b/c.png",
            "data:text/html;base64,AAH/",
            "data:image/svg+xml;base64,AAH/",
            "data:image/png,AAH/",
            "data:image/png;base64,?",
        ] {
            assert_eq!(read_data_url(other), None, "{other}");
        }
    }
}
