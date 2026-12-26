//! The build script of each crate that embeds its web app (`embedded_web_app!`): rebuilds it when the web app is rebuilt,
//! so the embedded assets are never stale.

/// Where the web app is, from the crate: Upheap's is beside its crates.
const PLACES: [&str; 2] = ["web", "../../web"];

fn main() {
    let web = PLACES
        .iter()
        .find(|place| std::path::Path::new(place).join("package.json").exists());
    let Some(web) = web else { return };
    // A path that doesn't exist would mark the crate dirty on every cargo command, so without a built app this watches the
    // whole folder, which `pnpm run build` changes by making `dist`; the build after that watches `dist`.
    let dist = format!("{web}/dist");
    let watched = if std::path::Path::new(&dist).exists() {
        &dist
    } else {
        *web
    };
    println!("cargo:rerun-if-changed={watched}");
}
