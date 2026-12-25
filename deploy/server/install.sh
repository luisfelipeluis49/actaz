#!/usr/bin/env bash
# Prepares one Debian (12, 13) or Ubuntu (24.04) server for ActaZ (docs/deploy.md, "A new server"). Run it as root
# from an unpacked release: `sudo deploy/server/install.sh`. It can run again at any time, also to install newer server
# files: it keeps the environment files, the keys, the database and the hosts.
set -euo pipefail
source_dir=$(dirname "$(readlink -f "$0")")
# shellcheck source=deploy/server/lib.sh
source "$source_dir/lib.sh"

PG=18
CADDY_KEY=65760C51EDEA2017CEA2CA15155B6D79CA56EA34
export DEBIAN_FRONTEND=noninteractive

check_system() {
  need_root
  # shellcheck source=/dev/null
  source /etc/os-release
  # Older ones bring a restic that cannot read the backups of the newer ones.
  case $ID in
    debian) dpkg --compare-versions "${VERSION_ID:-0}" ge 12 || die "Debian 12 or newer is needed" ;;
    ubuntu) dpkg --compare-versions "$VERSION_ID" ge 24.04 || die "Ubuntu 24.04 or newer is needed" ;;
    *) die "this script knows only Debian and Ubuntu" ;;
  esac
  [[ $(uname -m) == x86_64 ]] || die "releases are built for x86_64 only"
  [[ -d /run/systemd/system ]] || die "systemd does not run here"
  MEMORY=$(awk '/^MemTotal/ { print int($2 / 1024) }' /proc/meminfo)
  ((MEMORY >= 1800)) || die "ActaZ needs 2 GB of memory; this server has $MEMORY MB"
  (($(df -Pm / | awk 'NR == 2 { print $4 }') >= 6000)) || warn "less than 6 GB of disk are free"
}

apt_install() { apt-get install -y -qq --no-install-recommends "$@" > /dev/null; }

install_packages() {
  say "packages"
  apt-get update -qq
  apt_install ca-certificates curl gnupg jq openssl python3-cryptography restic ufw unattended-upgrades zstd \
    postgresql-common
  # PostgreSQL 18 with pgvector, the versions that the tests of ActaZ use, from the project's own repository.
  local pg_key=/usr/share/postgresql-common/pgdg/apt.postgresql.org.asc
  [[ -f $pg_key ]] || die "postgresql-common brings no key of apt.postgresql.org"
  echo "deb [signed-by=$pg_key] https://apt.postgresql.org/pub/repos/apt $VERSION_CODENAME-pgdg main" \
    > /etc/apt/sources.list.d/pgdg.list
  add_caddy_repository
  apt-get update -qq
  apt_install "postgresql-$PG" "postgresql-$PG-pgvector" caddy
}

# The Caddy of the distribution is years old. This key is checked against the fingerprint that the project publishes.
add_caddy_repository() {
  local key found
  key=$(mktemp)
  curl -fsSL -m 60 --retry 3 https://dl.cloudsmith.io/public/caddy/stable/gpg.key -o "$key"
  found=$(gpg --batch --show-keys --with-colons "$key" 2> /dev/null | awk -F: '/^fpr/ { print $10; exit }')
  [[ $found == "$CADDY_KEY" ]] || die "the key of the Caddy repository is not the expected one"
  gpg --batch --yes --dearmor -o /usr/share/keyrings/caddy-stable-archive-keyring.gpg "$key"
  chmod 0644 /usr/share/keyrings/caddy-stable-archive-keyring.gpg
  rm -f "${key:?}"
  echo "deb [signed-by=/usr/share/keyrings/caddy-stable-archive-keyring.gpg]" \
    "https://dl.cloudsmith.io/public/caddy/stable/deb/debian any-version main" > /etc/apt/sources.list.d/caddy-stable.list
}

make_folders() {
  say "user and folders"
  id actaz > /dev/null 2>&1 || useradd --system --user-group --home-dir "$DATA" --no-create-home --shell /usr/sbin/nologin actaz
  install -d -m 0755 /opt/actaz "$RELEASES" "$DATA" "$DATA/public"
  install -d -m 0700 /etc/actaz "$DATA/predeploy" /var/cache/actaz-restic
  install -d -m 0750 -o actaz -g actaz "$STORAGE" "$STORAGE/logs" "$STORAGE/app" "$STORAGE/app/private" \
    "$STORAGE/app/private/vault" "$STORAGE/app/private/case-expense-receipts" "$STORAGE/app/public" \
    "$STORAGE/app/public/site-assets" "$STORAGE/app/filing-proofs"
}

install_server_files() {
  if [[ $source_dir != "$SERVER_DIR" ]]; then
    local fresh=/opt/actaz/server.new
    rm -rf "${fresh:?}"
    cp -R "$source_dir" "$fresh"
    chown -R root:root "$fresh"
    chmod -R u=rwX,go=rX "$fresh"
    rm -rf "${SERVER_DIR:?}"
    mv "$fresh" "$SERVER_DIR"
  fi
  ln -sfn "$SERVER_DIR/actaz" /usr/local/sbin/actaz
}

# Changes one empty NAME= line; a value that is there stays. Only Bash itself sees the value: every user of the server
# can read the arguments of a program such as sed.
fill() {
  local line text=""
  while IFS= read -r line || [[ -n $line ]]; do
    [[ $line != "$1=" ]] || line="$1=$2"
    text+=$line$'\n'
  done < "$3"
  (umask 077 && printf '%s' "$text" > "$3.new")
  mv "$3.new" "$3"
}

make_environment() {
  if [[ ! -e $ENV_FILE ]]; then
    say "new environment file $ENV_FILE with a new APP_KEY"
    install -m 0600 "$SERVER_DIR/actaz.env.template" "$ENV_FILE"
    fill APP_KEY "base64:$(openssl rand -base64 32)" "$ENV_FILE"
  fi
  fill APP_NAME ActaZ "$ENV_FILE"
  fill APP_ENV production "$ENV_FILE"
  fill APP_DEBUG false "$ENV_FILE"
  fill DATABASE_URL "postgres://actaz@localhost/$DB?host=/var/run/postgresql" "$ENV_FILE"
  fill TRUSTED_PROXIES 127.0.0.1,::1 "$ENV_FILE"
  fill CACHE_STORE database "$ENV_FILE"
  fill QUEUE_CONNECTION database "$ENV_FILE"
  fill MAIL_MAILER resend "$ENV_FILE"
  fill DURABLE_FILES_ON_LOCAL_DISK accepted "$ENV_FILE"
  fill INERTIA_SSR true "$ENV_FILE"
  if [[ ! -e $BACKUP_ENV ]]; then
    say "new backup settings $BACKUP_ENV with a new password"
    install -m 0600 "$SERVER_DIR/backup.env.template" "$BACKUP_ENV"
    fill RESTIC_PASSWORD "$(openssl rand -hex 32)" "$BACKUP_ENV"
  fi
  chown root:root "$ENV_FILE" "$BACKUP_ENV"
  chmod 0600 "$ENV_FILE" "$BACKUP_ENV"
}

# Reached only through the Unix socket; the system user `actaz` is the role `actaz`, so no password exists.
set_up_postgres() {
  say "PostgreSQL"
  local conf=/etc/postgresql/$PG/main/conf.d/actaz.conf shared=256MB cache=768MB work=8MB
  if ((MEMORY >= 3500)); then shared=768MB cache=2GB work=16MB; fi
  cat > "$conf.new" <<CONF
# Managed by install.sh of ActaZ.
listen_addresses = ''
max_connections = 60
max_locks_per_transaction = 256
shared_buffers = $shared
effective_cache_size = $cache
work_mem = $work
maintenance_work_mem = 128MB
timezone = 'UTC'
log_timezone = 'UTC'
CONF
  if ! cmp -s "$conf.new" "$conf"; then
    mv "$conf.new" "$conf"
    systemctl restart "postgresql@$PG-main.service"
  else
    rm -f "${conf:?}.new"
  fi
  [[ $(sql postgres "SELECT 1 FROM pg_roles WHERE rolname = 'actaz'") == 1 ]] || sql postgres "CREATE ROLE actaz"
  sql postgres "ALTER ROLE actaz LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION NOBYPASSRLS"
  db_exists "$DB" || create_db "$DB"
}

set_up_services() {
  say "services"
  install -m 0644 "$SERVER_DIR"/systemd/actaz* /etc/systemd/system/
  local unit high max
  while read -r unit high max; do
    install -d "/etc/systemd/system/actaz-$unit.service.d"
    if ((MEMORY >= 3500)); then
      printf '[Service]\nMemoryHigh=%sM\nMemoryMax=%sM\n' "$high" "$max" > "/etc/systemd/system/actaz-$unit.service.d/memory.conf"
    else
      rm -f "/etc/systemd/system/actaz-${unit:?}.service.d/memory.conf"
    fi
  done <<< $'web 1100 1280\nworker 800 960\nscheduler 224 256'
  systemctl daemon-reload
  systemctl enable --quiet actaz.target actaz-web actaz-worker actaz-scheduler actaz-ssr
  # The timers of the backup start with `actaz backup-init` or `actaz restore`; here only a changed plan is read again.
  systemctl try-restart actaz-backup.timer actaz-drill.timer
}

set_up_caddy() {
  say "Caddy"
  install -d -m 0755 /etc/caddy/actaz.d /etc/caddy/actaz-options.d
  # An import without any file is only a warning, but the file explains the folder.
  [[ -e /etc/caddy/actaz-options.d/readme.caddy ]] ||
    echo "# Global options of Caddy for this server, one or more files *.caddy." > /etc/caddy/actaz-options.d/readme.caddy
  if [[ -f /etc/caddy/Caddyfile ]] && ! grep -q 'install.sh of ActaZ' /etc/caddy/Caddyfile; then
    mv /etc/caddy/Caddyfile "/etc/caddy/Caddyfile.before-actaz"
  fi
  install -m 0644 "$SERVER_DIR/Caddyfile" /etc/caddy/Caddyfile
  install -d /etc/systemd/system/caddy.service.d
  printf '[Service]\nRuntimeDirectory=caddy-admin\nRuntimeDirectoryMode=0700\nMemoryHigh=160M\nMemoryMax=256M\n%s' \
    $'Restart=always\nRestartSec=2\n' > /etc/systemd/system/caddy.service.d/actaz.conf
  systemctl daemon-reload
  caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile > /dev/null 2>&1 || die "Caddy refuses its settings"
  systemctl enable --quiet caddy
  # A Caddy that was started before with other settings does not listen on this socket, so it cannot be reloaded.
  if [[ -S /run/caddy-admin/admin.sock ]]; then systemctl reload caddy; else systemctl restart caddy; fi
}

# Only adds rules, so a rule of yours stays. The port of SSH is opened before the firewall starts.
set_up_firewall() {
  say "firewall"
  local port
  while read -r port; do ufw allow "$port/tcp" > /dev/null; done < <(ssh_ports)
  ufw allow 80/tcp > /dev/null
  ufw allow 443 > /dev/null
  ufw default deny incoming > /dev/null
  ufw default allow outgoing > /dev/null
  ufw --force enable > /dev/null
}

ssh_ports() {
  {
    echo 22
    if command -v sshd > /dev/null; then sshd -T 2> /dev/null | awk '$1 == "port" { print $2 }'; fi
    # The port of the session that runs this script.
    if [[ -n ${SSH_CONNECTION:-} ]]; then awk '{ print $4 }' <<< "$SSH_CONNECTION"; fi
  } | sort -un
}

# Every night after a backup (04:00 UTC) and before the import of publications (06:15 UTC). Both steps wait for the lock,
# because an update can restart PostgreSQL in the middle of a deploy or a backup.
set_up_updates() {
  say "automatic security updates"
  timedatectl set-timezone UTC || warn "the time zone could not be set to UTC"
  cat > /etc/apt/apt.conf.d/52actaz-upgrades <<'CONF'
// Managed by install.sh of ActaZ. The security updates of the distribution are on by default.
APT::Periodic::Update-Package-Lists "1";
APT::Periodic::Unattended-Upgrade "1";
Unattended-Upgrade::Origins-Pattern {
  "origin=apt.postgresql.org";
  "origin=cloudsmith/caddy/stable";
};
Unattended-Upgrade::Remove-Unused-Kernel-Packages "true";
// actaz-reboot.timer does this instead, because it waits for a deploy or a backup.
Unattended-Upgrade::Automatic-Reboot "false";
CONF
  install -d /etc/systemd/system/apt-daily{,-upgrade}.timer.d /etc/systemd/system/apt-daily-upgrade.service.d
  cat > /etc/systemd/system/apt-daily-upgrade.service.d/actaz.conf <<'CONF'
[Service]
ExecStart=
ExecStart=/usr/bin/flock -w 10800 /run/actaz.lock /usr/lib/apt/apt.systemd.daily install
CONF
  printf '[Timer]\nOnCalendar=\nOnCalendar=*-*-* 03:00 UTC\nRandomizedDelaySec=20m\n' \
    > /etc/systemd/system/apt-daily.timer.d/actaz.conf
  printf '[Timer]\nOnCalendar=\nOnCalendar=*-*-* 04:45 UTC\nRandomizedDelaySec=10m\n' \
    > /etc/systemd/system/apt-daily-upgrade.timer.d/actaz.conf
  systemctl daemon-reload
  systemctl enable --quiet --now apt-daily.timer apt-daily-upgrade.timer actaz-reboot.timer
}

# Two gigabytes to fall back on; without them, a short peak would stop a process.
set_up_swap() {
  [[ -z $(swapon --noheadings --show) ]] || return 0
  ! systemd-detect-virt --quiet --container || return 0
  say "2 GB of swap"
  if [[ ! -e /swapfile ]]; then
    dd if=/dev/zero of=/swapfile bs=1M count=2048 status=none
    chmod 0600 /swapfile
    mkswap /swapfile > /dev/null
  fi
  swapon /swapfile
  grep -q '^/swapfile ' /etc/fstab || echo '/swapfile none swap sw 0 0' >> /etc/fstab
  echo 'vm.swappiness = 10' > /etc/sysctl.d/90-actaz.conf
  sysctl -q -p /etc/sysctl.d/90-actaz.conf
}

next_steps() {
  say "done"
  cat <<TEXT
Next (docs/ops/first-day.md):
  1. sudoedit $ENV_FILE     the empty lines at the top
  2. sudoedit $BACKUP_ENV   the bucket and ALERT_EMAIL
  3. Copy APP_KEY and RESTIC_PASSWORD to your password manager.
  4. sudo actaz check-env, then sudo actaz deploy <archive>
TEXT
}

check_system
take_lock 600
# It would create the empty database and folders that an unfinished restore has just moved away.
no_state
install_packages
make_folders
install_server_files
make_environment
set_up_swap
set_up_postgres
set_up_services
set_up_caddy
set_up_firewall
set_up_updates
next_steps
