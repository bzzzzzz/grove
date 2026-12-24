#!/usr/bin/env bash
# Prints the Homebrew cask of a release: packaging/homebrew/grove.rb with the version and the app archive's SHA-256.
#
# Usage: render-cask.sh <version> <sha256>
# Called by .github/workflows/release.yml.
set -euo pipefail

if ! [[ ${1:-} =~ ^[0-9]+\.[0-9]+\.[0-9]+$ && ${2:-} =~ ^[0-9a-f]{64}$ ]]; then
    echo "usage: $0 <version, as 1.2.3> <sha256, 64 lowercase hex characters>" >&2
    exit 2
fi
sed -e '/^#/d' -e "s/@VERSION@/$1/" -e "s/@SHA256@/$2/" \
    "$(dirname "${BASH_SOURCE[0]}")/../../packaging/homebrew/grove.rb"
