#!/usr/bin/env bash
# Runs a web app's browser tests, against programs that Bazel built.
#
# Usage: e2e_test.sh <playwright> <folder of programs> <the server among them> <the browsers' folder> [<arguments>]
set -euo pipefail

playwright=$PWD/$1
programs=$(cd "$2" && pwd -P)
export E2E_SERVER_BINARY=$programs/$3
export GROVE_BIN=$programs/grove
PLAYWRIGHT_BROWSERS_PATH=$(cd "$4" && pwd -P)
export PLAYWRIGHT_BROWSERS_PATH
shift 4

export HOME=$TEST_TMPDIR/home
mkdir -p "$HOME"
# As many workers as `cpu:4` in web.bzl reserves, so that shards at once aren't more than the machine carries.
arguments=(test "--workers=4" "--output=${TEST_UNDECLARED_OUTPUTS_DIR:-$TEST_TMPDIR}/results" --reporter=list)
if [ -n "${TESTBRIDGE_TEST_ONLY:-}" ]; then arguments+=("--grep=$TESTBRIDGE_TEST_ONLY"); fi
if [ -n "${TEST_SHARD_STATUS_FILE:-}" ]; then
    touch "$TEST_SHARD_STATUS_FILE"
    arguments+=("--shard=$((TEST_SHARD_INDEX + 1))/$TEST_TOTAL_SHARDS")
fi

# rules_js runs a program from the folder of what is built.
export BAZEL_BINDIR=.
exec "$playwright" "${arguments[@]}" "$@"
