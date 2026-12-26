//! The web app, embedded at build time from `web/dist` and sent as `grove_local::web_app` says.

use std::sync::LazyLock;

use axum::Router;
use axum::http::{HeaderMap, Uri};
use axum::response::Response;
use grove_local::embedded_web_app;
use grove_local::web_app::WebApp;

static WEB_APP: LazyLock<WebApp> = LazyLock::new(|| embedded_web_app!("../../web/dist", "upheap/web"));

/// The whole app: the API with the web app behind it.
pub fn app(api: Router) -> Router {
    api.fallback(serve)
}

async fn serve(uri: Uri, request: HeaderMap) -> Response {
    WEB_APP.answer(&uri, &request)
}
