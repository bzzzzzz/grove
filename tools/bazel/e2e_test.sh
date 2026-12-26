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
# A worker is a browser and servers, which take two processors, or tests run out of time. At most the four of web.bzl's
# `cpu:4`, so that shards at once aren't more than the machine carries.
processors=$(getconf _NPROCESSORS_ONLN)
workers=$((processors / 2))
workers=$((workers < 1 ? 1 : workers > 4 ? 4 : workers))
arguments=(test "--workers=$workers" "--output=${TEST_UNDECLARED_OUTPUTS_DIR:-$TEST_TMPDIR}/results" --reporter=list)
if [ -n "${TESTBRIDGE_TEST_ONLY:-}" ]; then arguments+=("--grep=$TESTBRIDGE_TEST_ONLY"); fi
if [ -n "${TEST_SHARD_STATUS_FILE:-}" ]; then
    touch "$TEST_SHARD_STATUS_FILE"
    arguments+=("--shard=$((TEST_SHARD_INDEX + 1))/$TEST_TOTAL_SHARDS")
fi

# rules_js runs a program from the folder of what is built.
export BAZEL_BINDIR=.
exec "$playwright" "${arguments[@]}" "$@"
