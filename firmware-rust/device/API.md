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

## Long WAV reminder playback

The read-only FAT32 reader streams canonical 24 kHz mono PCM16 WAV and
supports UTF-16 long filenames. LCD DMA and SD share SPI2 under one owner.
I2S circular DMA uses a fixed buffer independent of file size. A failed file
falls back to the next configured source. The HTTP upload limit remains one
second. The direct USB CLI and explicit settings save are in [COMMANDS.md](COMMANDS.md).

## Experimental USB RPC (Issue #130)

USB is independent of Wi-Fi. A private config may specify a 32 lowercase hex
`usb_token`; if omitted the existing web_token is used. Empty disables USB.
Use a separate USB token for USB-only builds with mode off. No credentials in CI.
Host: install pyserial, close other serial monitors, then run
`python3 firmware-rust/device/rust-mcp-bridge.py check --usb /dev/ttyACM0`.
The same option works with serve. Requests are newline JSON objects containing
id (u32), token, method, path, and an optional UTF-8 file on sound mutations; responses are newline @SC JSON with matching id,
ok and result/error. Only clock and reminder/timer routes are allowed. No
legacy Hub wire compatibility is claimed. No automatic retry after timeout.
Alarm registration remains RAM-only until explicit settings save. Build and
physical USB validation are required before use.

### SD audio directory listing over USB

Send an authenticated `GET /api/sd/audio` with an optional `file` directory
path (default `/sd`, maximum 360 UTF-8 bytes). The result contains `items`
with `name`, `kind` (`directory` or `file`), and `bytes`, plus a `next`
cursor or null. For the next page send the numeric `cursor` without
`file`. A new scan replaces the previous cursor. Pages may be empty
and still have a continuation. Files are filtered by the WAV or MP3
extension. The API neither plays audio nor changes SD contents.


### Rename an SD audio entry over USB

Use authenticated `POST /api/sd/audio/rename` with `file` (the exact existing
long path) and `name` (the new ASCII filename in the same directory).
Success returns `{"renamed":true}` after sector readback. The operation
preserves the FAT short alias and file contents. It refuses collisions,
referenced filenames, and changes requiring more than one directory sector.
If write verification fails, list the directory before retrying.

### Upload files to FAT32 over authenticated USB

Start with `POST /api/sd/upload/start`, providing `name` (final basename),
`size` (file bytes, maximum 4,294,967,295), and optional `file` (an existing
SD directory, default `/sd`). The reply contains the effective `name`,
`cursor`, and `offset: 0`. Leading non-ASCII names receive `file-`.

Send `POST /api/sd/upload/chunk` with that cursor, the acknowledged byte
`offset`, and standard Base64 `data` for up to 2,048 bytes. Wait for each
acknowledgment. Finish with `POST /api/sd/upload/finish`, sending the cursor
and unsigned `crc32` of the complete decoded file. Success returns
`{"saved":true}`. To cancel use `POST /api/sd/upload/abort` and the cursor.
There is no automatic retry of a write or ambiguous finish.
