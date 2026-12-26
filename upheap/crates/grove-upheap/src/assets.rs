//! The web app, embedded at build time from `web/dist` and sent as `grove_local::web_app` says.

use std::sync::LazyLock;

use axum::Router;
use axum::http::{HeaderMap, Uri};
use axum::response::Response;
use grove_local::web_app::WebApp;
use rust_embed::Embed;

#[derive(Embed)]
#[folder = "../../web/dist"]
#[allow_missing = true]
struct WebAssets;

static WEB_APP: LazyLock<WebApp> = LazyLock::new(|| {
    WebApp::new(
        |path| WebAssets::get(path).map(|file| file.data),
        "The web app wasn't built into this binary. Build it with bazelisk, or run `pnpm run build` in web/ and rebuild.",
    )
});

/// The whole app: the API with the web app behind it.
pub fn app(api: Router) -> Router {
    api.fallback(serve)
}

async fn serve(uri: Uri, request: HeaderMap) -> Response {
    WEB_APP.answer(&uri, &request)
}
