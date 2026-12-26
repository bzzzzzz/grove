#!/usr/bin/env bash
# Runs a Rust test as `cargo test` would, in the environment that `grove_testing` (crates/testing) reads.
#
# Usage: cargo_test.sh <test binary> <folder of programs, or -> [<libtest arguments>]
set -euo pipefail

runfiles=$PWD
binary=$PWD/$1
if [ "$2" != - ]; then
    # Its real path, as a program compares its own with it.
    GROVE_TEST_PROGRAMS=$(cd "$2" && pwd -P)
    export GROVE_TEST_PROGRAMS
fi
shift 2

# The test's files are links to files that can't be written, and some tests read a folder as a person's graph or copy it.
# So they get a copy, of source files only: what is built is large, and none of it is read by its path here.
GROVE_TEST_ROOT=$TEST_TMPDIR/repository
export GROVE_TEST_ROOT
mkdir -p "$GROVE_TEST_ROOT" "$TEST_TMPDIR/home" "$TEST_TMPDIR/t"
(cd "$runfiles" && find . -type l ! -path './external/*' -print0 | while IFS= read -r -d '' file; do
    case $(readlink "$file") in
        */bazel-out/*) continue ;;
    esac
    [ -f "$file" ] || continue
    mkdir -p "$GROVE_TEST_ROOT/$(dirname "$file")"
    cp -L "$file" "$GROVE_TEST_ROOT/$file"
done)
chmod -R u+w "$GROVE_TEST_ROOT"

export HOME=$TEST_TMPDIR/home
# A socket's path has to be short, and Bazel's folders aren't.
TMPDIR=$(mktemp -d /tmp/grove-test.XXXXXX)
export TMPDIR
trap 'chmod -R u+w "$TMPDIR" 2>/dev/null; rm -rf "$TMPDIR"' EXIT

arguments=("$@")
if [ -n "${TESTBRIDGE_TEST_ONLY:-}" ]; then arguments+=("$TESTBRIDGE_TEST_ONLY"); fi
shards=${TEST_TOTAL_SHARDS:-1}
shard=${TEST_SHARD_INDEX:-0}
if [ -n "${TEST_SHARD_STATUS_FILE:-}" ]; then touch "$TEST_SHARD_STATUS_FILE"; fi
# `#[gtest]` reads these too, and a test it takes for another shard's or filtered out passes without having run.
unset TESTBRIDGE_TEST_ONLY {,G}TEST_TOTAL_SHARDS {,G}TEST_SHARD_INDEX {,G}TEST_SHARD_STATUS_FILE
if [ "$shards" -gt 1 ]; then
    mine=()
    while IFS= read -r test; do mine+=("$test"); done < <(
        "$binary" ${arguments[@]+"${arguments[@]}"} --list --format terse | sed -n 's/: test$//p' |
            awk -v n="$shards" -v i="$shard" 'NR % n == i'
    )
    # None are left for it: without names all would run.
    if [ ${#mine[@]} -eq 0 ]; then exit 0; fi
    arguments=(--exact "${mine[@]}")
fi

"$binary" ${arguments[@]+"${arguments[@]}"}
