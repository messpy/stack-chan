"""Historical identity tests; synthetic files only, no connected device."""
import hashlib
import shutil
from pathlib import Path
import tempfile
import unittest
from backup_check import LEGACY_CORES3, sha256
from identity_from_backup import auto_mac, discover_backup, expected_mac, FILES, CAPACITY
import struct

MAC = "aa:bb:cc:dd:ee:ff"

class HistoricalIdentityTests(unittest.TestCase):
    def setUp(self):
        self.temp=tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root=Path(self.temp.name)
        table=b"".join(struct.pack("<HBBII16sI",0x50aa,k,s,o,n,name.encode(),f)
                       for name,k,s,o,n,f in LEGACY_CORES3).ljust(4096,b"\xff")
        for name in ("flash.bin","verify.bin"):
            with (self.root/name).open("wb") as f:
                f.truncate(CAPACITY)
                f.seek(0x8000)
                f.write(table)
        (self.root/"partition-table.bin").write_bytes(table)
        (self.root/"partition-table.json").write_text("[]")
        for name in ("flash-id.log","backup.log","verify.log"):
            (self.root/name).write_text("MAC: "+MAC+"\n")
        (self.root/"SHA256SUMS").write_text("".join(sha256(self.root/name)+"  "+name+"\n" for name in FILES))
    def test_identity(self):
        original=(self.root/"SHA256SUMS").read_bytes()
        self.assertEqual(expected_mac(self.root),MAC)
        self.assertEqual((self.root/"SHA256SUMS").read_bytes(),original)
    def test_discovery_refuses_conflicting_verified_devices(self):
        first = self.root / "rust-flash-first"
        first.mkdir()
        for f in self.root.iterdir():
            if f.is_file():
                f.rename(first / f.name)
        self.assertEqual(discover_backup(self.root), first)
        second = self.root / "rust-flash-other"
        shutil.copytree(first, second)
        for name in ("flash-id.log", "backup.log", "verify.log"):
            (second / name).write_text("MAC: 11:22:33:44:55:66\n")
        with self.assertRaisesRegex(ValueError, "multiple devices"):
            discover_backup(self.root)

    def test_reject_mismatch(self):
        (self.root/"verify.log").write_text("MAC: 11:22:33:44:55:66\n")
        with self.assertRaisesRegex(ValueError,"identity mismatch"):
            expected_mac(self.root)
    def test_reject_corruption(self):
        with (self.root/"flash.bin").open("r+b") as f:f.write(b"changed")
        with self.assertRaisesRegex(ValueError,"checksum mismatch"):
            expected_mac(self.root)

    def test_auto_single_identity(self):
        duplicate = self.root / "duplicate"
        duplicate.mkdir()
        for name in (*FILES, "SHA256SUMS", "flash-id.log", "backup.log", "verify.log"):
            shutil.copyfile(self.root / name, duplicate / name)
        self.assertEqual(auto_mac(self.root), MAC)

    def test_auto_ambiguous_identity(self):
        duplicate = self.root / "duplicate"
        duplicate.mkdir()
        for name in (*FILES, "SHA256SUMS", "flash-id.log", "backup.log", "verify.log"):
            shutil.copyfile(self.root / name, duplicate / name)
        for name in ("flash-id.log", "backup.log", "verify.log"):
            (duplicate / name).write_text("MAC: 11:22:33:44:55:66\n")
        with self.assertRaisesRegex(ValueError, "exactly one"):
            auto_mac(self.root)

    def test_auto_corrupt_only(self):
        (self.root / "SHA256SUMS").write_text("invalid")
        with self.assertRaisesRegex(ValueError, "exactly one"):
            auto_mac(self.root)

if __name__=="__main__":unittest.main()
