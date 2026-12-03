"""Check two independent flash reads and decode the existing ESP-IDF table.
No flash/serial access. No partition contents or credentials printed.
"""
import hashlib
import json
import re
import struct
import sys
from pathlib import Path

def sha256(path):
    h = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()

# Only the exact 16 MiB legacy CoreS3 layout observed in the physical
# double-read backup is accepted without an MD5 record. Unknown legacy layouts
# remain rejected; an invalid MD5 never falls back to this compatibility path.
LEGACY_CORES3 = (
    ("nvs", 1, 2, 0x9000, 0x6000, 0),
    ("phy_init", 1, 1, 0xf000, 0x1000, 0),
    ("factory", 0, 0, 0x10000, 0xf90000, 0),
    ("xs", 0x40, 1, 0xfa0000, 0x40000, 0),
    ("storage", 1, 0x82, 0xfe0000, 0x10000, 0),
)

# Preserve the legacy aligned layouts and the historically provisioned offset.
SETTINGS_ENTRY = ("scsettings", 1, 0x40, 0xff0000, 0x2000, 0)
SETTINGS_ENTRIES = (
    ("scsettings", 1, 0x40, 0xff9000, 0x2000, 0),
    *(("scsettings", 1, 0x40, offset, 0x2000, 0)
      for offset in range(0xff0000, 0x1000000, 0x2000)),
)
LEGACY_LAYOUTS = (LEGACY_CORES3, *(LEGACY_CORES3 + (entry,) for entry in SETTINGS_ENTRIES))


def pack_entry(row):
    name, kind, subtype, offset, size, flags = row
    return struct.pack("<HBBII16sI", 0x50aa, kind, subtype, offset, size, name.encode("ascii"), flags)

def partition_table(blob, flash_size):
    if len(blob) != 0x1000:
        raise ValueError("partition table sector length")
    entries = []
    verified = False
    for i in range(0, 0xC00, 32):
        entry = blob[i:i+32]
        if entry[:2] == b"\xeb\xeb":
            if entry[2:16] != b"\xff" * 14 or hashlib.md5(blob[:i]).digest() != entry[16:]:
                raise ValueError("partition MD5 mismatch")
            verified = True
            if blob[i+32:] != b"\xff" * (len(blob)-i-32):
                raise ValueError("unexpected bytes after partition checksum")
            break
        if entry == b"\xff" * 32:
            actual = tuple((e["label"], e["type"], e["subtype"], e["offset"], e["size"], e["flags"]) for e in entries)
            if flash_size != 16 * 1024 * 1024 or actual not in LEGACY_LAYOUTS:
                raise ValueError("unknown checksum-less partition layout")
            if blob[:i] != b"".join(map(pack_entry, actual)):
                raise ValueError("noncanonical legacy partition entries")
            if blob[i:] != b"\xff" * (len(blob)-i):
                raise ValueError("unexpected data after legacy partition table")
            verified = True
            break
        if entry[:2] != b"\xaa\x50":
            raise ValueError("invalid partition entry or missing checksum")
        _, kind, subtype, offset, size, label, flags = struct.unpack("<HBBII16sI", entry)
        name = label.split(b"\0", 1)[0].decode("ascii")
        if not name or any(e["label"] == name for e in entries) or not size or offset < 0x9000 or offset % 0x1000 or size % 0x1000 or offset + size > flash_size:
            raise ValueError("invalid partition range")
        if any(offset < e["offset"] + e["size"] and e["offset"] < offset + size for e in entries):
            raise ValueError("overlapping partitions")
        entries.append(dict(label=name, type=kind, subtype=subtype, offset=offset, size=size, flags=flags))
    if not verified or not any(e["type"] == 0 for e in entries):
        raise ValueError("no verified application partition")
    return entries

def macs(text):
    return {m.lower() for m in re.findall(r"\bMAC(?: address)?\s*:\s*((?:[0-9a-f]{2}:){5}[0-9a-f]{2})", text, re.I)}

def verify(run, expected):
    expected = expected.lower()
    for name in ("flash-id.log", "backup.log", "verify.log"):
        if macs((run / name).read_text(errors="replace")) != {expected}:
            raise ValueError("USB chip identity missing or changed: " + name)
    found = re.findall(r"Detected flash size:\s*(\d+)\s*MB\b", (run / "flash-id.log").read_text(), re.I)
    if len(found) != 1 or int(found[0]) not in (4, 8, 16, 32, 64):
        raise ValueError("flash size not established")
    size = int(found[0]) * 1024 * 1024
    a, b = run / "flash.bin", run / "verify.bin"
    if a.stat().st_size != size or b.stat().st_size != size:
        raise ValueError("flash read length mismatch")
    digest = sha256(a)
    if digest != sha256(b):
        raise ValueError("two independent reads differ; do not flash")
    with a.open("rb") as stream:
        stream.seek(0x8000)
        sector = stream.read(0x1000)
    entries = partition_table(sector, size)
    if sector[32*len(entries):32*len(entries)+2] == b"\xff\xff":
        print("[WARN] Exact legacy CoreS3 partition layout matched; no table MD5; independent full-flash SHA256 verified")
    (run / "partition-table.bin").write_bytes(sector)
    (run / "partition-table.json").write_text(json.dumps(entries, indent=2) + "\n")
    (run / "SHA256SUMS").write_text(
        f"{digest}  flash.bin\n{digest}  verify.bin\n" +
        f"{sha256(run / 'partition-table.bin')}  partition-table.bin\n" +
        f"{sha256(run / 'partition-table.json')}  partition-table.json\n")
    print(f"[INFO] PASS STEP=BACKUP_VERIFY size_bytes={size} partitions={len(entries)}")
    print("[INFO] Backup integrity verified; recovery and security configuration still require review")

if __name__ == "__main__":
    try:
        if len(sys.argv) != 3:
            raise ValueError("usage: backup_check.py RUN EXPECTED_MAC")
        verify(Path(sys.argv[1]), sys.argv[2])
    except (OSError, ValueError, UnicodeError) as exc:
        print("[FATAL] STEP=BACKUP_VERIFY REASON=" + str(exc), file=sys.stderr)
        sys.exit(1)
