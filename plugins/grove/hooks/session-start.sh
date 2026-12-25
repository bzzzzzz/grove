#!/bin/sh
# Prints rules/grove.md and the person's graphs as session context, when grove is there and a graph may be read.
# Otherwise it prints nothing and succeeds: a session is never held up or told of a tool that isn't set up.
set -u

# An agent that an extension or Upheap runs has its own brief, and nobody watching what it reads.
[ -z "${GROVE_EXTENSION:-}${UPHEAP_RUN:-}" ] || exit 0
command -v grove >/dev/null 2>&1 || exit 0

# A grove from before --folders fails here too, and lacks the guide that the rules send the agent to.
graphs=$(grove graphs --folders 2>/dev/null) || exit 0

# Neither key is there for a graph that can't be used, or that only a local model may read.
case $graphs in
  *'"folders": ['* | *'"server": "'*) ;;
  *) exit 0 ;;
esac

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd) || exit 0
cat "$root/rules/grove.md" || exit 0
printf '\n%s\n' "$graphs"
