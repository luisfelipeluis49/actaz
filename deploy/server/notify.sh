#!/usr/bin/env bash
# Sends an e-mail when a service fails (actaz-alert@.service). The text holds no client data and no secret.
set -euo pipefail
unit=${1:?usage: notify.sh <service>}
echo "ActaZ: $unit failed" >&2
if [[ -z ${ALERT_EMAIL:-} || -z ${RESEND_API_KEY:-} || -z ${MAIL_FROM_ADDRESS:-} ]]; then
  echo "error: nobody was told, because ALERT_EMAIL, RESEND_API_KEY or MAIL_FROM_ADDRESS is not set" >&2
  exit 1
fi
host=$(hostname)
text="The service $unit on the server $host failed at $(date -u '+%d/%m/%Y %H:%M') UTC.

Look at the reason on the server:  sudo journalctl -u $unit -t backup.sh -n 50
Try again:                         sudo systemctl start $unit

Guide: docs/deploy.md, \"Backups and restore\"."
body=$(jq -n --arg from "$MAIL_FROM_ADDRESS" --arg to "$ALERT_EMAIL" --arg text "$text" \
  --arg subject "ActaZ: $unit failed on $host" '{from: $from, to: [$to], subject: $subject, text: $text}')
# The key goes through standard input: every user of the server can see arguments.
curl -fsS -m 30 --retry 5 --retry-all-errors -o /dev/null --config - -H 'Content-Type: application/json' \
  --data "$body" "${ALERT_API_URL:-https://api.resend.com}/emails" <<< "header = \"Authorization: Bearer $RESEND_API_KEY\""
echo "a notice was sent to ALERT_EMAIL"
