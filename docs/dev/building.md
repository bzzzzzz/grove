# Building Grove

For whoever changes the code. [Bazel](https://bazel.build) builds and tests everything here: the Rust programs, the web
apps they embed and the Mac app. It knows what each test needs, so a change rebuilds and tests what
it can affect and nothing else, and the result is the same here and in CI.

## Set up

Install Bazelisk (`brew install bazelisk`), which gets the Bazel in `.bazelversion`. Bazel gets the compilers, Node, the
packages and the browsers. Only the Mac app needs something more: a Mac with Xcode. Then
`git config core.hooksPath .githooks` has each push checked for formatting and lints first.

## Commands

| To | Run |
| --- | --- |
| Check everything, as CI does | `bazelisk test //...` |
| Test one crate, or one test of it | `bazelisk test //crates/grove/...`, `bazelisk test //crates/grove:serve_test --test_filter=<words of its name>` |
| Check formatting and lints alone | `bazelisk test --config=lint //...` |
| Format | `cargo fmt --all`, and `pnpm run format` in a web app |
| Find a test that fails now and then | `bazelisk test <test> --runs_per_test=20` |
| Run a program | `bazelisk run //crates/grove:grove_bin -- --help` |
| Get all programs in one folder | `bazelisk build //packaging:programs`, then they are in `bazel-bin/packaging/programs` |
| Write Upheap's `openapi.json` and the web app's types again | `bazelisk run //upheap:api` |
| Test the pages in WebKit, as Grove.app and a phone show them | `bazelisk test //crates/home/web:e2e_webkit_test` |
| Build Grove.app and install it | `bazelisk build --config=release //app && ditto -x -k bazel-bin/app/Grove.app.zip ~/Applications` |
| See what a change to a file can affect | `bazelisk query 'rdeps(//..., //crates/core:src/lib.rs)'` |

A test runs in a folder and a home of its own, with the programs and files that its target names and no others. When it
passes under Cargo and not here, it uses something that isn't declared: name it in the crate's `BUILD.bazel`.

Upheap's tests run the real `grove`, so what `grove` is built from reruns them, which is most of the time all tests take.
Before giving `grove`, `crates/pages`, `crates/person` or `crates/elsewhere` a new dependency, look at what it brings: a
crate is built once, with the features that anything here asks for, so a feature turned off for `grove` alone is still in
it.

## Where things are said

A dependency, a version or a feature is in the file that its own tools read, and Bazel takes it from there:

- **Rust:** `Cargo.toml` and `Cargo.lock`, one workspace for all of it. Add a crate with `cargo add`. A new package of the
  workspace needs a `BUILD.bazel` as its neighbours have: `cargo_crate`
  ([cargo.bzl](../../tools/bazel/cargo.bzl)) makes the library, the programs, the tests, Clippy and rustfmt of what is in
  its folder.
- **JavaScript:** each `package.json`, and `pnpm-lock.yaml`. Add a package with `pnpm add` in the app's folder. A web app's
  targets come from `web_app` ([web.bzl](../../tools/bazel/web.bzl)), and what its configuration and its browser tests
  share with the others' is in `web/shared/`. A version that several apps name is in the `catalog` of
  `pnpm-workspace.yaml`.
- **Bazel's own:** [MODULE.bazel](../../MODULE.bazel). After a change there, or to a lock file, commit `MODULE.bazel.lock`
  too, as CI doesn't write it.

`cargo` and `pnpm` still work, and editors use them. But Cargo doesn't build the web apps, and what passes with it alone
isn't checked.

## The cache

What was built or tested once is in `~/.cache/grove-bazel`, up to 30 GB of it, and every worktree uses it. A cache in the
network is set in `.bazelrc.user`, which Git ignores:

```
build --remote_cache=grpcs://<server>
build --remote_header=<header>=<key>
```

On a Mac with macOS 27 or later, [bazel.fskit.app](https://github.com/stefanpenner/bazel.fskit.app) also has the
worktrees share the outputs themselves, on a volume of its own, where each file is once on the disk:

1. Put the app in `/Applications`, and turn it on in System Settings > General > Login Items & Extensions > By Category >
   File System Extensions.
2. Write `~/.bazel/cas/config.json`, for a cache on this Mac alone:

   ```json
   { "mount_root": "~/.bazel/mnt", "listen_port": 8980, "experimental_local_reapi": true }
   ```

3. Add to `~/.bazelrc`, with your own home, as Bazel wants a full path there:

   ```
   startup --unix_digest_hash_attribute_name=bazelfs.sha256
   build:fskit --remote_cache=grpc://127.0.0.1:8980
   build:fskit --experimental_remote_output_service=grpc://127.0.0.1:8980
   build:fskit --experimental_remote_output_service_output_path_prefix=/Users/<you>/.bazel/mnt
   build:fskit --nobuild_runfile_links
   build:fskit --disk_cache=
   ```

4. Start it with `/Applications/bazel.fskit.app/Contents/MacOS/bazel.fskit --serve`, and build with `--config=fskit`. It
   works when `readlink -f bazel-out` is in `~/.bazel/mnt`.

It isn't the default, as a build with it fails while the app isn't running.

## CI

- **[ci.yml](../../.github/workflows/ci.yml),** on Linux, for each pull request and each commit of main: everything but the
  Mac app, in two jobs, one of them for the tests in a browser. Each uses the cache below, so it runs the tests that the
  change can affect. Three more jobs build the programs of a release, one for each platform and with a release's options, so
  that a release finds them in the cache. Code for macOS alone is compiled nowhere else.
- **[mac.yml](../../.github/workflows/mac.yml),** on a Mac, only when `app/` or the build's setup changes: the app and its
  tests, and the app as a release builds it, for the same reason.
- **[release.yml](../../.github/workflows/release.yml):** [releasing.md](releasing.md).

All of them share one cache, at [BuildBuddy](https://www.buildbuddy.io), whose key is the repository's secret
`BUILDBUDDY_API_KEY`: what one job built or tested, no other does again, in any workflow. A pull request from a fork gets
no secrets, so it builds everything. Only what Bazel downloads is kept in GitHub's cache, for each job.

## Why it is so

- **Bazel, not Cargo and pnpm side by side:** a program embeds a web app, a test runs programs of other crates, and the web
  app's types come from a program. No tool of one language knows all of that, and each such link was missed at some time.
- **One compiler for C, from LLVM, on every computer** and for every platform, so Linux builds the Mac's programs. Swift
  alone uses Xcode's.
- **`upheap/` is part of the one workspace,** with the same versions of everything. Its crates keep their own version number.
- **pnpm, not npm:** Bazel's rules read its lock file.
