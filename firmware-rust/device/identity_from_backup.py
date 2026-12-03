"""Recover expected chip identity from a previously verified local backup.

Never reads a connected device, never rewrites the manifest, and never accepts
a MAC from the device about to be flashed as the expected identity.
"""
import sys
from pathlib import Path
from backup_check import macs, sha256, partition_table

CAPACITY = 16 * 1024 * 1024
FILES = ("flash.bin", "verify.bin", "partition-table.bin", "partition-table.json")

def expected_mac(run):
    run = Path(run)
    if not run.is_dir():
        raise ValueError("known backup directory missing")
    entries = (run / "SHA256SUMS").read_text().splitlines()
    if len(entries) != len(FILES):
        raise ValueError("unexpected backup manifest")
    for name in FILES:
        path = run / name
        if not path.is_file() or path.is_symlink():
            raise ValueError("missing or unsafe backup file: " + name)
        if sha256(path) + "  " + name not in entries:
            raise ValueError("backup checksum mismatch: " + name)
    a, b = run / "flash.bin", run / "verify.bin"
    if a.stat().st_size != CAPACITY or b.stat().st_size != CAPACITY or sha256(a) != sha256(b):
        raise ValueError("independent backup reads differ or size is not 16 MiB")
    with a.open("rb") as f:
        f.seek(0x8000)
        table = f.read(4096)
    if table != (run / "partition-table.bin").read_bytes():
        raise ValueError("partition table backup differs")
    partition_table(table, CAPACITY)
    identities = []
    for name in ("flash-id.log", "backup.log", "verify.log"):
        values = macs((run / name).read_text(errors="replace"))
        if len(values) != 1:
            raise ValueError("backup chip identity missing or ambiguous: " + name)
        identities.append(next(iter(values)))
    if len(set(identities)) != 1:
        raise ValueError("historical chip identity mismatch")
    return identities[0]

def discover_backup(base):
    """Select the newest verified backup only when all valid identities agree."""
    valid = []
    base = Path(base)
    for run in (base, *base.glob("*")):
        if run.is_symlink() or not run.is_dir():
            continue
        try:
            valid.append((run.stat().st_mtime, run, expected_mac(run)))
        except (OSError, ValueError):
            continue
    if not valid:
        raise ValueError("expected exactly one historical CoreS3 identity; none verified")
    if len({mac for _, _, mac in valid}) != 1:
        raise ValueError("expected exactly one historical CoreS3 identity; backups identify multiple devices")
    return max(valid)[1]


def auto_mac(base):
    return expected_mac(discover_backup(base))


if __name__ == "__main__":
    try:
        if len(sys.argv) == 3 and sys.argv[1] == "--auto":
            print(auto_mac(sys.argv[2]))
        elif len(sys.argv) == 2 and sys.argv[1] == "--discover":
            print(discover_backup(Path.home() / "Stackchan_Projects/rust-backups"))
        elif len(sys.argv) == 2:
            print(expected_mac(sys.argv[1]))
        else:
            raise ValueError("one previously verified backup directory required")
    except (OSError, ValueError) as e:
        print("[FATAL] STEP=HISTORICAL_IDENTITY REASON=" + str(e), file=sys.stderr)
        sys.exit(1)
