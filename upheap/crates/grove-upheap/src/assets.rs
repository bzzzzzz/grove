//! The web app, embedded at build time from `web/dist` and sent as `grove_local::web_app` says.

use std::sync::LazyLock;

use axum::Router;
use axum::http::{HeaderMap, Uri};
use axum::response::Response;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use grove_local::web_app::WebApp;
use rust_embed::Embed;
use sha2::{Digest, Sha256};

#[derive(Embed)]
#[folder = "../../web/dist"]
#[allow_missing = true]
struct WebAssets;

/// The policy allows the inline theme script by its hash, when the binary has a web app.
static WEB_APP: LazyLock<WebApp> = LazyLock::new(|| {
    let theme_script =
        WebAssets::get("index.html").and_then(|index| theme_script_source(&String::from_utf8_lossy(&index.data)));
    WebApp::new(
        |path| WebAssets::get(path).map(|file| file.data),
        theme_script.as_deref(),
        "The web app wasn't built into this binary. Run `npm run build` in web/ and rebuild.",
    )
});

/// The CSP source for the first inline script of `html`, one whose opening tag has no attributes: `'sha256-…'` of the
/// text between the tags.
fn theme_script_source(html: &str) -> Option<String> {
    let start = html.find("<script>")? + "<script>".len();
    let text = &html[start..start + html[start..].find("</script>")?];
    Some(format!("'sha256-{}'", STANDARD.encode(Sha256::digest(text))))
}

/// The whole app: the API with the web app behind it.
pub fn app(api: Router) -> Router {
    api.fallback(serve)
}

async fn serve(uri: Uri, request: HeaderMap) -> Response {
    WEB_APP.answer(&uri, &request)
}

#[cfg(test)]
mod tests {
    use googletest::prelude::*;

    use super::*;

    #[gtest]
    #[tokio::test]
    async fn the_policy_allows_the_theme_script_the_app_has() -> googletest::Result<()> {
        let theme_script = WebAssets::get("index.html")
            .and_then(|index| theme_script_source(&String::from_utf8_lossy(&index.data)))
            .map(|source| format!(" {source}"))
            .unwrap_or_default();

        // Built or not, the app answers with index.html or the note that it's missing.
        let response = serve("/h/ada/personal".parse().or_fail()?, HeaderMap::new()).await;

        expect_that!(
            response.headers()["content-security-policy"].to_str().or_fail()?,
            contains_substring(format!("; script-src 'self'{theme_script}; "))
        );
        Ok(())
    }

    #[gtest]
    fn the_theme_script_is_found_by_its_hash() {
        let html = r#"<head><script>window.a = 1;</script></head><body><script type="module" src="/main.js"></script>"#;

        // printf '%s' 'window.a = 1;' | openssl dgst -sha256 -binary | base64
        expect_that!(
            theme_script_source(html),
            some(eq("'sha256-ShPZs6SyOIfeOg7tsGkUC0BIIQiM/4HlSLumBwNEK6k='"))
        );
    }
}
