#!/usr/bin/env bash
#
# Deploy Todoers to the Raspberry Pi: cross-compile the armv6l binary (or
# download the CI-built artifact with --from-ci), copy it to the Pi's $HOME
# over scp, then install/update the `todoers` systemd service through
# scripts/pi/install-service.sh and restart it.
#
# Connection details and Redis parameters come from a .env file at the repo
# root (template: .env.example). See README.md -> "Raspberry Pi / Service
# Deployment" for the full procedure.
#
# Usage:
#   ./scripts/deploy.sh                 # build + transfer + service update
#   ./scripts/deploy.sh --from-ci       # download the CI artifact instead of building
#   ./scripts/deploy.sh --skip-build    # reuse target/<target>/release/todoers
#   ./scripts/deploy.sh --dry-run       # print what would run, touch nothing
#   ./scripts/deploy.sh --env-file PATH # use an alternative .env file
#
# Requirements: bash, ssh/scp, curl; a way to cross-compile for
# arm-unknown-linux-gnueabihf (cross + Docker, cargo-zigbuild + zig, or a
# configured arm linker). --from-ci needs the GitHub CLI (gh), authenticated.
# sshpass is optional: only needed for non-interactive password auth; SSH keys
# are recommended instead.

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# Run everything from the repo root: cargo/cross and gh resolve the project
# and the GitHub repository from the working directory.
cd "$REPO_ROOT"
TARGET="arm-unknown-linux-gnueabihf"
BINARY="$REPO_ROOT/target/$TARGET/release/todoers"
HELPER="$REPO_ROOT/scripts/pi/install-service.sh"
SERVICE_NAME="todoers"
APP_PORT="3000" # the app binds 0.0.0.0:3000 (fixed in apps/todoers/src/main.rs)
CI_WORKFLOW="release.yml"
CI_ARTIFACT="todoers-armv6l"

ENV_FILE="$REPO_ROOT/.env"
SKIP_BUILD=0
DRY_RUN=0
FROM_CI=0
RUN_ID=""

usage() {
  cat <<'USAGE'
Deploy Todoers to the Raspberry Pi: cross-compile the armv6l binary (or
download the CI-built artifact), copy it to the Pi's $HOME over scp, then
install/update the `todoers` systemd service and restart it.

Usage:
  ./scripts/deploy.sh                    build + transfer + service update
  ./scripts/deploy.sh --from-ci          download todoers-armv6l from the latest
                                         successful release.yml run, then deploy
  ./scripts/deploy.sh --from-ci --run-id ID
                                         deploy the artifact of a specific run
  ./scripts/deploy.sh --skip-build       reuse target/<target>/release/todoers
  ./scripts/deploy.sh --dry-run          print what would run, touch nothing
  ./scripts/deploy.sh --env-file PATH    use an alternative .env file

Configuration comes from .env (template: .env.example). See README.md ->
"Raspberry Pi / Service Deployment".
USAGE
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --env-file)
      [[ $# -ge 2 ]] || { echo "error: --env-file needs a path" >&2; exit 2; }
      ENV_FILE="$2"
      shift 2
      ;;
    --skip-build) SKIP_BUILD=1; shift ;;
    --from-ci) FROM_CI=1; shift ;;
    --run-id)
      [[ $# -ge 2 ]] || { echo "error: --run-id needs a run ID" >&2; exit 2; }
      RUN_ID="$2"
      shift 2
      ;;
    --dry-run) DRY_RUN=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "error: unknown option: $1" >&2; usage >&2; exit 2 ;;
  esac
done

if [[ -n "$RUN_ID" && "$FROM_CI" -eq 0 ]]; then
  echo "error: --run-id only makes sense together with --from-ci" >&2
  exit 2
fi

log() { printf '==> %s\n' "$*"; }
warn() { printf 'warning: %s\n' "$*" >&2; }
die() { printf 'error: %s\n' "$*" >&2; exit 1; }

# Print the command in dry-run mode, otherwise execute it.
run() {
  if [[ "$DRY_RUN" -eq 1 ]]; then
    printf '    [dry-run] %s\n' "$*"
  else
    printf '    + %s\n' "$*"
    "$@"
  fi
}

# --- Configuration -----------------------------------------------------------

[[ -f "$ENV_FILE" ]] || die "$ENV_FILE not found. Copy .env.example to .env and fill in your Pi's details."
[[ -f "$HELPER" ]] || die "helper script missing: $HELPER"

# Export every assignment so the rest of the script (and only it) sees them.
set -a
# shellcheck disable=SC1090
. "$ENV_FILE"
set +a

RASPBERRY_USER="${RASPBERRY_USER:-}"
RASPBERRY_HOST="${RASPBERRY_HOST:-}"
RASPBERRY_PORT="${RASPBERRY_PORT:-22}"
RASPBERRY_PASSWORD="${RASPBERRY_PASSWORD:-}"
REDIS_URL="${REDIS_URL:-redis://127.0.0.1:6379}"
REDIS_DB="${REDIS_DB:-0}"

[[ -n "$RASPBERRY_USER" ]] || die "RASPBERRY_USER is not set in $ENV_FILE"
[[ -n "$RASPBERRY_HOST" ]] || die "RASPBERRY_HOST is not set in $ENV_FILE"

REMOTE="$RASPBERRY_USER@$RASPBERRY_HOST"
SSH_OPTS=(-o StrictHostKeyChecking=accept-new -o ConnectTimeout=10)

# Password auth: sshpass -e reads the password from the SSHPASS environment
# variable, keeping it out of the process argument list. Without sshpass we
# fall back to plain ssh/scp (SSH keys, or interactive password prompts).
SSH=(ssh)
SCP=(scp)
if [[ -n "$RASPBERRY_PASSWORD" ]]; then
  if command -v sshpass >/dev/null 2>&1; then
    export SSHPASS="$RASPBERRY_PASSWORD"
    SSH=(sshpass -e ssh)
    SCP=(sshpass -e scp)
    log "using sshpass for non-interactive password auth"
  else
    warn "RASPBERRY_PASSWORD is set but sshpass is not installed; falling back to interactive prompts (brew install sshpass, or use SSH keys and leave the password empty)"
  fi
else
  log "no password set: using SSH keys or interactive prompts"
fi

# --- 1. Get the binary: download the CI artifact or build locally ------------

if [[ "$FROM_CI" -eq 1 ]]; then
  command -v gh >/dev/null 2>&1 || die "--from-ci needs the GitHub CLI: brew install gh (or apt install gh), then gh auth login"
  if [[ -z "$RUN_ID" ]]; then
    if [[ "$DRY_RUN" -eq 1 ]]; then
      RUN_ID="<latest-successful-run-id>"
    else
      RUN_ID="$(gh run list --workflow "$CI_WORKFLOW" --status success --limit 1 --json databaseId --jq '.[0].databaseId')"
      [[ -n "$RUN_ID" ]] || die "no successful $CI_WORKFLOW run found — push a v* tag or dispatch the workflow first, or pass --run-id"
    fi
  fi
  log "downloading $CI_ARTIFACT from $CI_WORKFLOW run $RUN_ID"
  # gh run download refuses to overwrite existing files, so extract into a
  # clean staging directory and move the binary into place afterwards. A
  # failed download then leaves any previous binary untouched.
  if [[ "$DRY_RUN" -eq 1 ]]; then
    CI_TMP="<staging-dir>"
  else
    CI_TMP="$(mktemp -d)"
    trap 'rm -rf "$CI_TMP"' EXIT
  fi
  run gh run download "$RUN_ID" --name "$CI_ARTIFACT" --dir "$CI_TMP"
  run mkdir -p "$(dirname "$BINARY")"
  run mv -f "$CI_TMP/todoers" "$BINARY"
  SKIP_BUILD=1
  if [[ "$DRY_RUN" -eq 0 ]]; then
    [[ -f "$BINARY" ]] || die "the $CI_ARTIFACT artifact did not contain the expected binary: $BINARY"
    chmod +x "$BINARY"
    if command -v file >/dev/null 2>&1; then
      grep -q "ARM" <<< "$(file "$BINARY")" || die "downloaded binary is not 32-bit ARM: $(file "$BINARY")"
    fi
  fi
fi

if [[ "$SKIP_BUILD" -eq 1 ]]; then
  if [[ "$FROM_CI" -eq 1 ]]; then
    log "skipping local build (using the CI artifact)"
  else
    log "skipping build (--skip-build)"
  fi
else
  if command -v cross >/dev/null 2>&1 && docker info >/dev/null 2>&1; then
    log "building with cross (Docker, same toolchain as CI)"
    run cross build --release -p todoers --target "$TARGET"
  elif command -v cargo-zigbuild >/dev/null 2>&1; then
    log "building with cargo-zigbuild (zig as the cross linker)"
    run cargo zigbuild --release -p todoers --target "$TARGET"
  else
    log "building with cargo (needs a configured arm-linux-gnueabihf linker)"
    run cargo build --release -p todoers --target "$TARGET"
  fi
fi

if [[ ! -f "$BINARY" ]]; then
  if [[ "$DRY_RUN" -eq 1 ]]; then
    warn "binary not present yet: $BINARY (dry-run continues)"
  else
    die "binary not found: $BINARY — build it first or drop --skip-build"
  fi
fi

# --- 2. Transfer to the Pi's $HOME -------------------------------------------

log "copying binary and helper to $REMOTE:~/"
# Relative scp destinations land in the remote user's $HOME.
run "${SCP[@]}" "${SSH_OPTS[@]}" -P "$RASPBERRY_PORT" "$BINARY" "$REMOTE:todoers"
run "${SCP[@]}" "${SSH_OPTS[@]}" -P "$RASPBERRY_PORT" "$HELPER" "$REMOTE:install-service.sh"

# --- 3. Service install/update + restart -------------------------------------

log "installing/updating the $SERVICE_NAME service and restarting it"
# printf %q keeps values with spaces or shell metacharacters intact remotely.
REMOTE_CMD="REDIS_URL=$(printf '%q' "$REDIS_URL") REDIS_DB=$(printf '%q' "$REDIS_DB") bash ~/install-service.sh ~/todoers"
# -t allocates a remote tty so sudo can prompt if it ever needs a password.
run "${SSH[@]}" "${SSH_OPTS[@]}" -t -p "$RASPBERRY_PORT" "$REMOTE" "$REMOTE_CMD"

# --- 4. Smoke check from this machine ----------------------------------------

if [[ "$DRY_RUN" -eq 0 ]]; then
  if curl -fsS --max-time 10 "http://$RASPBERRY_HOST:$APP_PORT/health" >/dev/null 2>&1; then
    log "health check ok: http://$RASPBERRY_HOST:$APP_PORT/health"
  else
    warn "the Pi verified /health locally, but http://$RASPBERRY_HOST:$APP_PORT/health is not reachable from here (firewall or network isolation?)"
  fi
fi

log "deployed. Open http://$RASPBERRY_HOST:$APP_PORT/ and smoke-test one autosave edit."
log "rollback on the Pi: sudo install -m 0755 /usr/local/bin/$SERVICE_NAME.prev /usr/local/bin/$SERVICE_NAME && sudo systemctl restart $SERVICE_NAME"