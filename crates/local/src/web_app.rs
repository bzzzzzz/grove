//! A web app embedded in the binary, with its headers. Unknown paths get `index.html`, so the app's own addresses
//! survive a reload and can be bookmarked.
//!
//! No page of the app may be shown in a frame but Grove's own page's (`shell`), which every response says in CSP
//! `frame-ancestors`; `X-Frame-Options` can't name another address. The app frames only its own addresses (`frame-src 'self'`):
//! Mermaid, which draws in a frame of its own, `/mermaid-frame.html`, sandboxed, with a policy of its own, sent only to
//! a frame. Everything under `/assets/` is sent with `Access-Control-Allow-Origin: *`, as that frame's module scripts
//! are fetched with CORS from an opaque origin. No page sends a `Referer`.

use crate::{asked_by_frame, shell};
use axum::http::{HeaderMap, HeaderValue, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use sha2::{Digest, Sha256};
use std::borrow::Cow;

/// The page Mermaid draws in.
const MERMAID_FRAME_PAGE: &str = "/mermaid-frame.html";

/// Its policy, but for who frames it. `sandbox` gives it an opaque origin. The page is sent
/// only to a frame: any site could open it as a tab of its own on this address and post it a diagram, and there no
/// sandbox stops a page navigating its tab.
const MERMAID_FRAME_CSP: &str = "sandbox allow-scripts; default-src 'none'; script-src 'self'; \
                                 style-src 'unsafe-inline'; img-src data:";

/// The web app embedded at build time from a folder of the crate that asks, such as `"web/dist"`. A binary built before
/// the web app (`cargo build` without `pnpm run build`; Bazel builds it first) still builds, and answers every page with a
/// note that says to build it in `$at`.
#[macro_export]
macro_rules! embedded_web_app {
    ($folder:tt, $at:literal) => {{
        #[derive($crate::web_app::rust_embed::Embed)]
        #[crate_path = "::grove_local::web_app::rust_embed"]
        #[folder = $folder]
        #[allow_missing = true]
        struct WebAssets;

        $crate::web_app::WebApp::new(
            |path| WebAssets::get(path).map(|file| file.data),
            concat!(
                "The web app wasn't built into this binary. Build it with bazelisk, or run `pnpm run build` in ",
                $at,
                " and rebuild."
            ),
        )
    }};
}

#[doc(hidden)]
pub use rust_embed;

/// The bytes of the file at a path in the app's `dist`, such as `index.html`.
pub type Files = fn(&str) -> Option<Cow<'static, [u8]>>;

pub struct WebApp {
    files: Files,
    policy: String,
    missing: &'static str,
}

impl WebApp {
    /// The app of `files`. A binary built before its web app answers every page with `missing`.
    /// The policy allows the first inline script of `index.html`, the one that applies the theme, by its hash; no other
    /// runs but the app's own files.
    pub fn new(files: Files, missing: &'static str) -> WebApp {
        let inline_script = files("index.html")
            .and_then(|index| inline_script_source(&String::from_utf8_lossy(&index)))
            .map(|source| format!(" {source}"))
            .unwrap_or_default();
        WebApp {
            files,
            policy: shell::framed(&format!(
                "default-src 'self'; script-src 'self'{inline_script}; style-src 'self' 'unsafe-inline'; \
                 img-src 'self' data:; font-src 'self'; connect-src 'self'; object-src 'none'; base-uri 'none'; \
                 form-action 'self'; frame-src 'self'"
            )),
            missing,
        }
    }

    /// The app that frames the pages at `sources`, and that nobody frames: Grove's own page.
    pub fn framing(self, sources: &str) -> WebApp {
        let policy = self.policy.replace("frame-src 'self'", &format!("frame-src {sources}"));
        let (policy, _) = policy.split_once("; frame-ancestors ").unwrap_or((&policy, ""));
        WebApp {
            policy: format!("{policy}; frame-ancestors 'none'"),
            ..self
        }
    }

    /// The answer to a request that no route of the API took.
    pub fn answer(&self, uri: &Uri, request: &HeaderMap) -> Response {
        let path = uri.path();
        let mermaid = path == MERMAID_FRAME_PAGE;
        if mermaid && !asked_by_frame(request) {
            return StatusCode::NOT_FOUND.into_response();
        }
        let policy = if mermaid {
            shell::framed_by_own(MERMAID_FRAME_CSP)
        } else {
            self.policy.clone()
        };
        let mut response = (
            [
                (header::CONTENT_SECURITY_POLICY, policy),
                (header::REFERRER_POLICY, "no-referrer".to_owned()),
            ],
            self.file(path),
        )
            .into_response();
        if path.starts_with("/assets/") {
            response
                .headers_mut()
                .insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*"));
        }
        response
    }

    fn file(&self, path: &str) -> Response {
        let path = path.trim_start_matches('/');
        if let Some(file) = (self.files)(path).filter(|_| !path.is_empty()) {
            let mime = mime_guess::from_path(path).first_or_octet_stream();
            // Vite puts a content hash in every file name under assets/, so those can be cached forever.
            let cache = if path.starts_with("assets/") {
                "public, max-age=31536000, immutable"
            } else {
                "no-cache"
            };
            return (
                [(header::CONTENT_TYPE, mime.as_ref()), (header::CACHE_CONTROL, cache)],
                file,
            )
                .into_response();
        }
        match (self.files)("index.html") {
            Some(index) => (
                [
                    (header::CONTENT_TYPE, "text/html; charset=utf-8"),
                    (header::CACHE_CONTROL, "no-cache"),
                ],
                index,
            )
                .into_response(),
            None => (StatusCode::NOT_FOUND, self.missing).into_response(),
        }
    }
}

/// The CSP source for the first inline script of `html`, one whose opening tag has no attributes: `'sha256-…'` of the
/// text between the tags.
fn inline_script_source(html: &str) -> Option<String> {
    let start = html.find("<script>")? + "<script>".len();
    let text = &html[start..start + html[start..].find("</script>")?];
    Some(format!("'sha256-{}'", STANDARD.encode(Sha256::digest(text))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;

    /// An app of a page, a script and Mermaid's page.
    fn files(path: &str) -> Option<Cow<'static, [u8]>> {
        let data: &'static [u8] = match path {
            "index.html" => b"index",
            "mermaid-frame.html" => b"mermaid",
            "assets/index-1.js" => b"script",
            _ => return None,
        };
        Some(Cow::Borrowed(data))
    }

    fn get(app: &WebApp, path: &str, dest: Option<&'static str>) -> Response {
        let mut request = HeaderMap::new();
        if let Some(dest) = dest {
            request.insert("sec-fetch-dest", HeaderValue::from_static(dest));
        }
        app.answer(&path.parse().expect("a path"), &request)
    }

    fn header_of(response: &Response, name: header::HeaderName) -> Option<String> {
        let value = response.headers().get(name)?;
        Some(value.to_str().expect("text").to_owned())
    }

    const POLICY: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; \
         font-src 'self'; connect-src 'self'; object-src 'none'; base-uri 'none'; form-action 'self'; frame-src 'self'";

    #[gtest]
    fn every_page_carries_the_policy_and_an_unknown_address_is_the_app() {
        let app = WebApp::new(files, "missing");
        for path in ["/", "/g/Life/Projects/Alpha", "/index.html"] {
            let response = get(&app, path, None);

            expect_that!(response.status(), eq(StatusCode::OK), "{path}");
            expect_that!(
                header_of(&response, header::CONTENT_TYPE),
                some(starts_with("text/html")),
                "{path}"
            );
            expect_that!(
                header_of(&response, header::CONTENT_SECURITY_POLICY),
                some(eq(&shell::framed(POLICY))),
                "{path}"
            );
            expect_that!(
                header_of(&response, header::REFERRER_POLICY),
                some(eq("no-referrer")),
                "{path}"
            );
            expect_that!(
                header_of(&response, header::CACHE_CONTROL),
                some(eq("no-cache")),
                "{path}"
            );
            expect_that!(
                header_of(&response, header::ACCESS_CONTROL_ALLOW_ORIGIN),
                none(),
                "{path}"
            );
        }
    }

    #[gtest]
    fn the_page_that_frames_the_others_is_framed_by_nobody() {
        let app = WebApp::new(files, "missing").framing("http://127.0.0.1:*");

        expect_that!(
            header_of(&get(&app, "/", None), header::CONTENT_SECURITY_POLICY),
            some(ends_with(
                "; form-action 'self'; frame-src http://127.0.0.1:*; frame-ancestors 'none'"
            ))
        );
    }

    #[gtest]
    fn the_inline_script_of_the_page_is_allowed_by_its_hash() {
        let page = |path: &str| -> Option<Cow<'static, [u8]>> {
            let html = br#"<script>window.a = 1;</script><script type="module" src="/main.js"></script>"#;
            (path == "index.html").then_some(Cow::Borrowed(html))
        };
        let app = WebApp::new(page, "missing");

        expect_that!(
            header_of(&get(&app, "/", None), header::CONTENT_SECURITY_POLICY),
            // printf '%s' 'window.a = 1;' | openssl dgst -sha256 -binary | base64
            some(contains_substring(
                "; script-src 'self' 'sha256-ShPZs6SyOIfeOg7tsGkUC0BIIQiM/4HlSLumBwNEK6k='; "
            ))
        );
    }

    #[gtest]
    fn the_mermaid_page_has_its_own_policy_and_goes_only_to_a_frame() {
        let app = WebApp::new(files, "missing");

        let framed = get(&app, MERMAID_FRAME_PAGE, Some("iframe"));

        expect_that!(framed.status(), eq(StatusCode::OK));
        expect_that!(
            header_of(&framed, header::CONTENT_SECURITY_POLICY),
            some(eq(&shell::framed_by_own(MERMAID_FRAME_CSP)))
        );
        expect_that!(header_of(&framed, header::REFERRER_POLICY), some(eq("no-referrer")));
        for dest in [None, Some("document")] {
            expect_that!(
                get(&app, MERMAID_FRAME_PAGE, dest).status(),
                eq(StatusCode::NOT_FOUND),
                "{dest:?}"
            );
        }
    }

    #[gtest]
    fn the_built_assets_are_kept_and_may_be_read_by_the_frame() {
        let app = WebApp::new(files, "missing");

        let asset = get(&app, "/assets/index-1.js", None);

        expect_that!(header_of(&asset, header::ACCESS_CONTROL_ALLOW_ORIGIN), some(eq("*")));
        expect_that!(
            header_of(&asset, header::CACHE_CONTROL),
            some(eq("public, max-age=31536000, immutable"))
        );
        expect_that!(header_of(&asset, header::CONTENT_TYPE), some(eq("text/javascript")));
    }

    #[gtest]
    fn a_binary_without_the_app_says_so() {
        let app = WebApp::new(|_| None, "missing");

        expect_that!(get(&app, "/", None).status(), eq(StatusCode::NOT_FOUND));
    }
}
