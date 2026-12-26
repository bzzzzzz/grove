#!/usr/bin/env bash
# Rust's version is in rust-toolchain.toml, for Cargo and editors, and in MODULE.bazel, which can't read it.
set -euo pipefail

toolchain=$(sed -n 's/^channel = "\(.*\)"$/\1/p' rust-toolchain.toml)
if ! grep -q "^    version = \"$toolchain\",\$" MODULE.bazel; then
    echo "MODULE.bazel doesn't have Rust $toolchain, the version in rust-toolchain.toml" >&2
    exit 1
fi
