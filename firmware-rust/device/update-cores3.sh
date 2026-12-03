#!/usr/bin/env bash
# Local Rust build + verified app-only flash. Never invokes legacy XS tooling.
if [ -t 1 ]; then clear; fi
umask 077
STEP=preflight
LOG=
fatal() {
    printf '[FATAL] STEP=%s REASON=%s\n' "$STEP" "$1" >&2
    if [ -n "$LOG" ] && [ -f "$LOG" ]; then
        # Show only safe progress markers, not compiler source or credentials.
        grep -E '^\[(INFO|ACTION|CHECK|WARN|FATAL)\] (STEP=|PASS STEP=|PRIVATE_LOG_DIR=|FAILED_LOG=|Write attempted|BUILD PASS:)' "$LOG" | tail -20 >&2
        printf '[INFO] PRIVATE_LOG=%s\n' "$LOG" >&2
    fi
    exit 1
}
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)" || fatal "repository not found"
MODE= MAC= IDENTITY_BACKUP= PORT=/dev/ttyACM0 YES= EXPECTED= CONFIG= LOCAL_AP= SECONDS_CAPTURE=180 PROVISION= PR131=
while [ "$#" -gt 0 ]; do
    case "$1" in
        --check|--write) [ -z "$MODE" ] || fatal "duplicate mode"; MODE="${1#--}"; shift;;
        --yes) YES=yes; shift;;
        --mac|--identity-backup|--port|--commit|--wifi-config|--seconds)
            [ "$#" -ge 2 ] || fatal "missing value for $1"
            case "$1" in
                --mac) MAC="$2";;
                --identity-backup) IDENTITY_BACKUP="$2";;
                --port) PORT="$2";;
                --commit) EXPECTED="$2";;
                --wifi-config) CONFIG="$2";;
                --seconds) SECONDS_CAPTURE="$2";;
            esac
            shift 2;;
        --pr131) PR131=yes; shift;;
        --provision-settings) PROVISION=yes; shift;;
        --local-ap) LOCAL_AP=yes; shift;;
        *) fatal "unknown option: $1";;
    esac
done
[ -n "$MODE" ] && [ "$YES" = yes ] || fatal "specify --check or --write and --yes"
[ -z "$MAC" ] || [ -z "$IDENTITY_BACKUP" ] || fatal "choose --mac or --identity-backup"
if [ -z "$MAC" ] && [ -z "$IDENTITY_BACKUP" ]; then
    STEP=historical_identity
    MAC="$(python3 "$ROOT/firmware-rust/device/identity_from_backup.py" --auto "$HOME/Stackchan_Projects/rust-backups")" || fatal "no unique verified historical identity"
fi
if [ -n "$IDENTITY_BACKUP" ]; then
    STEP=historical_identity
    echo "[CHECK] STEP=$STEP"
    MAC="$(python3 "$ROOT/firmware-rust/device/identity_from_backup.py" "$IDENTITY_BACKUP")" || fatal "historical backup identity verification failed"
    echo "[INFO] PASS STEP=historical_identity; fresh device identity will be compared before writing"
fi
[[ "$MAC" =~ ^([[:xdigit:]]{2}:){5}[[:xdigit:]]{2}$ ]] || fatal "independently known --mac or --identity-backup required"
if [ "$PR131" = yes ]; then
    [ -z "$EXPECTED" ] || fatal "choose --pr131 or --commit"
    STEP=pr_identity
    EXPECTED="$(git ls-remote --exit-code https://github.com/messpy/stack-chan.git refs/pull/131/head | cut -f1)" || fatal "PR head lookup failed"
fi
[[ "$EXPECTED" =~ ^[0-9a-f]{40}$ ]] || fatal "full expected --commit required"
[[ "$SECONDS_CAPTURE" =~ ^[0-9]{2,3}$ ]] && ((10#$SECONDS_CAPTURE>=90 && 10#$SECONDS_CAPTURE<=600)) || fatal "seconds must be 90..600"
[ -z "$LOCAL_AP" ] || [ -z "$CONFIG" ] || fatal "choose --local-ap or --wifi-config"
[ "$(uname -s)" = Linux ] && [ "${GITHUB_ACTIONS:-}" != true ] || fatal "local Linux only"
for cmd in git python3 cargo rustup flock udevadm fuser sha256sum mktemp tee realpath; do command -v "$cmd" >/dev/null || fatal "missing $cmd"; done
[ "$(git -C "$ROOT" rev-parse HEAD)" = "$EXPECTED" ] || fatal "unexpected source commit"
STATUS="$(git -C "$ROOT" status --porcelain --untracked-files=all)" || fatal "git status failed"
[ -z "$STATUS" ] || fatal "source tree is not clean"
[ -c "$PORT" ] && [ -r "$PORT" ] && [ -w "$PORT" ] || fatal "USB serial not accessible"
if fuser -s "$PORT"; then fatal "serial in use; close monitor first"; fi
BASE="$HOME/Stackchan_Projects/rust-backups"
mkdir -p "$BASE" || fatal "backup directory unavailable"
exec 9>"$BASE/update.lock" || fatal "lock unavailable"
flock -n 9 || fatal "another Rust update is running"
RUN="$(mktemp -d "$BASE/update-XXXXXXXX")" || fatal "log directory unavailable"
echo "[INFO] PRIVATE_LOG_DIR=$RUN"
echo "[CHECK] source=$EXPECTED mode=$MODE port=$PORT"
run() {
    LOG="$RUN/$STEP.log"
    printf '[ACTION] STEP=%s\n' "$STEP"
    "$@" >"$LOG" 2>&1 || fatal "command failed; inspect private log"
    printf '[INFO] PASS STEP=%s\n' "$STEP"
}
STEP=toolchain
ESP_ENV="${STACKCHAN_ESP_ENV:-$HOME/export-esp.sh}"
if [ -f "$ESP_ENV" ]; then source "$ESP_ENV" || fatal "ESP environment failed"; fi
run rustup run esp rustc --version
command -v xtensa-esp32s3-elf-gcc >/dev/null || command -v xtensa-esp-elf-gcc >/dev/null || fatal "Xtensa compiler missing; install espup toolchain"
STEP=python
VENV="${STACKCHAN_FLASH_VENV:-$HOME/.local/share/stackchan-rust/flash-tools}"
if [ ! -x "$VENV/bin/python" ]; then run python3 -m venv "$VENV"; fi
PY="$VENV/bin/python"
STEP=python_dependencies
if ! "$PY" -c 'import esptool, serial; assert esptool.__version__ == "5.1.0"' >/dev/null 2>&1; then
    run "$PY" -m pip install 'esptool==5.1.0' 'pyserial==3.5'
fi
STEP=private_config
if [ -n "$LOCAL_AP" ]; then
    CONFIG="$HOME/.config/stackchan/rust-local-ap.json"
    run "$PY" "$ROOT/firmware-rust/device/local-ap-config.py" "$CONFIG"
    echo "[INFO] Private AP configuration: $CONFIG (read token locally; never upload)"
fi
if [ -n "$CONFIG" ]; then
    [ -f "$CONFIG" ] || fatal "private configuration missing"
    CONFIG="$(realpath "$CONFIG")" || fatal "private configuration path invalid"
    case "$CONFIG" in "$ROOT"/*) fatal "keep Wi-Fi configuration outside repository";; esac
fi
STEP=host_tests
run cargo +stable test --manifest-path "$ROOT/firmware-rust/Cargo.toml"
STEP=device_tests
run "$PY" -m unittest discover -s "$ROOT/firmware-rust/device" -p 'test_*.py'
STEP=source_recheck
[ "$(git -C "$ROOT" rev-parse HEAD)" = "$EXPECTED" ] || fatal "source commit changed"
STATUS="$(git -C "$ROOT" status --porcelain --untracked-files=all)" || fatal "git status failed"
[ -z "$STATUS" ] || fatal "source tree changed"
STEP=verified_flash
LOG="$RUN/$STEP.log"
ARGS=("$MODE" --port "$PORT" --mac "$MAC" --seconds "$SECONDS_CAPTURE" --yes)
[ -z "$CONFIG" ] || ARGS+=(--wifi-config "$CONFIG")
[ -z "$PROVISION" ] || ARGS+=(--provision-settings)
# Keep interactive RST instructions visible, save all diagnostics privately.
# The child prints only step markers, paths, and errors; its raw command logs are private.
"$PY" -u "$ROOT/firmware-rust/device/flash-cores3.py" "${ARGS[@]}" 2>&1 | tee "$LOG"
rc=${PIPESTATUS[0]}
[ "$rc" -eq 0 ] || fatal "verified flash workflow failed (exit=$rc)"
echo "[INFO] PASS STEP=verified_flash"
echo "[INFO] Source=$EXPECTED Logs=$RUN"
echo "[INFO] Physical face/touch/audio/AP/RTC tests still required"
