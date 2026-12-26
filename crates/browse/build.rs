// Rebuild when the web app is rebuilt, so the embedded assets are never stale. A path that doesn't exist would mark the
// crate dirty on every cargo command, so without a built app this watches `web`, which `pnpm run build` changes by
// making `web/dist`; the build after that watches `web/dist`.
fn main() {
    let watched = if std::path::Path::new("web/dist").exists() {
        "web/dist"
    } else {
        "web"
    };
    println!("cargo:rerun-if-changed={watched}");
}
