#!/usr/bin/env bash
#
# Install or update the Todoers CDC consumer systemd service ON the Raspberry Pi.
# `scripts/deploy.sh --component cdc-consumer` copies this script and the binary
# to the Pi's $HOME and runs it over SSH; it can also be run manually on the Pi.
#
# Usage (on the Pi):
#   bash ~/install-cdc-consumer-service.sh [BINARY_PATH]   # default: $HOME/cdc-consumer
#
# Environment overrides:
#   REDIS_URL        Redis URL the consumer connects to   (default redis://127.0.0.1:6379)
#   REDIS_DB         Redis database index                 (default 0 — production)
#   CDC_SQLITE_PATH  SQLite database path                 (default <service user's home>/todos_log.db)
#   SERVICE_USER     user the service runs as             (default: the current user)
#   SERVICE_NAME     systemd service name                 (default cdc-consumer)
#
# What it does (idempotent, safe for first install and updates):
#   1. backs up the installed binary to /usr/local/bin/cdc-consumer.prev
#   2. installs the new binary to /usr/local/bin/cdc-consumer
#   3. writes /etc/systemd/system/cdc-consumer.service with the Redis and SQLite environment
#   4. daemon-reload, enable (boot persistence) and restart the service
#   5. verifies the service is active, logged its startup line and opened the
#      SQLite database (prints the todos_log row count); on failure prints the
#      journal tail
#
# The existing SQLite database file is never overwritten, truncated or deleted.
# Rollback restores the previous binary and restarts the service; the database
# and the consumer-group position stay untouched (idempotent inserts make the
# binary rollback safe).
#
# Requires: systemd, sudo, sqlite3 (the Pi's system SQLite CLI). The consumer
# links the system libsqlite3 dynamically (no `bundled` SQLite).

set -euo pipefail

BINARY="${1:-$HOME/cdc-consumer}"
REDIS_URL="${REDIS_URL:-redis://127.0.0.1:6379}"
REDIS_DB="${REDIS_DB:-0}"
CDC_SQLITE_PATH="${CDC_SQLITE_PATH:-}"
SERVICE_USER="${SERVICE_USER:-$(id -un)}"
SERVICE_NAME="${SERVICE_NAME:-cdc-consumer}"
INSTALL_DIR="/usr/local/bin"
INSTALLED="$INSTALL_DIR/$SERVICE_NAME"
UNIT_FILE="/etc/systemd/system/$SERVICE_NAME.service"

log() { printf '==> %s\n' "$*"; }
die() { printf 'error: %s\n' "$*" >&2; exit 1; }

[[ -f "$BINARY" ]] || die "binary not found: $BINARY (scp it to the Pi first)"
command -v systemctl >/dev/null 2>&1 || die "systemd (systemctl) is required"
command -v sudo >/dev/null 2>&1 || die "sudo is required to install the service"
command -v sqlite3 >/dev/null 2>&1 || die "sqlite3 is required for the health check (sudo apt install sqlite3)"

SERVICE_HOME="$(getent passwd "$SERVICE_USER" | cut -d: -f6 || true)"
[[ -n "$SERVICE_HOME" ]] || SERVICE_HOME="$HOME"

if [[ -z "$CDC_SQLITE_PATH" ]]; then
  CDC_SQLITE_PATH="$SERVICE_HOME/todos_log.db"
elif [[ "${CDC_SQLITE_PATH:0:1}" == "~" ]]; then
  if [[ "${CDC_SQLITE_PATH:1:1}" == "/" ]]; then
    CDC_SQLITE_PATH="$SERVICE_HOME/${CDC_SQLITE_PATH:2}"
  else
    CDC_SQLITE_PATH="$SERVICE_HOME"
  fi
fi
SQLITE_DIR="$(dirname "$CDC_SQLITE_PATH")"
[[ -d "$SQLITE_DIR" ]] || die "SQLite database directory does not exist: $SQLITE_DIR"
[[ ! -d "$CDC_SQLITE_PATH" ]] || die "SQLite database path is a directory: $CDC_SQLITE_PATH"

log "installing $BINARY as $SERVICE_NAME (user: $SERVICE_USER, REDIS_URL=$REDIS_URL, REDIS_DB=$REDIS_DB, CDC_SQLITE_PATH=$CDC_SQLITE_PATH)"

# Keep the previous binary for a one-command rollback.
if [[ -f "$INSTALLED" ]]; then
  log "backing up current binary to $INSTALLED.prev"
  sudo cp -p "$INSTALLED" "$INSTALLED.prev"
fi

chmod +x "$BINARY"
sudo install -m 0755 "$BINARY" "$INSTALLED"

UNIT_TMP="$(mktemp)"
trap 'rm -f "$UNIT_TMP"' EXIT
cat >"$UNIT_TMP" <<UNIT
[Unit]
Description=Todoers CDC consumer (Redis stream to SQLite sink)
After=network-online.target redis-server.service
Wants=network-online.target redis-server.service

[Service]
Type=exec
User=$SERVICE_USER
Environment=HOME="$SERVICE_HOME"
Environment=REDIS_URL="$REDIS_URL"
Environment=REDIS_DB="$REDIS_DB"
Environment=CDC_SQLITE_PATH="$CDC_SQLITE_PATH"
ExecStart=$INSTALLED
Restart=on-failure
RestartSec=3
NoNewPrivileges=true
PrivateTmp=true
ProtectSystem=full

[Install]
WantedBy=multi-user.target
UNIT
sudo install -m 0644 "$UNIT_TMP" "$UNIT_FILE"

log "reloading systemd and restarting $SERVICE_NAME"
sudo systemctl daemon-reload
sudo systemctl enable "$SERVICE_NAME"
START_TS="$(date '+%s')"
sudo systemctl restart "$SERVICE_NAME"

log "waiting for $SERVICE_NAME to start and open $CDC_SQLITE_PATH"
healthy=0
rows=""
for _ in $(seq 1 20); do
  journal_text="$(sudo journalctl -u "$SERVICE_NAME" --since "@$START_TS" --no-pager 2>/dev/null || true)"
  if systemctl is-active --quiet "$SERVICE_NAME" \
    && grep -q "cdc-consumer starting" <<<"$journal_text"; then
    if rows="$(sqlite3 -readonly "$CDC_SQLITE_PATH" 'SELECT COUNT(*) FROM todos_log;' 2>/dev/null)"; then
      healthy=1
      break
    fi
  fi
  sleep 1
done

if [[ "$healthy" -ne 1 ]]; then
  echo "--- journalctl -u $SERVICE_NAME (last 30 lines) ---" >&2
  sudo journalctl -u "$SERVICE_NAME" -n 30 --no-pager >&2 || true
  die "$SERVICE_NAME did not become healthy. Rollback: sudo install -m 0755 $INSTALLED.prev $INSTALLED && sudo systemctl restart $SERVICE_NAME (the SQLite database and consumer group position are untouched)"
fi

log "$SERVICE_NAME is $(systemctl is-active "$SERVICE_NAME"); $CDC_SQLITE_PATH todos_log rows=$rows"
log "journal: journalctl -u $SERVICE_NAME -f (checkpoint lines appear on the next committed batch)"
