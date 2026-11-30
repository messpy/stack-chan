# CoreS3 Rust — first boot / official SimpleFace milestone

Pinned CoreS3 BSP from ciniml/stackchan-rs at
fd5c590df68ce2d28a93aa68dd1a4fcd9313d513 (MIT OR Apache-2.0).
Original upstream license files remain in each disposable checkout.
The application entry point and SimpleFace renderer are Rust; no JS, XS or
upstream avatar VM is used for the rendered face.

## Build (Linux / kmac)

Install the ESP32-S3 Xtensa toolchain according to the official guide:
https://docs.espressif.com/projects/rust/book/getting-started/toolchain.html

    source "$HOME/export-esp.sh"
    bash firmware-rust/device/build-cores3.sh

Build only; no serial open, flash, erase or install. Records log, upstream
submodules, Cargo.lock, ELF and checksums. The registry dependency resolution
and toolchain are not fully pinned across separate runs.

## First boot scope

- Initialize ESP32-S3, Embassy scheduler, I2C/PMIC and ILI9342 async DMA LCD.
- Black 320x240 background; white SimpleFace eyes at (90,93), (230,96)
  radius 8; mouth centered at (160,148), 90x8 closed and 50x58 open.
  Values are sourced from current stackchan-super face behavior/eye/mouth
  and default face state. Includes original eyelid emotion rules, blink,
  six-second breathing and bounded gaze. Mouth pose supports 0..100;
  no audio input or lip sync is active in this image.
- Fixed 1440-byte scanline-band buffer, no full-screen frame allocation by
  the application. Draw only when the quantized pose changes; DMA driver
  has its own buffers. Startup first-frame marker means display transfer
  returned success, not proof of physical appearance.
- No servo power/probe, movement, speaker configuration, Wi-Fi, SD, raw
  NVS access or settings migration. Board PMIC/IO-expander initialization
  still uses reference BSP and requires compatibility review.
- The previous timer prototype is retained in source but is not spawned.
  Other features are intentionally inactive.

## Acceptance before a hardware write

CI must pass host tests and cross-build. Inspect ELF/checksums, board identity,
flash/partition layout, backup and verified recovery with original firmware;
never run existing TypeScript flash tooling on this ELF without adaptation.
No automatic flash. Actual CoreS3 must be tested for serial startup stages,
first-frame marker, physical screen orientation/appearance, animation,
30-second heartbeat and stable operation. Source-derived geometry is not
pixel-identical proof: Piu anti-aliasing, normal-distributed gaze and exact
animation quantization are not reproduced. No official visual parity or
hardware boot success is claimed until measured.
