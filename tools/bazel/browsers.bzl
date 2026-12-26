"""The browsers of Playwright, fetched by its own installer, at the version in pnpm-lock.yaml: which build of a browser
belongs to a version, and where it is, only Playwright knows."""

def _locked(lock, package):
    """The version and the integrity of a package that pnpm-lock.yaml has once."""
    start = "  %s@" % package
    lines = lock.split("\nsnapshots:")[0].splitlines()
    for number, line in enumerate(lines):
        if line.startswith(start):
            integrity = lines[number + 1].split("integrity: ")[1].split("}")[0].split(",")[0]
            return line.removeprefix(start).removesuffix(":"), integrity
    fail("%s isn't in pnpm-lock.yaml" % package)

def _browser_impl(rctx):
    version, integrity = _locked(rctx.read(rctx.attr.lock), "playwright-core")
    rctx.download_and_extract(
        url = "https://registry.npmjs.org/playwright-core/-/playwright-core-%s.tgz" % version,
        integrity = integrity,
        strip_prefix = "package",
        output = "installer",
    )
    rctx.report_progress("Installing %s of Playwright %s" % (rctx.attr.browser, version))
    installed = rctx.execute(
        [rctx.path(rctx.attr.node), "installer/cli.js", "install", "--force", rctx.attr.browser],
        environment = {"PLAYWRIGHT_BROWSERS_PATH": str(rctx.path("browsers"))},
        timeout = 900,
    )
    if installed.return_code != 0:
        fail("playwright install %s: %s%s" % (rctx.attr.browser, installed.stdout, installed.stderr))
    rctx.delete("installer")

    # As one folder: a browser has thousands of files, and names that a label can't have.
    rctx.file("BUILD.bazel", """filegroup(
    name = "folder",
    srcs = ["browsers"],
    visibility = ["//visibility:public"],
)
""")

_browser = repository_rule(
    implementation = _browser_impl,
    attrs = {
        "browser": attr.string(mandatory = True),
        "lock": attr.label(mandatory = True),
        "node": attr.label(mandatory = True),
    },
)

def _browsers_impl(mctx):
    system = "darwin" if mctx.os.name.startswith("mac") else "linux"
    machine = {"aarch64": "arm64", "x86_64": "amd64"}.get(mctx.os.arch, mctx.os.arch)
    for name, browser in {"chromium": "chromium-headless-shell", "webkit": "webkit"}.items():
        _browser(
            name = "playwright_" + name,
            browser = browser,
            lock = Label("//:pnpm-lock.yaml"),
            node = Label("@nodejs_%s_%s//:bin/nodejs/bin/node" % (system, machine)),
        )
    return mctx.extension_metadata(reproducible = True)

browsers = module_extension(implementation = _browsers_impl, os_dependent = True, arch_dependent = True)
