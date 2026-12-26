#!/usr/bin/env bash
# Puts the programs in <programs-dir> into the Grove.app that is in <bundle.zip>, signs all of it ad hoc, and packs it as
# <out.zip>.
#
# Usage: assemble.sh <bundle.zip> <programs-dir> <out.zip>
# Called by //app:app, and by .github/workflows/release.yml, where the programs come from Linux.
set -euo pipefail

if [ "$#" -ne 3 ]; then
    echo "usage: $0 <bundle.zip> <programs-dir> <out.zip>" >&2
    exit 2
fi
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

ditto -x -k "$1" "$work"
app=$work/Grove.app
helpers=$app/Contents/Helpers
mkdir "$helpers"
cp "$2"/* "$helpers/"
chmod 755 "$helpers"/*
for signed in "$helpers"/* "$app"; do
    runtime=()
    # A worker holds its token in the memory of `upheap`, which the hardened runtime keeps other programs from reading.
    if [ "$signed" = "$helpers/upheap" ]; then runtime=(--options runtime); fi
    codesign --force "${runtime[@]+"${runtime[@]}"}" --sign - "$signed"
done
codesign --verify --deep --strict "$app"
ditto -c -k --keepParent "$app" "$3"
