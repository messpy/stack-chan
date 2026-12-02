#!/usr/bin/env bash
# Linux only. Reads flash twice; does not write or erase flash.
# esptool may reset the device into ROM download mode. Manual reboot afterwards.
if [ -t 1 ]; then clear; fi
umask 077
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)" || exit 1
STEP=preflight
RUN=
fatal() {
    printf '[FATAL] STEP=%s REASON=%s\n' "$STEP" "$1" >&2
    [ -z "$RUN" ] || printf '[INFO] PRIVATE_LOG_DIR=%s\n' "$RUN" >&2
    if [ -t 0 ] && [ -t 1 ]; then read -r -p 'Enterで終了: ' _; fi
    exit 1
}
[ "$#" -eq 2 ] || fatal "usage: bash backup-cores3.sh /dev/ttyACM0 EXPECTED_MAC"
PORT="$1"
MAC="${2,,}"
[[ "$MAC" =~ ^([0-9a-f]{2}:){5}[0-9a-f]{2}$ ]] || fatal "expected chip MAC required"
[ -c "$PORT" ] && [ -r "$PORT" ] && [ -w "$PORT" ] || fatal "serial unavailable"
for tool in python3 udevadm fuser sha256sum mktemp; do command -v "$tool" >/dev/null || fatal "missing $tool"; done
python3 -c 'import esptool; assert esptool.__version__.split(".")[0]=="5"' 2>/dev/null || fatal "esptool v5 required"
if fuser -s "$PORT"; then fatal "serial in use; close monitors first"; fi
USB_PATH="$(udevadm info -q path -n "$PORT")" || fatal "cannot resolve USB device"
[[ "$USB_PATH" == *usb* ]] || fatal "not a USB serial device"
[ -t 0 ] || fatal "interactive approval required because device will reset"
echo "[CHECK] Host: $(hostname) / Port: $PORT"
echo "[WARN] Read-only flash backup; the device enters download mode and stops running."
read -r -p '対象CoreS3のバックアップを実行しますか？ [yes/no]: ' answer
[ "$answer" = yes ] || fatal "not approved"
mkdir -p "$HOME/Stackchan_Projects/rust-backups" || fatal "cannot create private backup directory"
RUN="$(mktemp -d "$HOME/Stackchan_Projects/rust-backups/cores3-XXXXXXXX")" || fatal "cannot create run"
echo "[INFO] PRIVATE_LOG_DIR=$RUN"
check_usb() {
    [ "$(udevadm info -q path -n "$PORT" 2>/dev/null)" = "$USB_PATH" ] || fatal "USB identity changed/disconnected"
    if fuser -s "$PORT"; then fatal "serial became busy"; fi
}
read_cmd() {
    local name="$1"; shift
    check_usb
    echo "[ACTION] STEP=$STEP"
    if ! python3 -m esptool --chip esp32s3 --port "$PORT" --baud 460800 --after no-reset "$@" >"$RUN/$name.log" 2>&1; then
        fatal "esptool failed; see $RUN/$name.log"
    fi
    check_usb
}
STEP=flash-id
read_cmd flash-id flash-id
python3 - "$RUN/flash-id.log" "$MAC" "$ROOT" <<'PY'
import sys
from pathlib import Path
sys.path.insert(0,sys.argv[3])
from backup_check import macs
if macs(Path(sys.argv[1]).read_text(errors="replace")) != {sys.argv[2]}:
    sys.exit(1)
PY
[ "$?" -eq 0 ] || fatal "expected MAC mismatch"
STEP=security-info
read_cmd security get-security-info
STEP=backup
read_cmd backup read-flash 0 ALL "$RUN/flash.bin"
STEP=independent-read
read_cmd verify read-flash 0 ALL "$RUN/verify.bin"
STEP=verify
python3 "$ROOT/backup_check.py" "$RUN" "$MAC" || fatal "backup verification failed"
(cd "$RUN" && sha256sum -c SHA256SUMS) || fatal "checksum failure"
echo "[INFO] No flash write or erase performed."
echo "[WARN] Backup may contain credentials. Keep it private. Press RST to return to the existing firmware."
echo "[INFO] Security report: $RUN/security.log (review locally before any write)."
