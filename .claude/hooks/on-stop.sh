#!/usr/bin/env bash
# Stop hook: in cloud sessions only, run the fast checks before Claude finishes.
# Exit 2 sends the failure back to Claude; after 3 failed retries we let it stop.
[ "$CLAUDE_CODE_REMOTE" = "true" ] || exit 0

cd "${CLAUDE_PROJECT_DIR:-.}" || exit 2

TRIES_FILE=/tmp/check.tries
LOG=/tmp/check.log

if bash scripts/check.sh >"$LOG" 2>&1 < /dev/null; then
    rm -f "$TRIES_FILE"
    exit 0
fi

echo try >>"$TRIES_FILE"
if [ "$(wc -l <"$TRIES_FILE")" -gt 3 ]; then
    rm -f "$TRIES_FILE"
    echo '{"systemMessage": "scripts/check.sh is still failing after three tries"}'
    exit 0
fi

echo "scripts/check.sh failed:" >&2
tail -n 80 "$LOG" | tail -c 8000 >&2
echo "If a check is wrong or you can't reach something, don't work around it. Say what's blocking you." >&2
echo "Checks failed"
exit 2
