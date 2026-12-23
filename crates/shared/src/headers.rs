/// Sent by the web app with every request, so that the server recognises its own app behind any
/// proxy. Other websites cannot send it, because the server does not allow it with CORS.
pub const WEB_APP_HEADER: &str = "x-koillection-web-app";
