"""Validate serial evidence, never infer screen appearance from logs."""
import re
import sys
from pathlib import Path

STAGES = (
    "component=boot state=begin profile=local",
    "component=power state=done",
    "component=display state=done",
    "component=face-task state=spawned",
    "component=face-first-frame state=done",
)

def validate(log):
    lines = log.splitlines()
    starts = [i for i, line in enumerate(lines) if STAGES[0] in line]
    if not starts:
        for line in lines:
            if "stack pointer out of range:" in line:
                raise ValueError("Core 0 startup stack out of range before first boot marker")
    if len(starts) != 1:
        raise ValueError(f"expected exactly one face-only boot, found {len(starts)}")
    lines = lines[starts[0]:]
    if any(re.search(r"\[FATAL\]|panicked at|Guru Meditation|(?:watchdog|brownout).*reset|rst:0x|component=boot state=begin", line, re.I)
           for line in lines[1:]):
        raise ValueError("fatal error or reset after boot")
    cursor = 0
    for stage in STAGES:
        while cursor < len(lines) and stage not in lines[cursor]:
            cursor += 1
        if cursor == len(lines):
            raise ValueError("missing ordered stage: " + stage)
        cursor += 1
    beats = heartbeats(lines[cursor:])
    if len(beats) < 2 or beats[-1][0] < 60000:
        raise ValueError("need at least two progressing heartbeats (60 seconds)")
    return beats[-1]

def heartbeats(lines):
    beats = []
    for line in lines:
        if "[face] state=alive" not in line:
            continue
        fields = dict(re.findall(r"(\w+)=(\d+)", line))
        keys = ("uptime_ms", "updated_frames", "window_frames", "window_ms", "avg_draw_ms", "max_draw_ms")
        if not all(k in fields for k in keys):
            raise ValueError("heartbeat lacks measurement fields")
        uptime, total, count, duration, avg, maximum = (int(fields[k]) for k in keys)
        if count <= 0 or duration < 30000 or avg > maximum or total < count:
            raise ValueError("invalid or inactive drawing window")
        if beats and (uptime <= beats[-1][0] or total <= beats[-1][1]):
            raise ValueError("heartbeat not progressing")
        beats.append((uptime, total))
    return beats

def validate_late_capture(log):
    """Liveness only, not proof of ordered startup or a fresh reset."""
    lines = log.splitlines()
    if any(re.search(r"\[FATAL\]|panicked at|Guru Meditation|(?:watchdog|brownout).*reset|rst:0x|component=boot state=begin", line, re.I)
           or "[startup]" in line for line in lines):
        raise ValueError("late capture cannot override startup/reset evidence")
    beats = heartbeats(lines)
    if len(beats) < 3 or beats[-1][0] - beats[0][0] < 60000:
        raise ValueError("late capture requires three progressing heartbeats spanning 60 seconds")
    return beats[-1]

def main():
    if len(sys.argv) != 2:
        print("usage: python3 check_boot.py SERIAL_LOG", file=sys.stderr)
        return 2
    try:
        uptime, frames = validate(Path(sys.argv[1]).read_text(errors="replace"))
    except (OSError, ValueError) as exc:
        print("[FATAL] STEP=BOOT_LOG REASON=" + str(exc), file=sys.stderr)
        return 1
    print(f"[INFO] PASS STEP=BOOT_LOG uptime_ms={uptime} updated_frames={frames}")
    print("[INFO] Physical screen appearance and hardware compatibility remain manual checks")
    return 0

if __name__ == "__main__":
    sys.exit(main())
