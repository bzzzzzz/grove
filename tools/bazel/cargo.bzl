"""The Bazel targets of a Cargo package, from its Cargo.toml and its folders.

A crate's BUILD.bazel calls `cargo_crate` and says only what Cargo can't: the programs of other crates that its tests
run, and the files that are read beside the sources. Dependencies, features, programs and lints come from Cargo.toml.
"""

load("@cargo_packages//:packages.bzl", "PACKAGES")
load("@rules_rs//rs:rust_binary.bzl", "rust_binary")
load("@rules_rs//rs:rust_library.bzl", "rust_library")
load("@rules_rs//rs:rust_test.bzl", "rust_test")
load("@rules_rust//rust:defs.bzl", "rust_clippy_test", "rustfmt_test")
load("@rules_shell//shell:sh_test.bzl", "sh_test")
load(":programs.bzl", "programs_folder")

def cargo_crate(
        crate,
        deps,
        compile_data = [],
        rustc_env = {},
        programs = [],
        test_data = {},
        shards = {},
        test_tags = {}):
    """The library, the programs and the tests of the Cargo package in this folder.

    Args:
        crate: `crate_data()` of `@crates//<package>:data.bzl`.
        deps: `all_crate_deps` of the same file.
        compile_data: files that the sources include, and a web app to embed.
        rustc_env: variables for the compiler.
        programs: programs of other crates that the tests run. The crate's own are always there.
        test_data: files of the repository that a test reads, besides the crate's `tests` folder, by its name. Only that
            test runs again when they change. `lib` is the tests in `src`, which may also include them.
        shards: for a test that takes long, by its name, into how many parts to split it.
        test_tags: Bazel's tags of a test, by its name.
    """
    name = native.package_name().split("/")[-1]
    package = PACKAGES[native.package_name()]
    rustc_env = {
        "CARGO_PKG_" + key.upper().replace("-", "_"): value
        for key, value in package.items()
        if key != "version"
    } | rustc_env
    binaries = crate["binaries"]
    library = native.glob(["src/lib.rs"], allow_empty = True)
    sources = native.glob(["src/**/*.rs"])
    common = dict(
        aliases = crate["aliases"],
        crate_features = crate["crate_features"],
        edition = crate["edition"],
        lint_config = crate.get("lint_config"),
        version = package["version"],
    )
    features = crate["crate_features_by_platform"]
    if features:
        fail("features that depend on the platform aren't supported here")
    data = compile_data + native.glob(["src/**"], exclude = ["src/**/*.rs"], allow_empty = True)
    normal = deps(normal = True)
    every = deps(normal = True, normal_dev = True)
    unit_tests = []

    if library:
        rust_library(
            name = name,
            srcs = sources,
            crate_name = crate["crate_name"],
            compile_data = data,
            deps = normal,
            rustc_env = rustc_env,
            visibility = ["//visibility:public"],
            **common,
        )
        unit_tests.append(("lib", name))

    own = [":" + name] if library else []
    for binary, root in binaries.items():
        # The library in the folder may have the program's name.
        target = binary if binary != name else binary + "_bin"
        rust_binary(
            name = target,
            srcs = [root] if library else sources,
            crate_name = binary.replace("-", "_"),
            crate_root = root,
            binary_name = binary,
            compile_data = data,
            deps = own + normal,
            rustc_env = rustc_env,
            visibility = ["//visibility:public"],
            **common,
        )
        if not library:
            unit_tests.append(("bin", target))

    beside = programs + [":" + (b if b != name else b + "_bin") for b in binaries]
    if beside:
        programs_folder(name = "test_programs", testonly = True, programs = beside)

    test_files = native.glob(["tests/**"], exclude = ["tests/**/*.rs"], allow_empty = True)
    for kind, target in unit_tests:
        # A program's tests know its name by the crate's.
        _test(
            name = kind + "_test",
            binary = dict(crate = ":" + target, crate_features = crate["crate_features"], lint_config = crate.get("lint_config"), deps = deps(normal_dev = True), rustc_env = rustc_env, compile_data = data + test_data.get(kind, [])),
            programs = bool(beside),
            data = test_files + test_data.get(kind, []),
            shards = shards.get(kind, 1),
            tags = test_tags.get(kind, []),
        )

    shared = native.glob(["tests/*/**/*.rs"], allow_empty = True)
    names = []
    for source in native.glob(["tests/*.rs"], allow_empty = True):
        test = source.removeprefix("tests/").removesuffix(".rs")
        names.append(test)
        _test(
            name = test + "_test",
            binary = dict(
                srcs = [source] + shared,
                crate_name = test,
                crate_root = source,
                compile_data = test_files,
                deps = own + every,
                rustc_env = rustc_env,
                **common,
            ),
            programs = bool(beside),
            data = test_files + test_data.get(test, []),
            shards = shards.get(test, 1),
            tags = test_tags.get(test, []),
        )

    checked = own + [":" + target for _, target in unit_tests if ":" + target not in own]
    checked += [":" + (b if b != name else b + "_bin") for b in binaries if library]
    checked += [":%s_test_binary" % test for test in [kind for kind, _ in unit_tests] + names]
    rust_clippy_test(
        name = "clippy_test",
        tags = ["lint"],
        targets = checked,
    )
    rustfmt_test(
        name = "format_test",
        tags = ["lint"],
        targets = checked,
    )

    for option, tests in [("shards", shards), ("test_data", test_data), ("test_tags", test_tags)]:
        for test in tests:
            if test not in names + ["lib", "bin"]:
                fail("%s names %s, which isn't a test of this crate" % (option, test))

def _test(name, binary, programs, data, shards, tags):
    """A test, run by cargo_test.sh, which gives it what `grove_testing` asks for."""
    rust_test(
        name = name + "_binary",
        # Run by the test below, and built and linted with the rest.
        tags = ["manual"],
        **binary,
    )
    sh_test(
        name = name,
        srcs = ["//tools/bazel:cargo_test.sh"],
        args = [
            "$(rootpath :%s_binary)" % name,
            "$(rootpath :test_programs)" if programs else "-",
        ],
        data = data + [":%s_binary" % name] + ([":test_programs"] if programs else []),
        shard_count = shards if shards > 1 else None,
        tags = tags,
    )
