"""The Bazel targets of a web app: its build, its checks and its browser tests.

What an app needs is in its package.json. All apps are of one shape, so an app's BUILD.bazel has only its name's call.
"""

load("@aspect_rules_js//js:defs.bzl", "js_library")
load("@npm//:defs.bzl", "npm_link_all_packages")
load("@npm//upheap/web:@playwright/test/package_json.bzl", playwright = "bin")
load("@npm//upheap/web:eslint/package_json.bzl", eslint = "bin")
load("@npm//upheap/web:prettier/package_json.bzl", prettier = "bin")
load("@npm//upheap/web:typescript/package_json.bzl", typescript = "bin")
load("@npm//upheap/web:vite/package_json.bzl", vite = "bin")
load("@rules_shell//shell:sh_test.bzl", "sh_test")
load(":programs.bzl", "programs_folder")

_BUILT = ["dist/**", "node_modules/**", "playwright-report/**", "test-results/**", "*.tsbuildinfo"]

def _built_here_impl(ctx):
    folder = ctx.actions.declare_directory(ctx.label.name)
    built = ctx.file.folder
    ctx.actions.run_shell(
        inputs = [built],
        outputs = [folder],
        arguments = [built.path, folder.path],
        command = 'cp -RL "$1/." "$2/"',
        mnemonic = "WebAppFolder",
    )
    return [DefaultInfo(files = depset([folder]), runfiles = ctx.runfiles([folder]))]

# A web app is the same on every platform, but Vite has native code, which npm has as a package for each platform. So
# Vite is built for the computer that runs it, also when the program that embeds the app is for another one.
_built_here = rule(
    implementation = _built_here_impl,
    attrs = {"folder": attr.label(mandatory = True, allow_single_file = True, cfg = "exec")},
)

def web_checks(name, srcs):
    """What `pnpm run lint` and `pnpm run format:check` do.

    Args:
        name: the start of the targets' names.
        srcs: what they read, with the packages.
    """
    eslint.eslint_test(
        name = name + "_lint_test",
        args = [".", "--max-warnings", "0"],
        chdir = native.package_name(),
        data = srcs,
        tags = ["lint"],
    )
    prettier.prettier_test(
        name = name + "_format_test",
        args = ["--check", "."],
        chdir = native.package_name(),
        data = srcs,
        include_types = True,
        tags = ["lint"],
    )

def web_app(programs, shards = 1, webkit = False):
    """`dist`, the built app, which the server embeds, and its tests.

    Args:
        programs: the programs that the browser tests run, beside each other: `grove`, and the extensions it finds.
        shards: into how many parts to split the browser tests.
        webkit: whether there are tests in WebKit too, which Grove.app and a phone use. They are run by name, as
            `e2e_webkit_test`: on Linux it needs many libraries of the system.
    """
    npm_link_all_packages(name = "node_modules")

    sources = native.glob(["**"], exclude = _BUILT + ["BUILD.bazel", "e2e/**", "playwright.config.ts"])
    tests = native.glob(["e2e/**", "playwright.config.ts"])
    js_library(
        name = "sources",
        srcs = sources,
        deps = [":node_modules", "//web/shared:sources"],
    )
    js_library(
        name = "tests",
        srcs = tests,
        deps = [":node_modules", "//web/shared:e2e"],
    )

    vite.vite(
        name = "built",
        srcs = [":sources"],
        args = ["build", "--outDir", "built"],
        chdir = native.package_name(),
        # Rolldown follows the sandbox's links to the files themselves, and then they aren't in the app's folder. So
        # nothing stops it from reading a file that isn't declared here, and only a build from cold, as in CI, finds that.
        # Tailwind, which searches folders, is kept to `src` by each app's index.css.
        execution_requirements = {"no-sandbox": "1"},
        mnemonic = "Vite",
        out_dirs = ["built"],
        # Only through `dist`, which has it built for this computer.
        tags = ["manual"],
    )
    _built_here(
        name = "dist",
        folder = ":built",
        visibility = ["//visibility:public"],
    )

    typescript.tsc_test(
        name = "typecheck_test",
        args = ["-p", "tsconfig.json"],
        chdir = native.package_name(),
        data = [":sources", ":tests"],
        include_types = True,
    )
    web_checks("web", [":sources", ":tests"])

    programs_folder(
        name = "e2e_programs",
        testonly = True,
        programs = programs,
    )
    playwright.playwright_binary(
        name = "playwright",
        testonly = True,
        chdir = native.package_name(),
        data = [":sources", ":tests"],
    )
    browsers = [("e2e_test", "@playwright_chromium//:folder", ["desktop"], ["e2e"])]
    if webkit:
        browsers.append(("e2e_webkit_test", "@playwright_webkit//:folder", ["webkit", "phone"], ["e2e", "manual"]))
    for name, browser, projects, tags in browsers:
        sh_test(
            name = name,
            size = "large",
            srcs = ["//tools/bazel:e2e_test.sh"],
            args = [
                "$(rootpath :playwright)",
                "$(rootpath :e2e_programs)",
                "$(rootpath %s)" % browser,
            ] + ["--project=" + project for project in projects],
            data = [
                ":e2e_programs",
                ":playwright",
                browser,
            ],
            shard_count = shards if shards > 1 else None,
            # As many as the most workers that e2e_test.sh gives Playwright.
            tags = tags + ["cpu:4"],
        )
