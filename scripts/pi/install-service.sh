#!/usr/bin/env bash
#
# Install or update the Todoers systemd service ON the Raspberry Pi.
# scripts/deploy.sh copies this script and the binary to the Pi's $HOME and
# runs it over SSH; it can also be run manually on the Pi.
#
# Usage (on the Pi):
#   bash ~/install-service.sh [BINARY_PATH]     # default: $HOME/todoers
#
# Environment overrides:
#   REDIS_URL     Redis URL the app connects to   (default redis://127.0.0.1:6379)
#   REDIS_DB      Redis database index            (default 0 — production)
#   SERVICE_USER  user the service runs as        (default: the current user)
#   SERVICE_NAME  systemd service name            (default todoers)
#
# What it does (idempotent, safe for first install and updates):
#   1. backs up the installed binary to /usr/local/bin/todoers.prev
#   2. installs the new binary to /usr/local/bin/todoers
#   3. writes /etc/systemd/system/todoers.service with the Redis environment
#   4. daemon-reload, enable (boot persistence) and restart the service
#   5. waits for GET /health to succeed; on failure prints the journal tail
#
# Requires: systemd, sudo rights, curl. The app listens on 0.0.0.0:3000.

set -euo pipefail

BINARY="${1:-$HOME/todoers}"
REDIS_URL="${REDIS_URL:-redis://127.0.0.1:6379}"
REDIS_DB="${REDIS_DB:-0}"
SERVICE_USER="${SERVICE_USER:-$(id -un)}"
SERVICE_NAME="${SERVICE_NAME:-todoers}"
INSTALL_DIR="/usr/local/bin"
INSTALLED="$INSTALL_DIR/$SERVICE_NAME"
UNIT_FILE="/etc/systemd/system/$SERVICE_NAME.service"
HEALTH_URL="http://127.0.0.1:3000/health"

log() { printf '==> %s\n' "$*"; }
die() { printf 'error: %s\n' "$*" >&2; exit 1; }

[[ -f "$BINARY" ]] || die "binary not found: $BINARY (scp it to the Pi first)"
command -v systemctl >/dev/null 2>&1 || die "systemd (systemctl) is required"
command -v sudo >/dev/null 2>&1 || die "sudo is required to install the service"
command -v curl >/dev/null 2>&1 || die "curl is required for the health check (sudo apt install curl)"

log "installing $BINARY as $SERVICE_NAME (user: $SERVICE_USER, REDIS_URL=$REDIS_URL, REDIS_DB=$REDIS_DB)"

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
Description=Todoers daily TODO app (server-rendered, Redis-backed)
After=network-online.target redis-server.service
Wants=network-online.target redis-server.service

[Service]
Type=exec
User=$SERVICE_USER
Environment=REDIS_URL="$REDIS_URL"
Environment=REDIS_DB="$REDIS_DB"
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
sudo systemctl restart "$SERVICE_NAME"

log "waiting for $HEALTH_URL"
healthy=0
for _ in $(seq 1 15); do
  if curl -fsS --max-time 2 "$HEALTH_URL" >/dev/null 2>&1; then
    healthy=1
    break
  fi
  sleep 1
done

if [[ "$healthy" -ne 1 ]]; then
  echo "--- journalctl -u $SERVICE_NAME (last 30 lines) ---" >&2
  sudo journalctl -u "$SERVICE_NAME" -n 30 --no-pager >&2 || true
  die "$SERVICE_NAME did not become healthy. Rollback: sudo install -m 0755 $INSTALLED.prev $INSTALLED && sudo systemctl restart $SERVICE_NAME"
fi

log "$SERVICE_NAME is $(systemctl is-active "$SERVICE_NAME") and healthy on port 3000"