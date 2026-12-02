# Feature migration and physical acceptance
Reference: stackchan-super at 31a067763e3d2f8d46826a85bd6ec97990a6dd7e.
A trait, stub, simulation or successful build is not feature parity.
No automatic flash or merge. Source implementation, CI and hardware acceptance are separate.

| Family | Current Rust scope | Remaining |
|---|---|---|
| Boot, official face | native LCD, geometry, animation | physical comparison, frame timing and memory |
| Touch | basic gestures | menu/drawer, full gesture parity |
| Audio | PCM planner, test tone, volume, opt-in ES7210 capture/WAV | real mic/speaker, runtime switching, streaming DMA, codecs, lip sync, audible dropout |
| Timer | countdown, short tone, AP controls | real expiry/stop, full UI |
| Alarm/reminder/clock | time arithmetic | RTC/NTP, scheduler, persistence, sound/motion/UI |
| Wi-Fi | STA/AP profiles, DHCP | runtime switch, scan, secure settings, NTP |
| Web | authenticated AP expression/local controls | full settings, storage, session/transport review |
| Servo | opt-in calibrated five-direction AP control, bounded readback | real calibration/power, safe limits, idle/touch/alarm motion |
| IR | opt-in async RMT TX/RX, single volatile frame and AP controls | real wiring/waveform, multi-frame, 12 records, storage, voice commands |
| Camera/vision | image analysis | native sensor, capture, monitoring, vision API/UI |
| STT/KoeAct/enrollment | interface, text commands | mic, local model, providers, enrollment |
| TTS | interface | local speech assets, online backend, streaming |
| AI | schedule, interface | Gemini, Ollama, realtime, direct chat, tools, history/settings |
| Offline speech | text routing | ASR/TTS and fallback, command parity |
| USB/BLE/peer/MCP | pending | transport, authorization, parity |
| Storage/vault/SD | pending | partition design, persistence, secrets, migration |
| UI/miniapps/mods | pending | menus, browser, image/face editor, LAN monitor, MOD strategy |
| Power/lighting/memory | idle/admission | telemetry, power policy, sleep/wake, LEDs |
| Release | build and read-only backup | partition fit, security, restore, hardware acceptance |

Final test on kmac: identify USB and chip MAC; verify partition and flash
security, double-read backup and SHA256; verify recovery and image fit.
Use dedicated approved Rust flashing workflow, not old JS script.
Capture serial boot and sustained logs; test each feature with real hardware,
measure RAM and audio quality; retain production rollback. Never upload
credentials/backups. This checklist is not certification.

## Wi-Fi staging checkpoint
Authenticated AP endpoints accept one validated profile change in RAM, expose staging status, and allow cancellation. This does not change the active profile or write flash. The browser settings form is deferred until a verified commit flow exists. The esp-radio 0.18 controller Drop implementation logs deinit failure without returning it: do not use Drop alone as proof of radio shutdown. Flash commit requires a verified shutdown result and credential protection review. No hardware validation yet.

## Storage recovery and DHCP deadline
The settings store distinguishes erased from corrupt/unsupported records. It recovers an intact slot after interrupted updates, but refuses to erase if neither slot is valid and any slot is damaged. Host fault-injection tests cover interrupted program, recovery, unchanged writes, and fail-closed behavior. STA now leaves a continuously associated link without DHCP after 30 seconds (15-second notice), allowing the existing next-profile/AP fallback policy. This does not prove radio deinitialization; Flash commit remains disabled. The physical driver and credential protection still require validation.

## Browser Wi-Fi staging UI
The AP browser now provides SSID/password fields, authenticated staging, cancellation and status polling. It clears the password field on submission and failure, uses POST bodies, never uses browser storage, and warns against real credentials during this prototype. No apply/save action exists; actual Wi-Fi and flash remain unchanged. JavaScript runs only on the phone browser. Host Node tests simulate the browser controls and API responses; hardware verification remains pending.

## Local AP gesture checkpoint
Native three-second upper-left hold requests AP start/stop without interfering with upper-right timer. Off-at-boot can wait for an explicit request with valid private AP credentials. STA can return from AP. AP-only shutdown is terminal until restart; no claim of verified radio deinit. No flash writes, QR display or visible miniapp yet. Host gesture regression tests and CoreS3 CI are required.

## AP QR interaction
The existing native QR uses dedicated AP credentials (no STA password or web token), four-module quiet zone and the LCD's existing band buffer. A lower-left three-second hold now toggles QR while AP is active; ordinary tap dismisses the visible QR before expression changes. The 60-second timeout and AP exit clear the full screen. No hardware scan test or visible miniapp buttons yet. Flash remains disabled.

## Local miniapp launcher
Right-bottom three-second hold opens a native monochrome menu, with AP toggle, QR (AP only), three-minute timer toggle, and back. Existing face shortcuts remain. Shared menu hitboxes/rasterization are host-tested; the face task exclusively owns the LCD, and closes/clears the launcher on QR transition, action or 30-second timeout. No heap framebuffer, JS runtime, flash write or new radio driver. Menu labels are English bitmap text. Full miniapp parity and hardware acceptance remain open.

## Existing UI migration checkpoint (supersedes custom launcher)
Reference pinned to stackchan-super 31a06776: theme.ts, chat-status-bar.ts, drawer.ts, mini-app.ts, mini-app-launcher.ts. Native RGB565 chrome now uses existing 44px AppBar, rightmost menu and apps buttons, 160px right Drawer starting at y=14, 44px rows and launcher top inset 8. Tap release and >6px movement cancellation replace runtime corner-hold gestures. Wi-Fi and timer open separate app views, with Back to Face. Face uses existing renderer. Current subset uses English bitmap text and static drawer, not original Japanese font, all original actions, scrolling, animation, battery/status/clock, or pixel-identical parity. Hardware color order, display and touch remain to be verified. No flash write or merge.

## Existing UI migration — font, icons and status
Reference stackchan-super 31a06776. Use the existing k8x12.ttf font at build time; only the needed 12px UI and 24px clock bitmap glyphs are included in Rust firmware. AppBar, row icons and back icon geometry are derived from controls.ts. Display local HH:MM after phone sync, --:-- before sync; STA connected requires link and DHCP observation, AP means configured session only. No invented battery measurement. Remaining: real battery driver, original full Drawer registration/options/order and scrolling/180ms animation, original settings views/keyboard, app catalog and full app interactions, Chinese font/localization, audio/face/servo/IR/camera capabilities and visual/hardware parity. Unimplemented functions must remain unavailable. No flash or merge.

## Original Drawer item migration
Default registration sequence from on-context-created.ts is represented with original choice/toggle/action row heights and Japanese labels. Face and emotion choice pages use Back and selected values; only SimpleFace and five supported emotions are operable. Test sound uses the existing runtime; unavailable features are muted and do not dispatch actions. Camera and LED are listed as disabled placeholders even where the original conditionally registers them; exact hardware-conditional registration remains open. Swipe release scrolls the drawer, clamped to content; continuous drag/180ms slide animation remain open. AP/settings shortcut and alarm placeholder follow the baseline items. Full settings, miniapp registry and all backend feature parity are not claimed.

## Local application migration
Fix CoreS3 E0308 cache tuple mismatch by sharing a single render key. Port timer button geometry from archive-timer-ui.js and alarm geometry from archive-alarm-ui.js; timer presets and 10..7200 second adjustment, countdown, single RAM-only JST wall alarm, daily/once, reservation cancellation and local volume slider. Alarm requires phone clock sync and rejects stale forward clock jumps; both use existing bounded sound queue. No persistent reminders, RTC restoration, full reservation history, alarm auto-popup, multi-job scheduler or exact settings parity. Settings root offers working Wi-Fi AP and volume, unavailable language/timezone shown muted. Physical device and CI still require validation.

## Launcher and local peripheral integration
Launcher scrolls to source-backed app names; only implemented destinations are enabled. IR app uses source send/settings button geometry and existing opt-in single-slot runtime; send success means driver completion, not appliance confirmation. Multi-slot selection is not implemented. Servo opens explicit direction controls guarded by existing calibration/opt-in runtime; not the original automatic test sequence. Mic local controls deferred because AP WAV streaming assumes a single request owner. Fix 100..120 minute display and lock alarm draft while armed. AI, conversation, camera, additional faces, battery, RTC, flash commit and full native settings are still not complete.

## RTC and battery
Native BM8563 UTC BCD calendar read at boot and write only after explicit authenticated phone clock sync, checked with readback. Invalid BCD, invalid calendar, stopped oscillator or VL flag rejected. JST is used after RTC restore because the RTC does not store timezone. AXP2101 chip ID, battery presence and 0..100 percent checked before displaying battery; read-only polling every five seconds. Internal I2C single-core synchronous transactions; no power control register writes. RTC persistence and battery measurement require physical acceptance. Flash settings commit remains disabled, RTC does not persist alarms or timezone.

## Manual offline clock
Original archive-local-clock UI from archive-offline.js: year/month/day/hour/minute selection, +/- and save. Calendar clamps invalid day when month/year changes. Saves JST to UTC RTC via existing queue and displays pending/success/failure only after readback. Shortcut added to launcher and Drawer (original nests the clock in the offline app). RTC Web status now reflects verified storage, and API date validation uses RTC supported range. Fix missing MUTED import from previous host CI. No full offline-app voice behavior, timezone persistence, flash settings commit, or physical validation.

## Ringing screen and glyph regression
Original archive-alarm-ringing red stop button appears on timer/alarm ringing and restores the previous screen after dismissal or automatic timeout. While ringing it takes precedence over QR; STOP cancels both active sounds but retains the next daily alarm. A DMA tone already in progress is not cancelled. Generate glyph coverage from the UI sources automatically. This does not implement a multi-reservation scheduler, flash persistence, full UI parity or hardware acceptance.

## Repeatable AP and original idle overlay
AP stop with no return-to-STA target now uses checked esp-radio set_config(AP -> disconnected STA) to remove AP mode, without connecting. Network owner stays initialized, waits for local request, then restarts AP. If AP was entered by manual STA request, resume saved STA; fallback AP exit parks instead of auto-opening the failed AP again. Discard uncommitted profile candidates on AP exit. This is NOT radio deinitialization and does not permit Flash writes. Original 10/30 minute idle policy and sleep-mask/three dots/Zzz coordinates ported from archive-idle-face.js; touch, expression requests, navigation, busy I/O and alarm reset idle. No ESP deep sleep, power cut, or automatic servo movement. Physical AP beacon disappearance and sleep/wake still require acceptance.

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
settings are RAM-only; the SCS3 snapshot extends SCS2 with two tone fields
and legacy decoding. Boot restores the stored tone fields if a valid settings
partition exists. Actual settings writes remain disabled. In particular the
legacy physical partition table has no scsettings partition, and esp-radio
0.18 Drop does not provide verified deinitialization; do not enable a live
flash write or silently store unencrypted Wi-Fi passwords.

SD: probe at boot before LCD takes SPI2/DMA ownership. SD CS stays high
afterward. CRC-checked read-only SD v2 block access and FAT32 boot-sector
recognition only, not a mounted filesystem. No runtime bus switching,
file listing, writes, or SD audio playback. No SD is a nonfatal result.
Verify display and card probe on actual CoreS3 before enabling more features.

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
