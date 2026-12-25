#!/bin/sh
# Prints rules/upheap.md and the person's heaps as session context, when upheap is there, signed in and its server
# answers. Otherwise it prints nothing and succeeds: a session is never held up or told of a tool it can't use.
set -u

# An agent that Upheap or an extension of Grove runs has its own brief.
[ -z "${UPHEAP_RUN:-}${UPHEAP_REVIEW:-}${GROVE_EXTENSION:-}" ] || exit 0
command -v upheap >/dev/null 2>&1 || exit 0

heaps=$(upheap heap list 2>/dev/null) || exit 0
[ -n "$heaps" ] || exit 0

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd) || exit 0
rules=$(cat "$root/rules/upheap.md") || exit 0

told() {
  printf '%s\n\n%s\n' "$rules" "$heaps"
}

# Claude Code takes plain text. Copilot CLI drops it, and reads only JSON.
if [ -n "${COPILOT_PLUGIN_ROOT:-}" ]; then
  escaped=$(told | LC_ALL=C tr '\t' ' ' | LC_ALL=C tr -d '\000-\011\013-\037' |
    LC_ALL=C awk '{ gsub(/\\/, "\\\\"); gsub(/"/, "\\\""); printf "%s\\n", $0 }')
  printf '{"additionalContext":"%s"}\n' "$escaped"
else
  told
fi
