# Releasing Grove

For whoever cuts a release. [`release.yml`](../../.github/workflows/release.yml) builds one when a tag `vX.Y.Z` is
pushed:

| File of the release | What is in it |
| --- | --- |
| `Grove.app-aarch64-apple-darwin.zip` | Grove.app, with all the programs in it. The Homebrew cask installs this one |
| `grove-aarch64-apple-darwin.tar.gz` | The programs alone, for Apple silicon Macs |
| `grove-x86_64-unknown-linux-musl.tar.gz`, `grove-aarch64-unknown-linux-musl.tar.gz` | The same programs for Linux, static, so they run on every distribution |
| `SHA256SUMS` | The checksums of the others |

The programs are `grove`, its extensions and `upheap`; [`packaging/BUILD.bazel`](../../packaging/BUILD.bazel) has the
list, and Linux builds all of them, the Mac's too; a Mac only puts them in Grove.app and tries them. A pull request that changes how a release is built runs the workflow too, up to installing the cask, and
publishes nothing.

## Cut a release

1. Set `version` in `[workspace.package]` of the root `Cargo.toml`, run `cargo update -w` and `bazelisk mod deps`, and
   merge that to main. Upheap keeps a version of its own.
2. Wait for `ci` on that commit: it leaves the programs in the cache, and the release then builds nothing and takes a
   few minutes. Without it the release still works, and builds for a quarter of an hour.
3. Check the commit, then tag it: `git fetch origin && git tag vX.Y.Z origin/main && git push origin vX.Y.Z`. Nothing asks
   again after that: the run publishes the release, and its `tap` job updates the cask in
   [homebrew-tap](https://github.com/bzzzzzz/homebrew-tap), which runs code on every Mac that upgrades.

If a job fails for a passing reason, run the failed jobs again. A published release isn't replaced: fix it on main and
release the next version.

## Why it is so

- **One job on a Mac:** GitHub is short of Macs, and each job that needs one can wait a quarter of an hour for it. So
  Linux builds, publishes and updates the tap, and the one Mac job tries the Mac's programs, builds Grove.app and installs
  the cask. Nothing after the release needs a Mac: a job that waits for one that never comes fails the run, though
  everything is out.
- **The builds use CI's cache,** which `ci.yml` and `mac.yml` fill with the same options. What is released is then what
  a run of theirs built, and whoever has the cache's key can change a release: a run of this repository, but not one of
  a fork.
- **A cask, not a formula:** Homebrew's formulas are built from source, and its casks install what is built.
- **Not notarized:** that needs an Apple Developer ID. The app is signed ad hoc, and the cask clears the quarantine flag,
  without which macOS would refuse to open it.
- **`upheap` isn't linked by the cask:** the cask `upheap` links that name, and Homebrew refuses two that do.
- **No Intel Macs,** and macOS 14 or later, which the app needs.

## One-time setup

The `release` environment holds the key that can write to the tap. It admits only `v*` tags, so a
pushed branch can't read the key.

```sh
gh api -X PUT repos/bzzzzzz/grove/environments/release --input - <<JSON
{"deployment_branch_policy": {"protected_branches": false, "custom_branch_policies": true}}
JSON
gh api -X POST repos/bzzzzzz/grove/environments/release/deployment-branch-policies -f name='v*' -f type=tag
TMP=$(mktemp -d)
ssh-keygen -t ed25519 -N '' -C grove-release -f "$TMP/key"
gh repo deploy-key add "$TMP/key.pub" --repo bzzzzzz/homebrew-tap --allow-write --title grove-release
gh secret set HOMEBREW_TAP_DEPLOY_KEY --repo bzzzzzz/grove --env release < "$TMP/key"
rm -rf "$TMP"
```
