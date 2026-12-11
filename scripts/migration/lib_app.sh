# Sourced by regenerate.sh and test_env_isolation.sh (F0, #258). Defines `app`, the only way the scripts run the Rust app.
# Needs: APP_BIN, DATABASE_URL, PORT, and RUN_DIR (the working directory to run in). APP_KEY is optional.
# `env -i` drops the whole inherited environment; laravel-rust loads `.env` from the CURRENT directory, so RUN_DIR must be
# an empty temp directory (regenerate.sh) and never the repo root.
app() { ( _app_run "$@" ); }
# Starts the app in the background and sets APP_PID to the app process itself (the subshell `exec`s into it), so
# `kill "$APP_PID"` really stops the server.
app_start() { ( _app_run "$@" ) & APP_PID=$!; }
_app_run() {
  cd "$RUN_DIR" && exec env -i PATH="$PATH" HOME="$RUN_DIR" USER="$USER" DATABASE_URL="$DATABASE_URL" APP_ENV=local \
      INERTIA_SSR=false CACHE_STORE=memory APP_URL="http://127.0.0.1:${PORT}" APP_KEY="${APP_KEY:-}" "$APP_BIN" "$@"
}
