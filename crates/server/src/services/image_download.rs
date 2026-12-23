//! Downloads images from addresses that users type in.

use std::time::Duration;

use crate::services::import_archive::validate_image_bytes;
use crate::services::ssrf::{ssrf_safe_get, AllowedLocalServers, DownloadLimits, FetchError};

pub const IMAGE_DOWNLOAD_LIMITS: DownloadLimits = DownloadLimits {
    max_bytes: 10 * 1024 * 1024,
    timeout: Duration::from_secs(15),
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadedImage {
    pub bytes: Vec<u8>,
    /// Detected from the content, not taken from the server's answer.
    pub mime_type: &'static str,
}

/// Why there is no image. The messages never contain the address, because it can hold tokens.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ImageDownloadError {
    #[error(transparent)]
    Fetch(#[from] FetchError),
    #[error("the server answered with status {0}")]
    Status(u16),
    #[error("the file is not a supported image")]
    NotAnImage,
    #[error("the image has too many pixels")]
    TooManyPixels,
}

/// Downloads an image from an `http`, `https` or `//` address (`//` means `https`). PNG, JPEG,
/// WebP and AVIF are accepted as far as this build can read them.
pub async fn download_image(
    raw_url: &str,
    limits: DownloadLimits,
    allowed_local: &AllowedLocalServers,
) -> Result<DownloadedImage, ImageDownloadError> {
    let raw_url = raw_url.trim();
    let url = if raw_url.starts_with("//") {
        format!("https:{raw_url}")
    } else {
        raw_url.to_string()
    };

    let resource = ssrf_safe_get(&url, &[], limits, allowed_local).await?;
    if !(200..300).contains(&resource.status) {
        return Err(ImageDownloadError::Status(resource.status));
    }

    let mime_type = validate_image_bytes(&resource.body).map_err(|code| match code {
        "error.import.image_too_large" => ImageDownloadError::TooManyPixels,
        _ => ImageDownloadError::NotAnImage,
    })?;
    Ok(DownloadedImage {
        bytes: resource.body,
        mime_type,
    })
}

#[cfg(test)]
mod tests {
    use axum::http::header::CONTENT_TYPE;
    use axum::http::StatusCode;
    use axum::response::Redirect;
    use axum::{routing, Router};

    use super::*;
    use crate::services::test_support::{png, serve};

    async fn get(
        server: &str,
        path: &str,
        limits: DownloadLimits,
    ) -> Result<DownloadedImage, ImageDownloadError> {
        let allowed = AllowedLocalServers::parse(server);
        download_image(&format!("http://{server}{path}"), limits, &allowed).await
    }

    #[test]
    fn limits_are_10_mib_and_15_seconds() {
        assert_eq!(IMAGE_DOWNLOAD_LIMITS.max_bytes, 10_485_760);
        assert_eq!(IMAGE_DOWNLOAD_LIMITS.timeout, Duration::from_secs(15));
    }

    #[tokio::test]
    async fn the_type_comes_from_the_content() {
        let router = Router::new()
            .route(
                "/image-as-text",
                routing::get(|| async { ([(CONTENT_TYPE, "text/plain")], png(4, 4)) }),
            )
            .route(
                "/text-as-image",
                routing::get(|| async { ([(CONTENT_TYPE, "image/png")], "<html></html>") }),
            )
            .route(
                "/svg",
                routing::get(|| async { ([(CONTENT_TYPE, "image/svg+xml")], "<svg/>") }),
            )
            .route("/empty", routing::get(|| async {}))
            .route("/wide", routing::get(|| async { png(8001, 1) }))
            .route(
                "/missing",
                routing::get(|| async { (StatusCode::NOT_FOUND, png(4, 4)) }),
            );
        let server = serve(router).await;

        assert_eq!(
            get(&server, "/image-as-text", IMAGE_DOWNLOAD_LIMITS).await,
            Ok(DownloadedImage {
                bytes: png(4, 4),
                mime_type: "image/png"
            })
        );
        for (path, error) in [
            ("/text-as-image", ImageDownloadError::NotAnImage),
            ("/svg", ImageDownloadError::NotAnImage),
            ("/empty", ImageDownloadError::NotAnImage),
            ("/wide", ImageDownloadError::TooManyPixels),
            ("/missing", ImageDownloadError::Status(404)),
        ] {
            assert_eq!(
                get(&server, path, IMAGE_DOWNLOAD_LIMITS).await,
                Err(error),
                "{path}"
            );
        }
    }

    #[tokio::test]
    async fn size_and_time_limits_apply() {
        let router = Router::new()
            .route("/image", routing::get(|| async { png(4, 4) }))
            .route(
                "/large",
                routing::get(|| async { vec![0u8; IMAGE_DOWNLOAD_LIMITS.max_bytes + 1] }),
            )
            .route(
                "/silent",
                routing::get(|| async { std::future::pending::<()>().await }),
            );
        let server = serve(router).await;

        assert_eq!(
            get(&server, "/large", IMAGE_DOWNLOAD_LIMITS).await,
            Err(FetchError::TooLarge.into())
        );
        let size = png(4, 4).len();
        for (max_bytes, accepted) in [(size, true), (size - 1, false)] {
            let limits = DownloadLimits {
                max_bytes,
                ..IMAGE_DOWNLOAD_LIMITS
            };
            assert_eq!(get(&server, "/image", limits).await.is_ok(), accepted);
        }
        let short = DownloadLimits {
            timeout: Duration::from_millis(200),
            ..IMAGE_DOWNLOAD_LIMITS
        };
        assert_eq!(
            get(&server, "/silent", short).await,
            Err(FetchError::TimedOut.into())
        );
    }

    #[tokio::test]
    async fn local_servers_are_rejected_directly_and_after_a_redirect() {
        let other = serve(Router::new().route("/", routing::get(|| async { png(4, 4) }))).await;
        let target = format!("http://{other}/");
        let router = Router::new().route(
            "/redirect",
            routing::get(|| async move { Redirect::temporary(&target) }),
        );
        let server = serve(router).await;

        let blocked = Err(FetchError::AddressNotAllowed.into());
        assert_eq!(
            get(&server, "/redirect", IMAGE_DOWNLOAD_LIMITS).await,
            blocked
        );
        assert_eq!(
            download_image(
                &format!("http://{other}/"),
                IMAGE_DOWNLOAD_LIMITS,
                &AllowedLocalServers::default()
            )
            .await,
            blocked
        );
        assert!(get(&other, "/", IMAGE_DOWNLOAD_LIMITS).await.is_ok());
    }

    #[tokio::test]
    async fn addresses_without_a_scheme_use_https() {
        let none = AllowedLocalServers::default();
        // Refused because of its address, so the scheme was accepted
        assert_eq!(
            download_image("//127.0.0.1/a.png", IMAGE_DOWNLOAD_LIMITS, &none).await,
            Err(FetchError::AddressNotAllowed.into())
        );
        assert_eq!(
            download_image("ftp://127.0.0.1/a.png", IMAGE_DOWNLOAD_LIMITS, &none).await,
            Err(FetchError::UnsupportedScheme.into())
        );
    }
}
