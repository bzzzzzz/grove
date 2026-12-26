//! The web app: a bar that switches between the pages, each in a frame of its own. It asks two things of the server it
//! comes from, which is `grove home` here, and `grove share` for a phone.

use grove_local::web_app::WebApp;
use rust_embed::Embed;
use serde::{Deserialize, Serialize};

/// Which pages there are: an array of `Listed`.
pub const PAGES: &str = "/api/pages";
/// Where one of them is, by its name, at a path of its own in `Ask`: an `Address`.
pub const ADDRESS: &str = "/api/pages/{name}/address";

/// What a phone reads to put the page on its home screen, as it does with the icon: without its cookies.
pub const MANIFEST: &str = "/manifest.webmanifest";

#[derive(Embed)]
#[folder = "web/dist"]
#[allow_missing = true]
struct WebAssets;

#[derive(Serialize)]
pub struct Listed {
    /// The extension's, which is the page's folder in the address: `/browse/g/Life` is `/g/Life` of the reader.
    pub name: String,
    pub title: String,
}

#[derive(Deserialize)]
pub struct Ask {
    pub path: String,
}

#[derive(Serialize)]
pub struct Address {
    /// To be loaded in the frame. It may work only once.
    pub address: String,
}

/// The app, whose frames hold only what is served at `sources`, as a policy names them.
pub fn app(sources: &str) -> WebApp {
    WebApp::new(
        |path| WebAssets::get(path).map(|file| file.data),
        "The web app wasn't built into this binary. Build it with bazelisk, or run `pnpm run build` in crates/home/web and rebuild.",
    )
    .framing(sources)
}

/// What the app asks its server for by a path under this is never one of its own pages.
pub fn is_api(path: &str) -> bool {
    path == "/api" || path.starts_with("/api/")
}
