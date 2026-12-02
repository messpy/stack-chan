# StackChan native feature API (revision 1)

## Architecture

The device API in `device/api.rs` is independent of HTTP. Local LCD actions
translate UI drafts to `api::execute(Command)`. The authenticated HTTP server
translates request routes to the same functions. Camera capture and prompts
are reusable native functions, not browser-side implementations. A future
voice/AI tool adapter must use these functions rather than accessing hardware
or reservation state directly. Local UI navigation remains local.

Current HTTP transport is the dedicated WPA2 AP, 192.168.4.1:80. Connect the PC
to that AP first. STA/LAN HTTP is **not** implemented. Do not port-forward
this server. HTTP is not TLS. The AP password and 32-character API token
must be different secrets; never put either in a URL or source control.

Every API request requires X-Stackchan-Token. For POST, supply
Origin: http://192.168.4.1; this preserves the existing same-origin policy
for browsers and works for curl and Python clients. GET /api/capabilities
discovers the contract. Status endpoints distinguish hardware readiness;
202 means accepted, not physical completion.

## Routes

| Method | Path | Meaning |
|---|---|---|
| GET | /api/capabilities | API contract and limitations |
| GET | /api/status | Local runtime and peripheral status |
| POST | /api/camera/frame | Capture one RGB565 big-endian 128x96 frame, 24576 bytes |
| GET | /api/camera/status | Camera availability and busy |
| POST | /api/ai/text | UTF-8 plain text, max 192 bytes, offline answer JSON |
| GET | /api/ai/status | Provider availability |
| POST | /api/timer/start/{seconds} | Add 10..7200s timer |
| POST | /api/timer/stop | Cancel all timers |
| POST | /api/reminders/alarm/{hour}/{minute}/{daily or once} | Add JST alarm |
| GET | /api/reminders | List IDs and live reservations |
| POST | /api/reminders/cancel/{id} | Cancel one reservation |
| POST | /api/reminders/alarm-cancel-all | Cancel all alarms |
| POST | /api/reminders/stop-ringing | Stop currently ringing reminders |
| POST | /api/reminders/sound/{timer or alarm or both}/{0..2} | Built-in notification selection |
| GET | /api/reminders/sounds | Current notification selection |
| POST | /api/expression/{name} | Expression |
| POST | /api/head/{direction} | Absolute direction |
| POST | /api/head/jog/{direction} | Bounded relative movement |
| POST | /api/volume/{0..100} | Volume |
| POST | /api/sound/test | Test tone |
| POST | /api/audio/begin/{bytes} | Stage bounded WAV in RAM |
| POST | /api/audio/chunk/{offset} | Binary upload, max 1024 bytes, sequential offsets |
| POST | /api/audio/play | Play uploaded WAV |
| POST | /api/audio/stop | Cancel queued playback; in-flight one-shot may finish |
| GET | /api/audio/status | Playback/upload state |
| POST | /api/mic/record | Test capture |
| POST | /api/mic/clear | Clear capture |
| GET | /api/mic/wav | Capture WAV |
| POST | /api/ir/learn | Learn signal |
| POST | /api/ir/send | Send signal |
| POST | /api/ir/clear | Clear RAM signal |
| GET | /api/clock | Clock state |
| POST | /api/clock/sync/{epoch seconds}/{offset minutes} | Sync clock |
| POST | /api/wifi/upsert | Body SSID + newline + WPA2 password |
| POST | /api/wifi/remove | Body SSID |
| GET | /api/wifi/stage | Staging state and storage availability |
| POST | /api/wifi/cancel | Cancel staging |
| POST | /api/settings/save | Explicit settings save and reboot |
| POST | /api/settings/save/wifi | Same, with plaintext credential consent |

## PC example (Bash)

Connect to the device AP and use an independently known token. Avoid shell
history containing the token. These calls affect the actual device when
hardware and firmware are ready.

```bash
read -rsp 'StackChan API token: ' TOKEN; echo
BASE=http://192.168.4.1
sc() {
  curl --fail-with-body --silent --show-error --max-time 10 \
    -H "X-Stackchan-Token: $TOKEN" -H "Origin: $BASE" "$@"
}
sc "$BASE/api/capabilities"
sc "$BASE/api/status"
# Explicit operations; uncomment only when intended:
# sc -X POST "$BASE/api/camera/frame" -o camera.rgb565
# sc -H 'Content-Type: text/plain; charset=utf-8' --data-binary '今何時？' "$BASE/api/ai/text"
# sc -X POST "$BASE/api/reminders/alarm/7/30/daily"
# sc -X POST "$BASE/api/timer/start/180"
unset TOKEN
```

Image conversion on PC can use Pillow: read 24576 bytes, convert each
big-endian RGB565 word to RGB888, then save PNG. No JPEG claim.

## Incomplete functions and verification

Generative AI providers, voice assistant integration, camera/AI local UI,
SD filesystem access and long streaming audio are not complete. No LAN
server or USB transport. Settings save requires explicit partition
provisioning, shutdown confirmation, readback, and reboot; credentials are
not encrypted at rest. Internal notification melodies and one-second WAV
use a single DMA submission to avoid repeated TX FIFO reset; physical
sound quality and memory margin are not verified. The prior 60ms per-chunk
path must not be reintroduced for continuous music. Long SD playback needs
an independently tested continuous buffered DMA design.

New firmware builds and physical tests must pass before use; this document
describes implemented source-level routes, not verified hardware behavior.


## v1 incremental API (appearance, AP, health, jobs and events)

All endpoints require the existing token; POST also requires the AP Origin.
These endpoints coexist with legacy routes. The HTTP server remains AP-only.

| Method | Path | Meaning |
|---|---|---|
| GET | /api/v1/display/status | Configured idle thresholds, status bar, actual face stage |
| POST | /api/v1/display/config/{drowsy}/{sleep}/{show or hide} | Apply appearance policy in RAM |
| POST | /api/v1/system/wake | Request wake from idle face |
| GET | /api/v1/wifi/status | Wi-Fi session and link state |
| POST | /api/v1/wifi/ap/start | Desired AP state on |
| POST | /api/v1/wifi/ap/stop | Desired AP state off; HTTP connection will disappear |
| GET | /api/v1/system/health | Observed peripheral readiness; CPU/RAM unavailable |
| POST | /api/v1/jobs/camera | Queue camera capture |
| POST | /api/v1/jobs/prompt | Queue text prompt (offline only, UTF-8 max 192 bytes) |
| GET | /api/v1/jobs/{id} | Poll job phase |
| GET | /api/v1/jobs/{id}/answer | Read completed text answer |
| POST | /api/v1/jobs/{id}/frame | Consume completed RGB565 frame |
| POST | /api/v1/jobs/{id}/cancel | Cancel queued job only |
| POST | /api/v1/jobs/{id}/release | Release terminal job |
| GET | /api/v1/events/{seq} | Last 16 command outcomes and job completions after sequence |

Idle stages are measured from inactivity, default 600 and 1800 seconds.
0 disables the individual stage; nonzero values must be 10..86400 seconds,
and both enabled stages must be strictly ordered. Touch, menus, QR, ringing,
and selected active hardware reset idle. This is a face/idle policy, NOT
ESP32 light/deep sleep or power gating. Hidden face status bar is temporarily
revealed by a tap for five seconds. Local settings offer presets; web/API
supports arbitrary valid values. Explicit settings save persists the SCS5
appearance fields and reboots, if a dedicated settings partition exists.
SCS2/SCS3/SCS4 records decode with default appearance. Actual flash
provisioning and physical reboot/restore remain unverified.

One asynchronous job or retained result at a time, with a 60-second terminal
retention limit; release a finished job to queue another immediately.
Camera result ownership is transferred on the explicit frame POST; a lost
response cannot be retried without a new capture. Running jobs cannot yet
be cancelled. Camera runtime still requires AP mode. No generative AI yet.
Events are volatile, reset at boot, and contain no credentials, prompt text
or images. Accepted commands do not imply hardware completion.

This is a partial implementation of the proposed API architecture. LAN/STA
HTTP, USB/BLE/MCP, full streaming DMA, automation rules, generic resource
arbitration, watchdog recovery and detailed CPU/RAM metrics are pending.

## Rust AP host MCP bridge (experimental)

On kmac, connect to the device's dedicated AP and run
`python3 firmware-rust/device/rust-mcp-bridge.py check`.
This uses the existing private mode-0600 AP configuration, never prints its
token and does not touch USB. For opt-in local MCP service, set a separate
random alphanumeric `STACKCHAN_MCP_TOKEN` (at least 32 characters) in the
host environment and run the script with `serve`. It binds only
127.0.0.1:8090, accepts JSON-RPC POST /mcp with Authorization: Bearer <local token>,
rejects browser Origin requests, and does not replace or restart legacy Hub.
Configure the client with this token. Existing skill authentication and actual
end-to-end compatibility are not verified. Stop any old Hub before binding
the same port; never expose the bridge externally.

Six bounded tools: clock_now, reminder_list, timer_create, alarm_create,
reminder_cancel, alarm_stop. They use the native AP API, verify registration
by listing IDs, and avoid duplicate alarms with identical time/repeat.
Rust supports the next occurrence only, RAM reservations, built-in tones,
and no stored title or per-alarm filename. No automatic retry after an
ambiguous POST error. No SD playback tool is advertised.

## Long WAV groundwork

The no_std FAT32 reader supports bounded read-only sector access, UTF-16
long filenames, short names, and fragmented files. The canonical WAV
header parser accepts long 24 kHz mono PCM16 data without allocating the
whole file; the one-second HTTP upload limit remains unchanged. The PCM
staging ring handles backpressure, wrap, EOF padding and counts producer
starvation, NOT hardware DMA underruns. The offline SD alarm experiment connects this core to shared SPI and
continuous I2S DMA, as described below. Hardware sound quality and
memory headroom must be verified before release.

## Offline SD music alarm (experimental, separate persistent reservation)

One explicit music alarm is stored on the FAT32 card in root `SCALARM.TXT`.
Two UTF-8 lines: `once <JST date converted to Unix epoch seconds>` or
`daily HH:MM`, followed by the absolute card path of a canonical 24 kHz
mono signed PCM16 WAV (up to 900 seconds). Use the host preparation tool
instead of computing epoch manually. Existing legacy WAV assets are under
`/stackchan/`; encrypted legacy library labels are not decoded or guessed.
The native ringing screen displays HH:MM, the file basename, and Stop.
ASCII and supported kana are rendered; other missing glyphs show '?'.
Long names are clipped to the screen width.

Power off the CoreS3 before removing the card. On kmac, inspect the exact
mounted FAT32 root using lsblk/findmnt and use:
```bash
python3 firmware-rust/device/prepare-sd-alarm.py --sd-root /path/to/card --list
python3 firmware-rust/device/prepare-sd-alarm.py --sd-root /path/to/card --file 'music/song.wav' --at 07:10
# The previous command is a dry run. Add --yes only after checking file/time.
```
By default this selects the next occurrence once; `--date YYYY-MM-DD`
fixes the date, `--daily` is explicit recurrence. A different existing
manifest requires --replace and is backed up. Eject safely and reinsert
before boot. No partition changes, vault decryption, SD formatting, or
file renaming. The manifest persists when the card is present at boot;
without the card at boot, it cannot be restored. If the manifest loads
but WAV is invalid/unreadable, the alarm uses the built-in melody.
A once alarm already due when booting is not replayed. Stop dismisses
the occurrence; cancel-all disarms until restart (delete/replace the
manifest on a PC for permanent cancellation). Existing RAM/Flash
reminders remain distinct and use built-in tones.

GET /api/sd-alarm and MCP sd_alarm_status read state, next_due_ms,
filename, media_valid and producer_starvations. The SD alarm is not
part of the old eight-slot reservation list. The firmware does not
modify the SD manifest over MCP, USB or HTTP. AP is only needed to
query it, not to run the alarm.

The LCD task is sole runtime SPI owner. Before every sector, LCD CS and
SD CS go high, GPIO35 output is disabled and MISO enabled; after card
release clocks, restore display bus frequency and DC. The I2S task
keeps one 16,368-byte circular DMA transfer, produces silence when idle,
and consumes 8 KiB of mono staging PCM. Stop and EOF can leave up to
a DMA buffer (~171 ms) of already queued sound; actual tail and
underruns must be measured. This changes idle power use and the LCD
BSP; require four-profile build, real shared-pin/SPI checks, sound
test, reboot/RTC test and physical stop before flashing for daily use.
No hardware success is claimed from source tests.


## Onboard music alarm (no card removal)

The SD card remains read-only and installed in CoreS3. The catalogue covers
root, /stackchan, /music, up to 48 validated canonical WAVs; scan is bounded
and marked partial when limited. An encrypted legacy library label is NOT
decoded; use actual names and 10-second on-device audition. Catalogue IDs
are boot-local; save uses the exact path, never just a numeric ID.

- GET /api/sd/files/0 (pages of four, follow next).
- POST /api/sd/preview/{index} (up to ten seconds, no schedule change).
- POST /api/reminders/stop-ringing (stop audition/ringing).
- POST /api/sd-alarm/save (UTF-8 two-line manifest text, max 300 bytes,
  future once epoch seconds or daily HH:MM and exact path).
- POST /api/sd-alarm/disable (persist disabled, reboot).
- GET /api/sd-alarm (verify source=flash, Armed, exact path, next_due_ms,
  media_valid=true, rtc_persisted=true, persistent=true after reboot).

Web Audio tab and MCP sd_files, sd_preview, sd_alarm_create, sd_alarm_status,
sd_alarm_disable implement these operations. AP token/Origin rules apply.
Save requires verified RTC, dedicated scsettings partition, no active timers
or playback, no staged Wi-Fi edit, at least 60 seconds before occurrence.
Save acceptance is NOT persistence: controlled radio shutdown, checked
two-slot flash write and software reset follow. Reconnect AP after restart
and verify; never retry an ambiguous commit automatically.

SCS6 settings extend SCS5 from 640 to 960 bytes, decode SCS2–SCS5, and use
the existing two 4 KiB slots with generation and CRC. Explicit flash
settings override an optional SCALARM.TXT; disable overrides it too. Without
a provisioned partition, catalogue and audition work but save refuses.
The existing update-cores3.sh accepts explicit --provision-settings:
only exact verified legacy partition table and erased 8 KiB at 0xFF9000 are
eligible; already provisioned layout is preserved. This flag is NOT
implicit. Requires full backup, identity/security checks and full readback,
and user approval of the partition-table change. No NVS/vault/SD writes.
Without SD at reboot a flash-configured alarm falls back to built-in tone.
The older PC-mounted manifest method is optional, not required.

Existing provisioned settings at 0xFF0000 remain supported and are never relocated automatically. New provisioning at 0xFF9000 preserves the occupied 0xFF0000–0xFF8FFF region observed on the physical unit. An erased range is not proof that legacy firmware never uses it; review legacy reservations before approving provisioning. Full backup and readback remain mandatory.
