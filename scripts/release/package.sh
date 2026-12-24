#!/usr/bin/env bash
# Packs the programs in <programs-dir> into <out-dir>/grove-<target>.tar.gz, with the licences and the README beside
# them and no enclosing folder: `grove` finds its extensions in its own folder, so they stay together.
#
# Usage: package.sh <target> <programs-dir> <out-dir>
# Called by .github/workflows/release.yml.
set -euo pipefail

if [ "$#" -ne 3 ]; then
    echo "usage: $0 <target> <programs-dir> <out-dir>" >&2
    exit 2
fi
root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT

cp "$2"/* "$root"/{LICENSE-MIT,LICENSE-APACHE,README.md} "$stage/"
mkdir -p "$3"
tar -czf "$3/grove-$1.tar.gz" -C "$stage" .
