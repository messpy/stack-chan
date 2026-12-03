#!/usr/bin/env bash
# Build only. Never invokes espflash or changes the connected device.
if [ -t 1 ]; then clear; fi
umask 077
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)" || exit 1
STEP=preflight
LOG=
fatal() {
    printf '[FATAL] STEP=%s REASON=%s\n' "$STEP" "$1" >&2
    if [ -n "$LOG" ] && [ -f "$LOG" ]; then tail -60 "$LOG" >&2; printf '[INFO] LOG=%s\n' "$LOG" >&2; fi
    if [ -t 0 ] && [ -t 1 ]; then read -r -p 'Enterで終了: ' _; fi
    exit 1
}
for tool in git rustup cargo python3 sha256sum mktemp tee; do
    command -v "$tool" >/dev/null || fatal "missing $tool"
done
if [ "$#" -ne 0 ]; then
    [ "$#" -eq 2 ] || fatal "usage: build-cores3.sh [--wifi-config FILE | --wifi-fixture MODE]"
    case "$1" in
        --wifi-config) [ "${GITHUB_ACTIONS:-}" != true ] || fatal "private configuration forbidden in CI";;
        --wifi-fixture) [[ "$2" == station || "$2" == ap || "$2" == mic ]] || fatal "invalid fixture";;
        *) fatal "unknown option";;
    esac
fi
[ -z "${WIFI_SSID:-}" ] && [ -z "${WIFI_PASS:-}" ] || fatal "unset Wi-Fi build secrets"
rustup run esp rustc --version || fatal "install Xtensa toolchain with espup"
CC="$(command -v xtensa-esp32s3-elf-gcc || command -v xtensa-esp-elf-gcc)" || fatal "source your espup-generated export-esp.sh"
UPSTREAM=fd5c590df68ce2d28a93aa68dd1a4fcd9313d513
mkdir -p "$ROOT/device/runs" || fatal "cannot create runs"
RUN="$(mktemp -d "$ROOT/device/runs/build-XXXXXXXX")" || fatal "cannot create run"
LOG="$RUN/build.log"
echo "[INFO] RUN=$RUN"
run() {
    echo "[ACTION] STEP=$STEP"
    "$@" 2>&1 | tee -a "$LOG"
    local status=${PIPESTATUS[0]}
    [ "$status" -eq 0 ] || fatal "exit=$status"
}
STEP=source
run git clone --no-checkout https://github.com/ciniml/stackchan-rs.git "$RUN/upstream"
run git -C "$RUN/upstream" checkout --detach "$UPSTREAM"
[ "$(git -C "$RUN/upstream" rev-parse HEAD)" = "$UPSTREAM" ] || fatal "unexpected upstream commit"
run git -C "$RUN/upstream" submodule update --init --recursive
git -C "$RUN/upstream" submodule status --recursive > "$RUN/submodules.txt" || fatal "cannot record submodules"
if grep -Eq '^[+U-]' "$RUN/submodules.txt"; then fatal "submodule checkout mismatch"; fi
STEP=overlay
run python3 "$ROOT/device/prepare.py" "$RUN/upstream" "$ROOT" "$@"
STEP=radio_overlay
run python3 "$ROOT/device/patch_radio.py" "$RUN/upstream/boards/m5stack"
STEP=build
cd "$RUN/upstream/boards/m5stack" || fatal "missing board directory"
# Never source upstream export-esp.sh: it contains a developer-specific path.
run cargo +esp build --release --no-default-features --features cores3 --target xtensa-esp32s3-none-elf
STEP=verify
ELF="$PWD/target/xtensa-esp32s3-none-elf/release/stackchan-m5stack"
[ -s "$ELF" ] || fatal "ELF not found"
# esp-hal checks this same Core 0 interval at startup.
NM="$("$CC" -print-prog-name=nm)" || fatal "Xtensa nm unavailable"
SYMBOLS="$("$NM" "$ELF")" || fatal "cannot inspect stack bounds"
TOP="$(awk '$NF == "_stack_start_cpu0" { print $1 }' <<< "$SYMBOLS")"
BOTTOM="$(awk '$NF == "_stack_end_cpu0" { print $1 }' <<< "$SYMBOLS")"
[[ "$TOP" =~ ^[0-9a-fA-F]+$ && "$BOTTOM" =~ ^[0-9a-fA-F]+$ ]] || fatal "Core 0 stack bounds missing"
STACK_BYTES=$((16#$TOP - 16#$BOTTOM))
(( STACK_BYTES >= 20 * 1024 )) || fatal "Core 0 stack below 20 KiB ($STACK_BYTES bytes)"
echo "[INFO] CORE0_STACK_BYTES=$STACK_BYTES" | tee -a "$LOG"
cp "$ELF" "$RUN/stackchan-super-rust-cores3.elf" || fatal "copy failed"
cp Cargo.lock "$RUN/Cargo.lock" || fatal "lockfile missing"
(cd "$RUN" && sha256sum stackchan-super-rust-cores3.elf Cargo.lock submodules.txt > SHA256SUMS && sha256sum -c SHA256SUMS) || fatal "checksum failure"
echo "[INFO] BUILD PASS: $RUN/stackchan-super-rust-cores3.elf"
echo "[INFO] No flash performed. Experimental face/Wi-Fi image; not approved for production."
