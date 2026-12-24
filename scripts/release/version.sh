#!/usr/bin/env bash
# Prints the version of a release: the one in [workspace.package] of the root Cargo.toml.
set -euo pipefail
sed -n '/^\[workspace\.package\]/,/^\[workspace\.dep/s/^version = "\(.*\)"$/\1/p' \
    "$(dirname "${BASH_SOURCE[0]}")/../../Cargo.toml"
