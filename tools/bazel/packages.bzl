"""What each Cargo.toml says of its package that `@crates` doesn't tell: `PACKAGES` in `@cargo_packages//:packages.bzl`,
by the package's folder. Cargo gives it to the compiler as `CARGO_PKG_…`, which some macros read without a word when it
isn't there."""

_KEYS = ["version", "description", "homepage", "license", "repository", "rust-version"]

def _values(text, table):
    """The strings of a table of a Cargo.toml. `key.workspace = true` gives None."""
    inside = False
    values = {}
    for line in text.splitlines():
        if line.startswith("["):
            inside = line.strip() == "[%s]" % table
        elif inside:
            key, _, value = line.partition(" = ")
            if key.removesuffix(".workspace") in _KEYS:
                values[key.removesuffix(".workspace")] = json.decode(value) if value.startswith('"') else None
    return values

def _repo_impl(rctx):
    rctx.file("BUILD.bazel", "")
    rctx.file("packages.bzl", "PACKAGES = %s\n" % json.encode_indent(json.decode(rctx.attr.packages)))

_repo = repository_rule(implementation = _repo_impl, attrs = {"packages": attr.string()})

def _cargo_packages_impl(mctx):
    root = mctx.path(Label("//:Cargo.toml"))
    text = mctx.read(root)
    shared = _values(text, "workspace.package")
    packages = {}
    for line in text.splitlines():
        if line.startswith("members = "):
            for member in json.decode(line.removeprefix("members = ")):
                manifest = mctx.read(root.dirname.get_child(*(member.split("/") + ["Cargo.toml"])))
                own = _values(manifest, "package")
                packages[member] = {key: value or shared[key] for key, value in own.items()}
    if not packages:
        fail("no `members = [...]` on one line in Cargo.toml")
    _repo(name = "cargo_packages", packages = json.encode(packages))
    return mctx.extension_metadata(reproducible = True)

cargo_packages = module_extension(implementation = _cargo_packages_impl)
