#!/usr/bin/env bash
# Refuses an environment that ActaZ must not run with in production. Reads the variables of its own process, so it sees
# exactly what the service sees. Names every problem and never prints a value.
#
# check-env.sh                  check the environment (ExecStartPre of the services)
# check-env.sh --names <file>   warn about names in <file> that actaz.env.template does not know (a typing mistake)
set -euo pipefail

problems=()
bad() { problems+=("$1"); }
warn() { echo "check-env: warning: $*" >&2; }
is_set() { [[ -n ${!1:-} ]]; }
require() { is_set "$1" || bad "$1 is missing: $2"; }
# Both or none.
pair() {
  if is_set "$1" && ! is_set "$2"; then bad "$2 is missing, but $1 is set"; fi
  if is_set "$2" && ! is_set "$1"; then bad "$1 is missing, but $2 is set"; fi
}

check_names() {
  local file=$1 template name
  template=$(dirname "$0")/actaz.env.template
  while read -r name; do
    grep -qE "^#? ?$name=" "$template" || warn "$name is not a variable that ActaZ knows; is it a typing mistake?"
  done < <(sed -nE 's/^([A-Za-z_][A-Za-z0-9_]*)=.*/\1/p' "$file")
  if grep -vqE '^([A-Za-z_][A-Za-z0-9_]*=.*|[#;].*|[[:space:]]*)$' "$file"; then
    warn "a line is not NAME=value; it is ignored"
  fi
}

check_app() {
  [[ ${APP_ENV:-} == production ]] || bad "APP_ENV must be exactly \`production\`"
  [[ ${APP_DEBUG:-false} == false ]] || bad "APP_DEBUG must be \`false\`: error pages would show client data"
  require APP_NAME "the name in e-mails; without it they say \`Laravel\`"
  check_key
  local url='^https://([a-z0-9-]+\.)+[a-z][a-z0-9-]*/?$'
  [[ ${APP_URL:-} =~ $url ]] || bad "APP_URL must be https:// and a host name in lowercase, without port or path"
  [[ ${LARAVEL_CLOUD:-false} == false ]] || bad "LARAVEL_CLOUD must not be set: ActaZ would listen on every address"
  case ${LOG_LEVEL:-info}${RUST_LOG:-} in *debug* | *trace*) warn "the log level writes more than production needs" ;; esac
}

check_key() {
  local bytes=0 kinds=0
  require APP_KEY "\`base64:\` and 32 random bytes"
  is_set APP_KEY || return 0
  if [[ $APP_KEY == base64:* ]]; then
    bytes=$(base64 -d 2> /dev/null <<< "${APP_KEY#base64:}" | wc -c) || bytes=0
    kinds=$(base64 -d 2> /dev/null <<< "${APP_KEY#base64:}" | od -An -v -tx1 -w1 | sort -u | wc -l) || kinds=0
  fi
  [[ $bytes == 32 ]] || bad "APP_KEY must be \`base64:\` and 32 bytes"
  ((bytes != 32 || kinds > 8)) || bad "APP_KEY is not random"
}

check_server() {
  case ${SERVER_HOST:-127.0.0.1} in
    127.0.0.1 | ::1 | localhost) ;;
    *) bad "SERVER_HOST must be 127.0.0.1: only the proxy may reach ActaZ" ;;
  esac
  [[ ${SERVER_PORT:-8000} == 8000 ]] || bad "SERVER_PORT must be 8000, the port that the proxy and the deploy use"
  local idle=${SERVER_IDLE_TIMEOUT:-75}
  [[ $idle == 0 || ( $idle =~ ^[0-9]+$ && $idle -ge 75 ) ]] ||
    bad "SERVER_IDLE_TIMEOUT must stay above the 60 seconds of the proxy; remove it"
  require TRUSTED_PROXIES "\`127.0.0.1,::1\` for the proxy on this server"
  [[ ${TRUSTED_PROXIES:-} != *\** ]] || bad "TRUSTED_PROXIES must not trust everybody"
  [[ ,${TRUSTED_PROXIES:-127.0.0.1}, == *,127.0.0.1,* ]] || bad "TRUSTED_PROXIES must contain 127.0.0.1"
}

check_database() {
  require DATABASE_URL "the address of the database"
  is_set DATABASE_URL || return 0
  [[ $DATABASE_URL =~ ^postgres(ql)?:// ]] || bad "DATABASE_URL must start with postgres://"
  [[ ! $DATABASE_URL =~ ^postgres(ql)?://postgres[:@] ]] || bad "DATABASE_URL uses the superuser \`postgres\`"
  if [[ ! $DATABASE_URL =~ (@localhost[:/]|@127\.0\.0\.1[:/]|host=/|host=%2F) ]]; then
    [[ $DATABASE_URL =~ sslmode=(require|verify-ca|verify-full) ]] ||
      bad "DATABASE_URL names another server, so it needs sslmode=require or stricter"
  fi
}

check_shared_state() {
  [[ ${CACHE_STORE:-} == database ]] ||
    bad "CACHE_STORE must be \`database\`: with \`memory\` the processes do not see each other's locks and limits"
  [[ ${QUEUE_CONNECTION:-database} == database ]] || bad "QUEUE_CONNECTION must be \`database\`"
  [[ ${SESSION_DRIVER:-database} == database ]] || bad "SESSION_DRIVER must stay unset: a logout would not end the session"
  local name
  for name in SESSION_ENCRYPT SESSION_SECURE_COOKIE SESSION_HTTP_ONLY; do
    [[ ${!name:-true} == true ]] || bad "$name must stay unset"
  done
  for name in SESSION_TABLE SESSION_CONNECTION SESSION_DOMAIN; do
    ! is_set "$name" || bad "$name must stay unset"
  done
}

check_mail() {
  [[ ${MAIL_MAILER:-} == resend ]] ||
    bad "MAIL_MAILER must be \`resend\`: \`log\` delivers nothing and writes secret links to the log"
  require RESEND_API_KEY "without it every e-mail fails"
  local address='^[^@[:space:]]+@([A-Za-z0-9-]+\.)+[A-Za-z]{2,}$'
  [[ ${MAIL_FROM_ADDRESS:-} =~ $address && ${MAIL_FROM_ADDRESS:-} != *@example.* ]] ||
    bad "MAIL_FROM_ADDRESS must be an address of a domain that the mail service has verified"
}

check_files() {
  local disk driver bucket on_disk=0 on_s3=0
  for disk in VAULT PUBLIC_SITE_ASSETS FILING_PROOFS CASE_EXPENSE_RECEIPTS; do
    driver=${disk}_STORAGE_DRIVER bucket=${disk}_S3_BUCKET
    if [[ ${!driver:-local} == s3 ]]; then
      on_s3=1
      require "$bucket" "$driver is \`s3\`"
    else
      on_disk=1
    fi
  done
  if ((on_s3)); then
    warn "files in object storage are not part of the backup of this server; give the bucket a soft delete of at least 30 days"
    for disk in AWS_DEFAULT_REGION AWS_ACCESS_KEY_ID AWS_SECRET_ACCESS_KEY AWS_ENDPOINT; do
      require "$disk" "files are kept in object storage"
    done
  fi
  if ((on_disk)) && [[ ${DURABLE_FILES_ON_LOCAL_DISK:-} != accepted ]]; then
    bad "DURABLE_FILES_ON_LOCAL_DISK must be \`accepted\` while files are kept on this server"
  fi
}

# Meta ends every version of its Graph API. A warning from 60 days before, so that nobody has to remember the date.
# Dates read on 2026-12-25; the default is the one of src/config/services.rs. docs/deploy.md, "WhatsApp".
check_graph_version() {
  local url=${WHATSAPP_GRAPH_BASE_URL:-https://graph.facebook.com/v25.0} version end today left
  url=${url%/}
  version=${url##*/}
  case $version in
    v21.0) end=2027-01-21 ;;
    v22.0) end=2027-05-20 ;;
    v23.0) end=2027-10-08 ;;
    v24.0) end=2028-02-18 ;;
    v25.0) end=2028-07-29 ;;
    *)
      warn "the end date of the Graph API version in WHATSAPP_GRAPH_BASE_URL is not known here"
      return 0
      ;;
  esac
  today=${CHECK_ENV_TODAY:-$(date -u +%F)}
  left=$((($(date -u -d "$end" +%s) - $(date -u -d "$today" +%s)) / 86400))
  if ((left <= 0)); then
    warn "Meta ended Graph API $version on $end: move WhatsApp to a newer version now (docs/deploy.md, \"WhatsApp\")"
  elif ((left <= 60)); then
    warn "Meta ends Graph API $version on $end, in $left days (docs/deploy.md, \"WhatsApp\")"
  fi
}

check_services() {
  pair PDF_SERVICE_URL PDF_SERVICE_TOKEN
  if is_set PDF_SERVICE_URL; then
    [[ $PDF_SERVICE_URL =~ ^(https://|http://(127\.0\.0\.1|localhost)[:/]) ]] || bad "PDF_SERVICE_URL must be https"
  else
    warn "PDF_SERVICE_URL is not set: invoices and drafts cannot be made as PDF"
  fi
  pair MICROSOFT_CLIENT_ID MICROSOFT_CLIENT_SECRET
  if is_set GEMINI_API_KEY && [[ ${GEMINI_PAID_SERVICES:-} != true ]]; then
    bad "GEMINI_PAID_SERVICES must be \`true\` with GEMINI_API_KEY: only the paid terms protect client data"
  fi
  case ${WHATSAPP_PROVIDER:-fake} in
    meta)
      require WHATSAPP_APP_SECRET "WHATSAPP_PROVIDER is \`meta\`"
      check_graph_version
      ;;
    fake) warn "WHATSAPP_PROVIDER is not \`meta\`: WhatsApp delivers nothing" ;;
    *) bad "WHATSAPP_PROVIDER must be \`meta\` or unset" ;;
  esac
  [[ ${DJEN_CADERNO_ENABLED:-false} == false ]] || bad "DJEN_CADERNO_ENABLED must stay off (docs/adr/0013, #81)"
  [[ ${PJE_MNI_HOMOLOGATION_ENABLED:-false} == false ]] || bad "PJE_MNI_HOMOLOGATION_ENABLED is only for test servers"
}

check_placeholders() {
  local name
  while read -r name; do
    case ${!name} in
      *CHANGE-ME* | *CHANGE_ME* | *changeme* | '<'*'>') bad "$name still has a placeholder" ;;
    esac
  done < <(sed -nE 's/^#? ?([A-Z][A-Z0-9_]*)=.*/\1/p' "$(dirname "$0")/actaz.env.template" |
    while read -r name; do if [[ -n ${!name:-} ]]; then echo "$name"; fi; done)
}

if [[ ${1:-} == --names ]]; then
  check_names "${2:?usage: check-env.sh --names <file>}"
  exit 0
fi
check_app
check_server
check_database
check_shared_state
check_mail
check_files
check_services
check_placeholders
if ((${#problems[@]})); then
  echo "check-env: ActaZ does not start. Correct /etc/actaz/actaz.env (docs/deploy.md, \"Environment\"):" >&2
  printf '  - %s\n' "${problems[@]}" >&2
  exit 1
fi
echo "check-env: ok"
