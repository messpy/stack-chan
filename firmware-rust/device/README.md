# CoreS3 Rust device prototype

Build-only integration with ciniml/stackchan-rs at
fd5c590df68ce2d28a93aa68dd1a4fcd9313d513 (MIT OR Apache-2.0).
The upstream repository and its exact submodules are cloned into a new
ignored run directory; original license files are retained. The overlay
adds the local core crate and local timer to the upstream Embassy tasks.

## Build on Linux (kmac)
Install espup and an ESP32-S3 Xtensa toolchain using the official esp-rs
instructions, then source your own generated ~/export-esp.sh:
https://docs.espressif.com/projects/rust/book/getting-started/toolchain.html

    source "$HOME/export-esp.sh"
    bash firmware-rust/device/build-cores3.sh

The script does not install packages, flash, erase, or open a serial port.
It records the submodule versions, resolved Cargo.lock and SHA256 checksums.
The upstream commit and submodules are pinned; the registry dependency
resolution and toolchain are not yet fully pinned across separate runs.

## Prototype functionality
- Reference CoreS3 BSP: LCD/async DMA, reference avatar, touch, I2S tones,
  lip sync and SCS servo tasks. These are upstream capabilities, not
  verified on the user's official StackChan yet. Servo limits and dock
  compatibility must be checked before any hardware test.
- Long press the top-right 40x40 pixels for 3 seconds to start/stop a
  local three-minute timer. On expiry, a short sound repeats every two
  seconds for at most 30 seconds. Uses the migrated Rust Countdown.
- No network startup, no persisted config/face loading or writing,
  no raw NVS access through the removed config task, no cloud calls.
  Upstream raw config uses 0x9000/0xA000 and is not compatible with the
  original firmware; its unauthenticated HTTP API is also not acceptable
  for production. Do not flash the reference build directly.

## Not yet equivalent
The face is the reference renderer, not verified identical to the official
face. The timer gesture is an experimental UI, not the existing timer app.
No Wi-Fi, microphone, camera, IR, SD, mini-apps, AI conversation, settings
migration, or real Japanese TTS yet. No production partition/backup/restore
procedure yet. Do not write this image to the device until hardware identity,
servo/dock safety, partitions, backup and rollback are separately verified.
