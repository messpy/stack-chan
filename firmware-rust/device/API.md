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
