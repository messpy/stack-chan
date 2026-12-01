# CoreS3 voice memory for camera handoff

The CoreS3 private archive build previously left about 69 KiB of internal RAM
free while XiaoZhi voice transport requires 112 KiB before connection. The
admission limit remains unchanged. General allocations now favor PSRAM, reserve
96 KiB of internal RAM for explicitly internal/DMA allocations, and place
mbedTLS buffers in PSRAM. The 40 MHz PSRAM and 16 KiB camera DMA policies stay
unchanged because direct PSRAM camera DMA can corrupt frames on this display.

The change is intended to leave enough internal RAM for Opus, TLS, and native
task stacks while preserving camera capture. Confirm the actual admission
result and camera/voice recovery on the physical CoreS3 after flashing; a
successful build alone does not establish that runtime behavior.

## ESP32 camera teardown

The still-photo path closes the native camera before releasing the voice
session. The corresponding Moddable 10.0.2 patch lets the camera task handle
stop and close while streaming and retains the two-frame PSRAM configuration
used in device testing. The Archive updater and camera/voice CI build apply it
automatically. For a manual build, source the SDK environment and run
`bash scripts/patch-moddable-camera.sh` from `firmware/` once before building.

On the CoreS3, free internal RAM rose from 98,831 to 126,339 bytes after close.
A photo triggered over USB while XiaoZhi was listening saved to SD, then
XiaoZhi reconnected and resumed microphone upload. Recorded voice replay on
this build did not trigger a capture.
