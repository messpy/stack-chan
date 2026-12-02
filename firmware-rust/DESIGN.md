# Rust migration policy

Baseline: stackchan-super. Development: stackchan-super-rust (PR #127).

## Principles
- Preserve official face, existing mini-app UI and behavior; compare against baseline before migration.
- Rust firmware and HTTP server; HTML/CSS and minimal browser-only JavaScript. No XS runtime.
- Separate hardware adapters from testable core logic. Prefer maintained Rust drivers, bounded buffers and independent asynchronous tasks.
- Basic features must not depend on Wi-Fi, SD or external servers. Failures must degrade only affected features.

## Required behavior
- Default face, blink, gaze, idle/sleep and touch wake; configurable idle thresholds.
- Monotonic countdown timer, RTC-backed alarms, built-in notification sound. Phone time sync after authenticated Web access, NTP when available, RTC fallback; invalid time must not trigger alarms.
- Internal flash: Wi-Fi profiles, alarms, brightness, volume, AI settings and servo calibration. Validate partition layout, recover interrupted writes, protect credentials. SD optional for media, recordings and logs; never autoformat.
- Wi-Fi: multiple saved profiles, bounded retries, reconnect and AP fallback. Existing Wi-Fi mini-app is the UI reference. Manual AP start/stop without reboot; retain AP when returning to face; show SSID/password/IP and Wi-Fi and Web QR codes locally. Never embed admin token in URL. Basic tasks continue during mode changes.
- Camera, IR, audio, STT/TTS and AI: preserve baseline features where hardware permits; explicit offline fallback and unavailable states.

## Implementation order
1. RTC and phone sync, alarms, monotonic timer, autonomous expressions.
2. Persistent settings and Wi-Fi manager, mini-app AP controls and QR, Web settings.
3. SD/FAT, camera and IR parity.
4. Audio capture/playback, STT/TTS and AI integration.
5. Regression, failure injection, CoreS3 build and approved hardware verification.

## Acceptance gates
- Boot without SD or reachable Wi-Fi; face and local timer remain responsive.
- Alarm operates with valid RTC and no network; invalid RTC is reported. Clock correction never alters countdown duration.
- AP start/stop from mini-app, both QR codes readable by phone, authenticated settings and time sync work offline.
- Settings survive reboot and interrupted writes; missing SD does not block boot.
- Host tests and target CI pass; physical behavior verified separately. No stable merge or physical flash without approval; verify backup and recovery before flashing.

This is a target specification, not a claim that features are already implemented.
