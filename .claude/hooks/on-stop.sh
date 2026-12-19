#!/usr/bin/env bash
# Stop hook: in cloud sessions only, run the fast checks before Claude finishes.
# Exit 2 sends the failure back to Claude; after 3 failed tries we let it stop.
[ "$CLAUDE_CODE_REMOTE" = "true" ] || exit 0

cd "${CLAUDE_PROJECT_DIR:-.}" || exit 0

TRIES_FILE=/tmp/check.tries
LOG=/tmp/check.log
tries=$(cat "$TRIES_FILE" 2>/dev/null || echo 0)

if bash scripts/check.sh >"$LOG" 2>&1; then
    rm -f "$TRIES_FILE"
    exit 0
fi

tries=$((tries + 1))
if [ "$tries" -ge 3 ]; then
    rm -f "$TRIES_FILE"
    exit 0
fi
echo "$tries" >"$TRIES_FILE"

tail -n 40 "$LOG" >&2
echo "scripts/check.sh failed (attempt $tries/3). Fix the failures above and try again." 
exit 2
