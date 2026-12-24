# Releasing Grove

For whoever cuts a release. [`release.yml`](../../.github/workflows/release.yml) builds one when a tag `vX.Y.Z` is
pushed:

| File of the release | What is in it |
| --- | --- |
| `Grove.app-aarch64-apple-darwin.zip` | Grove.app, with all the programs in it. The Homebrew cask installs this one |
| `grove-aarch64-apple-darwin.tar.gz` | The programs alone, for Apple silicon Macs |
| `grove-x86_64-unknown-linux-musl.tar.gz`, `grove-aarch64-unknown-linux-musl.tar.gz` | The same programs for Linux, static, so they run on every distribution |
| `SHA256SUMS` | The checksums of the others |

The programs are `grove`, its extensions and `upheap`; [`build-programs.sh`](../../scripts/release/build-programs.sh) has
the list. A pull request that changes how a release is built runs the workflow too, up to installing the cask, and
publishes nothing.

## Cut a release

1. Set `version` in `[workspace.package]` of the root `Cargo.toml`, run `cargo update -w` there and in `upheap/`, and merge
   that to main. Upheap keeps a version of its own.
2. Tag it: `git fetch origin && git tag vX.Y.Z origin/main && git push origin vX.Y.Z`.
3. When the release is published, the run waits for the owner to approve the `tap` job, which updates the cask in
   [homebrew-tap](https://github.com/bzzzzzz/homebrew-tap). Check the tag and the commit first: a cask runs code on every
   Mac that upgrades.

If a job fails for a passing reason, run the failed jobs again. A published release isn't replaced: fix it on main and
release the next version.

## Why it is so

- **A cask, not a formula:** Homebrew's formulas are built from source, and its casks install what is built.
- **Not notarized:** that needs an Apple Developer ID. The app is signed ad hoc, and the cask clears the quarantine flag,
  without which macOS would refuse to open it.
- **`upheap` isn't linked by the cask:** the cask `upheap` links that name, and Homebrew refuses two that do.
- **No Intel Macs,** and macOS 14 or later, which the app needs.

## One-time setup

The `release` environment holds the key that can write to the tap. It admits only `v*` tags, and only once the owner
approves, so a pushed branch can't read the key.

```sh
OWNER_ID=$(gh api user --jq .id)
gh api -X PUT repos/bzzzzzz/grove/environments/release --input - <<JSON
{"reviewers": [{"type": "User", "id": $OWNER_ID}], "prevent_self_review": false,
 "deployment_branch_policy": {"protected_branches": false, "custom_branch_policies": true}}
JSON
gh api -X POST repos/bzzzzzz/grove/environments/release/deployment-branch-policies -f name='v*' -f type=tag
TMP=$(mktemp -d)
ssh-keygen -t ed25519 -N '' -C grove-release -f "$TMP/key"
gh repo deploy-key add "$TMP/key.pub" --repo bzzzzzz/homebrew-tap --allow-write --title grove-release
gh secret set HOMEBREW_TAP_DEPLOY_KEY --repo bzzzzzz/grove --env release < "$TMP/key"
rm -rf "$TMP"
```
