#!/bin/sh
# Runs `xtask hook <name>` for each Claude Code hook in .claude/settings.json (#120); a test
# in xtask/tests/hook_rust_skills.rs holds every hook there to it.
#
# Usage: hook.sh <name> [filter]. With a filter, the hook JSON on stdin must contain it, or
# the call passes through without running xtask. A permission rule in the settings' `if` does
# not see a heredoc's body, and #95's Python edits named their `.rs` path only there; the JSON
# carries the whole command.
#
# xtask is built first, quietly. When the build fails, as it does while an edit to xtask
# itself is half done, the binary from the last build that succeeded runs instead, so the
# hook does not fail on every edit made meanwhile. Only a missing binary fails the hook.
# The fallback has no test, as one would build a broken xtask: #120 checked it by hand.
set -u
cd "${CLAUDE_PROJECT_DIR:?}" || exit 1
input=$(cat)
if [ -n "${2-}" ]; then
  case "$input" in
    *"$2"*) ;;
    *) exit 0 ;;
  esac
fi
cargo build --quiet --package xtask 2>/dev/null
printf '%s' "$input" | "${CARGO_TARGET_DIR:-target}/debug/xtask" hook "$1"
