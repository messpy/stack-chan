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
