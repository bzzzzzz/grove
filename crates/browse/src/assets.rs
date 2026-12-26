//! The web app, embedded at build time from `web/dist` and sent as `grove_local::web_app` says. A record's text is shown,
//! never run: the policy allows scripts, styles and images from the app alone.

use std::sync::LazyLock;

use axum::Router;
use axum::http::{HeaderMap, HeaderValue, Uri, header};
use axum::response::Response;
use grove_local::embedded_web_app;
use grove_local::web_app::WebApp;

static WEB_APP: LazyLock<WebApp> = LazyLock::new(|| embedded_web_app!("web/dist", "crates/browse/web"));

/// The whole app: the API with the web app behind it.
pub fn app(api: Router) -> Router {
    api.fallback(serve)
}

async fn serve(uri: Uri, request: HeaderMap) -> Response {
    let mut response = WEB_APP.answer(&uri, &request);
    response
        .headers_mut()
        .insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    response
}

#[cfg(test)]
mod tests {
    use googletest::prelude::*;

    use super::*;

    #[gtest]
    #[tokio::test]
    async fn no_browser_guesses_what_a_file_is() -> googletest::Result<()> {
        for path in ["/", "/favicon.svg", "/assets/index.js"] {
            let response = serve(path.parse().or_fail()?, HeaderMap::new()).await;

            expect_that!(response.headers()["x-content-type-options"], eq("nosniff"), "{path}");
        }
        Ok(())
    }
}
