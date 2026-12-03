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

## PC preview and first-boot measurements

From the repository root (stable Rust 1.85 or later):

    cargo +stable run --manifest-path firmware-rust/Cargo.toml --example face_preview -- /tmp/stackchan-face-preview

The generated PGM images use the same RGB565 band renderer as the device.
They are useful for learning and checking shape geometry but do not verify
the LCD hardware or pixel-perfect parity with Piu.

The startup marker now measures elapsed time through the actual successful
display transfer, relative to render-task start, not power-on. Every 30 seconds
the firmware reports updated frames, window duration, average and maximum draw
time in milliseconds. Unchanged poses are skipped: updated frames / window time
is the update rate, not panel refresh rate. No RAM or PSRAM usage is inferred.
For the first real-device test collect serial logs, photograph the display, and
compare against the original face. Do not count build success as boot success.

Before writing, obtain the existing partition table, full flash backup,
USB identity, original build/rollback receipt and verify SHA256. Use a separate
hardware-approved flashing workflow; this build intentionally does not write.

## Read-only hardware preparation (kmac)

Use esptool v5, an independently confirmed ESP32-S3 MAC, and the actual USB
port. Close any serial monitor first. The following example requires the
real MAC in place of EXPECTED_MAC; it is not a write command.

    bash firmware-rust/device/backup-cores3.sh /dev/ttyACM0 EXPECTED_MAC

Interactive approval is required because esptool resets the device into
download mode. Reads flash twice, checks chip MAC and USB sysfs identity,
full detected size, SHA256, and the existing partition table at 0x8000
(the offset is also present in the current web flash manifest).
Files are private under ~/Stackchan_Projects/rust-backups; do not upload
them to GitHub or chat. The script leaves the device in download mode;
use RST to return to the existing firmware. Failure means do not write.
The script does not interpret all security flags, guarantee recovery,
or establish Rust image partition compatibility. Review security.log
locally and separately validate recovery before flash approval.

For a later physical boot test, capture serial from reset for >= 90 s,
then run:

    python3 firmware-rust/device/check_boot.py SERIAL_LOG

PASS requires ordered startup stages, no detected reset/fatal marker,
and two progressing measured heartbeats. The screen still needs visual
inspection. This validator is not a substitute for the real-device test.

CI uses the previously successful Xtensa 1.97.0.0 version and a scoped
GitHub token for espup to avoid anonymous API rate limiting; registry
dependencies still need a separately locked reproducible build.

## Wi-Fi prototype: STA / StackWiFi AP

Default build remains radio-disabled. Choose one profile at build time; this
is not yet an on-device settings screen or runtime switch. On kmac only,
create a private JSON file (chmod 600) outside the repository containing
mode ("station" or "ap"), ssid and password (8–63 printable ASCII).
SSID must be 1–32 UTF-8 bytes. For example the AP name may be StackWiFi.
Do not put real credentials into GitHub, shell history, or chat.

    bash firmware-rust/device/build-cores3.sh --wifi-config "$HOME/.config/stackchan/wifi.json"

The local generated source, ELF and backups contain credentials; keep all
private. CI uses public test-only dummy credentials, never real credentials.
Do not flash CI fixture profiles. A production settings store and secure
provisioning are still required.

STA associates with a WPA2 router, uses DHCP, reports assigned IPv4 and
retries after 3 seconds when the driver returns an error or disconnects.
A pending DHCP lease is logged after 15 seconds (not a hard timeout).
AP is WPA2, one client, local address 192.168.4.1, DHCP lease 192.168.4.2,
no internet routing, wildcard DNS, HTTP API or credential persistence.
AP mode is explicitly selected, not automatically opened on STA failure.
The face task runs independently; memory and scheduling behavior with Wi-Fi
are not yet proven on hardware. Both profiles require physical tests.

## AP-only web panel (Rust HTTP + browser HTML/CSS/JS)

Add a separate `web_token` (32 lowercase hex characters) to the private AP JSON.
Generate a random token locally with `python3 -c 'import secrets; print(secrets.token_hex(16))'`.
Do not reuse the WPA2 password. Without web_token the HTTP server is disabled.
The token is embedded in the private ELF just like Wi-Fi credentials; never
upload the private build or config. CI fixtures use public dummy values only.

Connect the phone to the configured AP, remain connected even if Android says
there is no Internet, then open http://192.168.4.1/ and enter the token.
The HTML/CSS/JS are embedded in firmware using include_str!; JS executes only
in the browser, with no external assets, CDN, or cloud requests.

GET /, /style.css, /app.js are public within the AP; GET /api/status and
POST /api/expression/{neutral,happy,angry,sad,sleepy} require the token in
X-Stackchan-Token. No request body; no CORS; strict Host and Origin checks;
bounded HTTP headers and five-second total request deadline. Only one
connection is processed at a time. No control API in STA mode.
HTTP is not TLS; WPA2 protects the radio link, but do not use this prototype
on a shared/untrusted AP. Token remains in browser memory, not localStorage.
No credential changes, persistence, reboot, motor or audio API.
Accepted requests and successfully transferred LCD frames are distinct.
A successful transfer is not proof of visual appearance. Verify real screen,
client connectivity, RAM, and sustained drawing before claiming completion.

## Local integration
FT6336 touch, AW88298/I2S0 short PCM tones and monotonic countdown.
Tap outside upper-right to cycle expression; hold upper-right for three
seconds to start/stop a three-minute timer. AP UI supports 10–7200 seconds,
stop, volume and test tone. Timer works without Wi-Fi. Alarm repeats every
two seconds for up to 30 seconds; a submitted 60ms tone may finish after stop.
Hardware unavailable returns explicit error for audio requests.
No TTS, daily alarms, servo movement or persistent writes. Startup profile
is local. Verify physical sound, touch, memory and simultaneous Wi-Fi/LCD.

## Opt-in calibrated servo prototype
Default builds do not probe or power the servo bus. For an explicitly chosen
private test build, set boolean servo_enabled=true in the local JSON.
CI AP fixture compiles the opt-in path; never flash fixture credentials.
CoreS3 UART GPIO6/7, SCS IDs 1/2, dedicated second-core task.
Raw targets follow the existing stackchan-super calibration (pan zero 460,
pitch zero 620; center tilt 665), not reference BSP center 512.
Power/probe can energize hardware, but no torque-on or target command is
issued during probe. Both axes must respond. Each authenticated AP move
is restricted to one of five targets, bounded initial/target ranges and
120-step maximum delta; expired requests are discarded. Commands use a
500ms move duration, then read back both positions. Failure latches until
restart, with best-effort torque release. Successful motion holds torque;
no automatic follow, idle motion or alarm motion. A servo readback is not
physical visual verification. Actual dock revision, individual calibration,
power behavior, obstacle clearance and mechanics must be checked before
first opt-in write; no hardware test has been performed.

## IR experimental RMT path
Default disabled. Private configuration requires ir_confirmed=true,
ir_tx_pin and ir_rx_pin (distinct GPIO1/2). Confirm the actual external
Port A transmitter/receiver wiring and electrical compatibility before
enabling. No other pins or automatic IR transmission. AP fixture builds
both opt-in servo and IR, never flash dummy credentials.
Async RMT channel 0 TX / 4 RX, source clock 80 MHz, 1 us pulse timing,
filter threshold 80 source ticks (fits 8 bits), 15 ms idle boundary,
10 s receive deadline, 500 ms send deadline. 38 kHz assumed carrier
(not measured); TX carrier counts 702/1403 (~33% duty). Learn one frame
into one volatile RAM slot; previous valid frame retained on failed
capture. Capture buffer 192 symbols (reject full buffer), strict polarity
and duration validation. No persistent storage or multi-frame repeats.
Authenticated AP learn/send/clear only. Limit 500 ms between sends,
20 per 60 s. Verify actual RX/TX waveform and appliance response on
hardware; driver success does not establish emitted light or response.

## Microphone diagnostic profile
CoreS3 ES7210 at I2C 0x40; register sequence adapted from MIT M5Unified
fb20bf98cf73416bf15e004cd4b2237972900f7d (license included). I2S1 RX,
16 kHz, stereo PCM16, BCLK34/WS33/MCLK0/DIN14. The existing speaker shares
BCLK/WS, so private JSON mic_enabled=true requires authenticated AP
and disables the speaker path/amp gate. No simultaneous independent
masters. CI mic fixture is separate from servo/IR AP fixture.
Record only by explicit authenticated request, 250ms/16000 PCM bytes,
one volatile capture, left/right peak and authenticated 16044-byte WAV
download, clear or replace. No cloud upload or persistent file write.
DMA allocation checked; 1.5s watchdog latches timeout, without cancelling
an in-flight DMA future. Late completion discarded. Driver errors
retain buffer and RX owner until restart. No runtime recording/playback
switch or STT yet; validate clock, sample rate, channel order, actual
sound, memory/stack and privacy controls on physical hardware.

## Local AP gesture (prototype)
Hold the top-left 40x41 pixel area for three seconds, release before repeating. Top-right remains the timer. A valid dedicated AP SSID/password and web token must be provisioned privately; AP and any known STA credentials must differ for runtime AP startup. With mode=off and dedicated AP credentials, the radio is not initialized until the gesture. STA can switch to AP and return to STA. If no STA session is configured, stopping AP ends the network task; restart is required to open it again. Stop is a session outcome, not verified radio deinit. No flash write, QR, or visible menu yet; hardware touch coordinates and transitions remain unverified.

## AP QR display controls
After the first face frame and AP configuration, the setup QR appears for 60 seconds. Scan with a phone to join the dedicated AP, then open http://192.168.4.1/ and enter the separate token. Ordinary non-corner tap dismisses the visible QR. Hold the lower-left 40x40 pixel area for three seconds to reopen or close it while AP is active. No credential-bearing QR is generated outside AP state; only dedicated AP SSID/password are encoded. Screen is fully cleared on dismissal before face redraw. Physical decoding and touch placement must still be verified. The lower-left shortcut is not a drawn miniapp button.

## Native miniapp launcher (initial version)
Hold lower-right (x=280..319,y=200..239) for three seconds and release. Tap WIFI to request AP switching, QR to display connection QR when AP is active, TIMER to toggle the existing three-minute countdown, or BACK to return to the face. Labels are compact English bitmap text. Menu closes after 30 seconds or action (QR unavailable keeps menu open). Network state indicates software session state, not measured connectivity. Existing upper-left, upper-right and lower-left shortcuts remain. Hardware touch/display orientation and gesture behavior still need verification.


## Experimental Rust app-only flashing (kmac)

The previous "no automatic flash" policy still applies to CI and ordinary builds.
The explicitly approved local flash workflow now lives in flash-cores3.py.
Use the Rust branch in a separate checkout, with the espup environment loaded
and Python esptool v5 / pyserial installed. Use the independently recorded
CoreS3 MAC from the existing hardware identity or prior backup log (never
select a device only because it happens to be on ttyACM0).

    source "$HOME/export-esp.sh"
    python3 firmware-rust/device/flash-cores3.py check --mac EXPECTED_MAC --yes

Check builds a fresh local ELF, verifies its checksum, converts it to an
ESP32-S3 app image, checks secure boot / encryption, reads the entire flash
twice, verifies the original partition table MD5, and checks that the image
fits the unambiguous default application slot. It resets into ROM download
mode but never writes. Press RST to resume the old firmware.

    python3 firmware-rust/device/flash-cores3.py write --mac EXPECTED_MAC --yes

Write repeats all checks from scratch, writes only the app partition (no
erase-all, bootloader, partition table, OTA metadata, NVS or settings
replacement), then reads the entire 16 MiB back and checks the app and all
bytes outside the touched sectors. The device stays in download mode until
the serial collector asks for one physical RST press. Default log capture is
180 seconds, with ordered boot and two progressing face heartbeats required.
Visual appearance and real peripheral functionality remain manual checks.

Default build is Wi-Fi off and does not use CI fixture credentials. For an
explicit private config use --wifi-config "$HOME/.config/stackchan/wifi.json"
on check or write. Keep logs, ELF, flash images and backup paths private.
The existing scsettings partition is not created by this workflow. Servo,
IR and microphone diagnostic profiles should not be enabled on first boot.

If a write or boot test fails, the original full-flash backup is retained.
To restore, use the exact PRIVATE_LOG_DIR from the original pre-write run:

    python3 firmware-rust/device/flash-cores3.py restore --mac EXPECTED_MAC --backup /absolute/path/to/rust-flash-backup --yes

Restore checks the original manifest, two original reads, identity and
security reports; takes a new backup of the current device; writes the
original complete image and checks full byte-for-byte readback. Then press
RST and verify the original firmware manually. No automatic restore or
eFuse modification. Do not use any backup from another device.

Compatibility limitations: only the verified factory slot or default ota_0
with absent/erased OTA metadata is accepted. Nonempty OTA metadata, unexpected
flash capacity, encrypted/secure-boot devices, unknown layouts or insufficient
app space fail closed. Existing bootloader compatibility with Rust is not
proven by this structural check; actual boot and recovery must be validated
on the connected hardware. Do not override a failed gate by guessing offsets.
This workflow has not yet been exercised against the physical CoreS3.

## UI migration (supersedes independent four-corner launcher)
Tap the top-right menu icon for a 160px right Drawer; tap its left-side apps icon (x=232..275) for the launcher. Tap rows to open Wi-Fi or Timer; Back returns to the face. Tap outside Drawer to dismiss. QR remains local AP only and tap dismisses. No long holds required. Existing geometry/theme port is partial: English bitmap labels, static drawer, subset of app rows, no status clock/battery or original font/animation/scroll yet. Validate RGB565 color and touch on hardware before claiming parity.

## Repeated AP and idle face
Closing AP without a usable STA return switches to unconnected STA (radio remains initialized); open AP again from the existing Wi-Fi screen. Uncommitted profile changes are discarded. Flash writes remain disabled. Sleep face follows the original 10-minute dots and 30-minute Zzz overlay; touch or busy activity wakes it. The chip remains awake so alarms and timers continue. Physical verification required.

## Integrated local Rust update (supersedes earlier face-only instructions)
Run from the dedicated Rust checkout with the ESP Xtensa toolchain installed.

    bash firmware-rust/device/update-cores3.sh --write --yes --pr131 --local-ap

The updater fetches PR #131 from messpy, exports the fetched commit for the
tests and build, and keeps the working checkout in place. Add `--commit`
with a full SHA to require that exact PR tip. It finds and SHA256-verifies
local identity backups under `~/Stackchan_Projects/rust-backups`, then matches
both the USB serial identity and the ROM chip MAC. Backup discovery fails if
verified backups disagree or no independent identity is available.

Routine updates preserve existing settings at their recorded offset. The
runtime and backup tools recognize the original aligned tail entries and
the historically provisioned entry at `0xff9000`. With `--provision-settings`, the updater can restore a previous assignment
from a private same-chip recovery run. It verifies the two original reads,
the old app and table readbacks and the unchanged live legacy tail. It takes
a fresh double-read full backup before the app or table write. Only the
recorded table sector is written for the assignment, with a full comparison
of all other bytes afterwards. If there is no unique matching history, an
erased range alone cannot establish ownership.

After a recovered empty partition boots, settings remain empty until the
first explicit save. Existing Rust SCS2–SCS5 records are readable and an
updated save keeps the previous slot intact. Moddable preferences and
files are preserved on flash and are not imported into the Rust journal.

The private `--local-ap` profile starts with Wi-Fi off. After SHA256-verified
readback the updater resets via USB and checks ordered startup and progressing
face heartbeats. Step diagnostics and raw logs stay in private run directories.
`--check` performs planning without writing and resets back to the installed
app after the inspection.

## Legacy CoreS3 table and resume without rebuilding
Observed physical 16 MiB layout: nvs 0x9000/0x6000, phy_init 0xf000/0x1000, factory 0x10000/0xf90000, xs 0xfa0000/0x40000, storage 0xfe0000/0x10000. Accept checksum-less tables ONLY if every entry matches this exact sequence and the entire unused sector is erased. Invalid MD5 and any other checksum-less layout fail closed. For settings provisioning, a fresh double read, SHA256, chip identity, security and full readback are required. Only the dedicated settings entry may be appended. A prior private rust-flash run that never attempted write can be resumed via `flash-cores3.py write --resume-run PATH --mac EXPECTED_MAC --port /dev/ttyACM0 --yes`. It verifies the original ELF receipt and SHA256, reconverts the ELF, checks the result against the original BIN SHA256 and takes fresh backups. No Rust recompilation. Physical boot remains unverified.


## Simultaneous AP QR codes and browser categories (current behavior)

Like stackchan-super archive-web.js, the screen has a white background
and two simultaneous QR codes: left "1. 本体へ接続", right "2. 操作画面".
The left encodes dedicated WPA2 AP credentials only. The right encodes
http://192.168.4.1/ without credentials or a web token; the existing separate
web token entry remains necessary. When HTTP is not configured the right
column says unavailable instead. Each QR has a separate 152x152 region,
four-module quiet zone and integer scaling (at least 2 px/module for V10).
No DHCP-based switching or tabs. Only the bottom "戻る" button closes the
overlay; touching either QR does not dismiss it. The 60-second timeout,
reopen from Wi-Fi settings, AP exit and alarm priority remain unchanged.
No captive portal or external network is required.

The embedded browser page follows the stackchan-super
firmware/host/app/archive-web-page.js category order and color palette:
会話, カメラ・操作, 記録, 音声, 設定. Existing Rust API handlers and
authentication are retained. Head movement, expressions, IR and microphone
diagnostics are under control; speaker volume/test under audio; Wi-Fi
staging and timer under settings. Unsupported conversation, camera/LIVE,
SD records, custom audio, AI configuration and face editor controls are
explicitly disabled, not simulated. The user still enters the separate web
token. No legacy RPC, cloud service, CDN or credential persistence added.
Physical QR readability, browser rendering and hardware behavior remain
unverified.

## Experimental local camera LIVE
GC0308 at 0x21, CoreS3 official DVP pins, no XCLK output; dedicated LCD_CAM/DMA2 (audio DMA0, LCD DMA1). Sensor defaults adapted from esp32-camera v2.1.3 Apache-2.0; 1/5 sensor subsampling, RGB565 128x96. Authenticated same-origin POST /api/camera/frame captures only on request, strict 24576-byte frame length, 700ms DMA deadline, 400ms server minimum interval, 500ms browser gap. A cancelled HTTP request cannot free active DMA; task stops/clears its buffer and discards orphaned result. Browser canvas conversion, no external service, no recording, stop on tab switch/hidden page. Camera hardware configuration is attempted only on first authenticated request; no claim of sensor power gating, pixel order, sync correctness, FPS, DRAM margin, or visual output until physical acceptance. Existing AP-only token remains required. CI host tests and cross-build required before flash.

## Camera monitor UI parity with stackchan-super (31a06776)
The camera/control page now follows archive-web-page.js monitor section: begin/end monitor, camera/audio checkboxes, LIVE start/stop, preview beside the directional pad, LED and text-to-speech controls, capture/recording and image AI sections. Original element IDs and one-second post-frame interval retained. The monitor is currently a browser-local lifecycle; native authenticated one-frame API remains POST /api/camera/frame, RGB565 canvas, no original JPEG/session RPC. Audio LIVE, continuous hold-to-move servo, LEDs, TTS/subtitles, SD capture and image AI are visibly disabled, not simulated. Servo remains explicit bounded position commands, blocked during live if the last frame is older than 3 s. Leaving the category or hiding the document stops capture. Physical camera quality and concurrency remain unverified.


## Shared reminders, settings and peripheral checkpoint

The local alarm and timer now share a bounded eight-entry scheduler, ID-based
reservation cancellation, one ringing/audio owner and common notification
settings. Wall-clock alarms retain once/daily semantics, monotonic timers
do not depend on wall-clock corrections. The local and authenticated AP web
screens share the reservations; standard/low/high tones can be selected for
alarm, timer or both in the audio tab. Reservation and newly changed tone
settings take effect in RAM. Explicit save on a provisioned `scsettings`
partition persists alarms, tones and WAV paths as one verified record.
The legacy physical partition table has no `scsettings`; the app-only
flash workflow preserves that table.

SD uses read-only FAT32 sector access. GPIO35 switches between LCD DC and
SD MISO between LCD DMA transfers. Reminder WAV playback, fallback and touch
stop are documented in [COMMANDS.md](COMMANDS.md).

Audio: authenticated RAM-only canonical 24 kHz mono PCM16 WAV upload,
maximum 48,044 bytes (one second), 1024-byte sequential chunks, strict
header validation, explicit play/stop/status. Native speaker task converts
mono to stereo using the same DMA owner as alarms and yields priority to
ringing at chunk boundaries. AP exit cancels/discards the clip. No MP3,
long streaming, SD sound selection or simultaneous microphone/speaker.
Verify I2S rate, memory pressure, audible gaps and alarm priority in hardware.

Camera: authenticated one-frame snapshot uses the existing RGB565 capture;
the browser encodes a PNG and downloads to the phone. No SD save or video.
Servo: existing absolute directions plus explicit bounded 20-step relative
jog using readback, with calibrated limits and existing single owner/fault
release. No continuous hold, autonomous motion or hardware verification.

No merge, no flash, and no claim of hardware acceptance. All new changes
require current host tests and cross-build, then physical testing.

### Reuse a verified historical device identity

Instead of typing an independently recorded MAC, use
`--identity-backup /absolute/path/to/previous/rust-flash-run` in place of
`--mac` with update-cores3.sh. The selected directory must be a known backup
of the intended unit: checksums, two complete identical 16 MiB images,
partition data, and three matching historical MAC logs are required.
The original files are not changed. A fresh chip/security check,
double backup and app-only readback are still required before a write.
Never select an unknown backup or use the current USB chip to establish
its own expected identity.
