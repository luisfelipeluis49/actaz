#!/usr/bin/env bash
# Tests check-env.sh: a good environment passes, and each unsafe or missing value is refused by name.
set -euo pipefail
cd "$(dirname "$(readlink -f "$0")")"
key="base64:$(head -c 32 /dev/urandom | base64)"
good=(APP_NAME=ActaZ APP_ENV=production APP_DEBUG=false "APP_KEY=$key" APP_URL=https://erp.actaz.test
  "DATABASE_URL=postgres://actaz@localhost/actaz?host=/var/run/postgresql" "TRUSTED_PROXIES=127.0.0.1,::1"
  CACHE_STORE=database QUEUE_CONNECTION=database MAIL_MAILER=resend RESEND_API_KEY=re_test
  MAIL_FROM_ADDRESS=nao-responda@actaz.test DURABLE_FILES_ON_LOCAL_DISK=accepted INERTIA_SSR=true)
failed=0 count=0

check() { env -i "PATH=$PATH" "${good[@]}" "$@" ./check-env.sh 2>&1; }

passes() {
  local output
  count=$((count + 1))
  if ! output=$(check "$@"); then
    echo "FAIL: refused ${*:-the good environment}: $output"
    failed=1
  fi
}

# The first argument is a part of the warning, the others are the changes.
warns() {
  local text=$1 output; shift
  count=$((count + 1))
  if ! output=$(check "$@") || ! grep -qF "$text" <<< "$output"; then
    echo "FAIL: $* does not warn \"$text\": $output"
    failed=1
  fi
}

silent() {
  local output
  count=$((count + 1))
  if ! output=$(check "$@") || grep -qF "Graph API" <<< "$output"; then
    echo "FAIL: $* warns about the Graph API or is refused: $output"
    failed=1
  fi
}

# The first argument is the name that the message must hold, the others are the changes.
refuses() {
  local name=$1 output; shift
  count=$((count + 1))
  if output=$(check "$@"); then
    echo "FAIL: accepted $*"
    failed=1
  elif ! grep -q "^  - $name " <<< "$output"; then
    echo "FAIL: $* is refused without naming $name: $output"
    failed=1
  elif grep -qF "${key#base64:}" <<< "$output"; then
    echo "FAIL: the message shows a secret"
    failed=1
  fi
}

passes
for name in APP_NAME APP_ENV APP_KEY APP_URL DATABASE_URL TRUSTED_PROXIES CACHE_STORE MAIL_MAILER RESEND_API_KEY \
  MAIL_FROM_ADDRESS DURABLE_FILES_ON_LOCAL_DISK; do
  refuses "$name" "$name="
done
refuses APP_ENV APP_ENV=prod
refuses APP_ENV APP_ENV=local
refuses APP_DEBUG APP_DEBUG=true
refuses APP_KEY APP_KEY=secret
refuses APP_KEY "APP_KEY=base64:$(head -c 16 /dev/urandom | base64)"
refuses APP_KEY "APP_KEY=base64:$(head -c 32 /dev/zero | base64)"
for url in http://erp.actaz.test https://ERP.actaz.test https://erp.actaz.test:8443 https://erp.actaz.test/erp https://localhost; do
  refuses APP_URL "APP_URL=$url"
done
refuses LARAVEL_CLOUD LARAVEL_CLOUD=true
refuses SERVER_HOST SERVER_HOST=0.0.0.0
refuses SERVER_PORT SERVER_PORT=9000
refuses SERVER_IDLE_TIMEOUT SERVER_IDLE_TIMEOUT=30
refuses TRUSTED_PROXIES 'TRUSTED_PROXIES=*'
refuses TRUSTED_PROXIES TRUSTED_PROXIES=10.0.0.1
refuses DATABASE_URL DATABASE_URL=mysql://actaz@localhost/actaz
refuses DATABASE_URL 'DATABASE_URL=postgres://postgres@localhost/actaz?host=/var/run/postgresql'
refuses DATABASE_URL DATABASE_URL=postgres://actaz:x@db.actaz.test/actaz
passes 'DATABASE_URL=postgres://actaz:x@db.actaz.test/actaz?sslmode=verify-full'
refuses CACHE_STORE CACHE_STORE=memory
refuses QUEUE_CONNECTION QUEUE_CONNECTION=sync
for driver in cookie file memory; do refuses SESSION_DRIVER "SESSION_DRIVER=$driver"; done
refuses SESSION_ENCRYPT SESSION_ENCRYPT=false
refuses SESSION_SECURE_COOKIE SESSION_SECURE_COOKIE=false
refuses SESSION_DOMAIN SESSION_DOMAIN=.actaz.test
refuses MAIL_MAILER MAIL_MAILER=log
refuses MAIL_FROM_ADDRESS MAIL_FROM_ADDRESS=hello@example.com
refuses VAULT_S3_BUCKET VAULT_STORAGE_DRIVER=s3
refuses AWS_ENDPOINT VAULT_STORAGE_DRIVER=s3 VAULT_S3_BUCKET=vault
refuses DURABLE_FILES_ON_LOCAL_DISK VAULT_STORAGE_DRIVER=s3 DURABLE_FILES_ON_LOCAL_DISK=true
refuses PDF_SERVICE_TOKEN PDF_SERVICE_URL=https://pdf.actaz.test
refuses PDF_SERVICE_URL PDF_SERVICE_TOKEN=token
refuses PDF_SERVICE_URL PDF_SERVICE_URL=http://pdf.actaz.test PDF_SERVICE_TOKEN=token
passes PDF_SERVICE_URL=https://pdf.actaz.test PDF_SERVICE_TOKEN=token
refuses MICROSOFT_CLIENT_SECRET MICROSOFT_CLIENT_ID=id
refuses GEMINI_PAID_SERVICES GEMINI_API_KEY=key
passes GEMINI_API_KEY=key GEMINI_PAID_SERVICES=true
refuses WHATSAPP_APP_SECRET WHATSAPP_PROVIDER=meta
refuses WHATSAPP_PROVIDER WHATSAPP_PROVIDER=other
meta=(WHATSAPP_PROVIDER=meta WHATSAPP_APP_SECRET=secret)
silent "${meta[@]}" CHECK_ENV_TODAY=2028-05-29
warns "v25.0 on 2028-07-29, in 60 days" "${meta[@]}" CHECK_ENV_TODAY=2028-05-30
warns "ended Graph API v25.0" "${meta[@]}" CHECK_ENV_TODAY=2028-07-29
warns "v21.0 on 2027-01-21, in 27 days" "${meta[@]}" CHECK_ENV_TODAY=2026-12-25 \
  WHATSAPP_GRAPH_BASE_URL=https://graph.facebook.com/v21.0/
warns "is not known here" "${meta[@]}" WHATSAPP_GRAPH_BASE_URL=https://graph.facebook.com/v99.0
silent CHECK_ENV_TODAY=2028-07-29  # without `meta`, ActaZ calls nothing

# The default version is the one of the app, and its end date is known here.
count=$((count + 1))
default=$(grep -oE 'WHATSAPP_GRAPH_BASE_URL", default = "[^"]+' ../../src/config/services.rs | sed 's/.*"//')
if ! grep -qF "WHATSAPP_GRAPH_BASE_URL:-$default}" check-env.sh || ! grep -qF "${default##*/}) end=" check-env.sh; then
  echo "FAIL: check-env.sh does not know the default Graph API version, $default"
  failed=1
fi

refuses DJEN_CADERNO_ENABLED DJEN_CADERNO_ENABLED=true
refuses PJE_MNI_HOMOLOGATION_ENABLED PJE_MNI_HOMOLOGATION_ENABLED=true
refuses RESEND_API_KEY RESEND_API_KEY=CHANGE-ME

# Every variable that the app reads is in the template, so nobody has to search the code.
count=$((count + 1))
while read -r name; do
  case $name in ACTAZ_DEFAULT_FIRM_SLUG | SESSION_DRIVER | SESSION_ENCRYPT) continue ;; esac  # only for development
  grep -qE "^#? ?$name=" actaz.env.template || { echo "FAIL: $name is not in actaz.env.template"; failed=1; }
done < <(grep -rhoE '(#\[env\(|env\.get(::<[A-Za-z]+>)?\(|env::var\(|_var: |s3_disk_from_env\(env, |^ +)"[A-Z][A-Z0-9_]+"' \
  ../../src/config ../../src/services/court_filing | grep -oE '[A-Z][A-Z0-9]*(_[A-Z0-9]+)+' | sort -u)

((failed == 0)) || exit 1
echo "check-env: $count tests passed"
