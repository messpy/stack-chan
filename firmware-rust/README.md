# StackChan Super Rust — core migration

This is a dependency-free, allocation-free Rust library for host-independent
policy and signal-processing code. It is **not** yet a flashable CoreS3 firmware.
The original firmware/ tree is unchanged.

## Host test

From the repository root, using Rust 1.85 or newer:

    cargo test --manifest-path firmware-rust/Cargo.toml
    cargo check --manifest-path firmware-rust/Cargo.toml --release

The tests are added but have not been executed at the time of this commit.
There is no ESP32 toolchain, physical device, or hardware benchmark in this change.

## Existing feature mapping (stackchan-super at 31a06776)

| Current source / feature | Rust implementation | Remaining integration |
| --- | --- | --- |
| archive-memory-policy.js | policy::voice_memory_admission | native heap probes; error/identity policies |
| archive-offline-policy.js | policy::OfflinePolicy | UI and network state, persistence, local TTS |
| archive-idle-policy.js | policy::IdlePolicy | face eligibility/render, power and touch |
| archive-reminder-time.js, archive-timer-ui.js | daily due/JST clock, Countdown | persisted jobs, notifications, sound/motion, UI |
| archive-ai-schedule.js | AiSchedule and ScheduleTracker | persistence, readiness, async apply/results |
| archive-playback-buffer.js | playback::PlaybackBuffer | queue ownership, DMA completion, native drain and codecs |
| archive-ir.js | infrared::validate_record, validate_pins, SendLimiter | RMT driver, learning, persistence, multi-frame validation, confirmation |
| archive-camera-diff.js | camera grayscale and image difference | camera driver, pose, monitoring interval, event notification |
| archive-offline.js, archive-voice-command-policy.js | offline_text, typed Command/Controller | full text and KoeAct schema validation, model runtime, TTS, hardware execution |
| official face, drawer, touch, motion, lighting, power | not ported | board drivers, assets, rendering parity |
| archive direct chat, Gemini, Ollama, web and HTTP, USB, vault, SD, Wi-Fi, history, speaker registration | not ported | protocol, drivers, persistence and security parity |
| mini-apps, mods, RFID, image/face editor, LAN monitoring, vision | not ported | feature inventory and native integration |

The typed voice controller is not a JSON or STT boundary; untrusted input must
be validated before constructing commands. IR sends and power decisions are
not device operations. Unknown/unported functionality must not report success.
Playback offsets must be PCM16-aligned and the producer must reserve a sample;
the queue/DMA ownership stage is still required. Camera code expects exact
176x144 little-endian RGB565. Offline parsing intentionally normalizes actual
whitespace. Schedule inputs must be local epoch minutes in JST. The Rust
implementation requires comparison against the existing JS tests and hardware
traces before claiming behavioral equivalence.

## Next gates

1. Run host tests and cross-check reference fixtures.
2. Compare ESP-IDF Rust and esp-hal/Embassy on actual CoreS3 drivers and select
   the supported board backend. No pin/driver assumptions beyond existing IR validation.
3. Implement native boot, memory diagnostics, official face and device drivers.
4. Integrate all current services and test real hardware and recovery; retain
   the original build as rollback. No flash/merge until separately approved.
