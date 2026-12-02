# StackChan Super Rust

Native firmware migration: `stackchansuperrust` is the development branch;
the original `firmware/` remains the reference and rollback source.

## Architecture

- `src/face/`: eye, mouth, expression, pose, animation and band renderer.
- `src/audio/`: PCM playback buffer planner.
- `src/stt/`, `src/tts/`: distinct allocation-free interface definitions;
  recognizer and synthesizer implementations are pending.
- `src/ai/`: AI scheduling and a conversation interface; providers pending.
- `src/voice/`: offline text routing and typed command policy, not STT/TTS.
- `src/camera/`, `src/infrared/`: pure image analysis and IR validation.
- `src/memory/`, `src/network/`, `src/power/`: memory admission,
  offline policy, idle policy.
- `src/apps/`: timer, alarm and reminder time logic.
- `src/system/`: common error type and JST clock.
- `src/motion/`, `src/storage/`, `src/touch/`, `src/ui/`: reserved
  boundaries, no implementation yet.
- `src/policy/`, `src/playback/`: compatibility facades, no duplicate logic.
- `device/`: pinned reference BSP, native face-only entrypoint, device
  adapter, build/backup/log tools. See [device/README.md](device/README.md).

Keep pure logic independent of hardware. A device task owns peripheral
access; STT/TTS/AI backends must return explicit errors rather than fake
success. Offline use is the default design direction. Interface traits
are preliminary synchronous boundaries, not a claim of network or model
support; async/streaming adapters are future work.

## Test

    cargo +stable test --manifest-path firmware-rust/Cargo.toml
    cargo +stable check --manifest-path firmware-rust/Cargo.toml --release

Previous face-only cross-builds succeeded. The reorganization must pass
host and CoreS3 CI before physical testing. No actual boot or screen
parity verified. Existing JS feature parity remains incomplete. No flash
or merge automatically. See the device README for backup and acceptance.
