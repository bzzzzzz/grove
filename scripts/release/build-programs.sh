#!/usr/bin/env bash
# Builds `grove`, its extensions and `upheap` for release, with their web apps in them, and puts them in <out-dir>.
# This is the one list of the programs a release and Grove.app carry. Needs cargo and npm.
#
# Usage: build-programs.sh <out-dir> [<rust target>]
# Called by app/build-app.sh and .github/workflows/release.yml.
set -euo pipefail

if [ "$#" -lt 1 ] || [ "$#" -gt 2 ]; then
    echo "usage: $0 <out-dir> [<rust target>]" >&2
    exit 2
fi
mkdir -p "$1"
out=$(cd "$1" && pwd)
target=${2:-}
cd "$(dirname "${BASH_SOURCE[0]}")/../.."

# grove-browse, grove-classify, grove-home (whose web app is in grove-share too) and grove-upheap embed their web apps as they are in each one's web/dist when they are
# built, so the web apps come first. Their packages install at the root, an npm workspace.
npm ci --silent
for web in crates/browse/web crates/classify/web crates/home/web upheap/web; do
    (cd "$web" && npm run --silent build)
done

build=(cargo build --release --locked)
if [ -n "$target" ]; then build+=(--target "$target"); fi
"${build[@]}" -p grove -p grove-classify -p grove-telegram -p grove-browse -p grove-home -p grove-remote
(cd upheap && "${build[@]}" -p grove-upheap -p cli)

built=target/${target:+$target/}release
install -m 755 "$built"/{grove,grove-classify,grove-telegram,grove-browse,grove-home,grove-share,grove-remote} "$out/"
install -m 755 "upheap/$built"/{grove-upheap,upheap} "$out/"
