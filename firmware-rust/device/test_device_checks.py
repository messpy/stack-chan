import hashlib
import struct
import unittest
from check_boot import validate, validate_late_capture, STAGES
from backup_check import partition_table, macs, LEGACY_CORES3

def boot():
    return "\n".join("[startup] "+x for x in STAGES) + "\n" + "\n".join(
        f"[face] state=alive updated_frames={n*100} uptime_ms={n*30000} window_frames=100 window_ms=30000 avg_draw_ms=4 max_draw_ms=8"
        for n in (1,2))

class Checks(unittest.TestCase):
    def test_boot(self):
        self.assertEqual(validate(boot()), (60000,200))
    def test_stack_panic_before_first_marker(self):
        with self.assertRaisesRegex(ValueError, "startup stack out of range"):
            validate("ESP-ROM\nstack pointer out of range: sp=0x1234\n")
    def test_missing_heartbeat(self):
        with self.assertRaises(ValueError):
            validate(boot().rsplit("\n",1)[0])
    def test_reset(self):
        with self.assertRaises(ValueError):
            validate(boot()+"\nrst:0x1")
    def test_order(self):
        with self.assertRaises(ValueError):
            validate(boot().replace(STAGES[2], "missing"))
    def test_late_capture(self):
        evidence = "\n".join(
            f"[face] state=alive updated_frames={n*190} uptime_ms={n*30010} window_frames=190 window_ms=30010 avg_draw_ms=14 max_draw_ms=307"
            for n in (1,2,3))
        self.assertEqual(validate_late_capture(evidence), (90030,570))
        with self.assertRaises(ValueError):
            validate(evidence)
        for bad in (evidence+"\nrst:0x1", evidence+"\n[startup] component=display state=done", evidence.rsplit("\n",1)[0], evidence+"\n[FATAL] error"):
            with self.assertRaises(ValueError):
                validate_late_capture(bad)
    def test_partition(self):
        entry = struct.pack("<HBBII16sI", 0x50aa, 0, 0, 0x10000, 0x100000, b"factory", 0)
        checksum = b"\xeb\xeb" + b"\xff"*14 + hashlib.md5(entry).digest()
        sector = (entry+checksum).ljust(4096,b"\xff")
        self.assertEqual(partition_table(sector, 16*1024*1024)[0]["label"],"factory")
        with self.assertRaises(ValueError):
            partition_table(sector[:40]+b"X"+sector[41:],16*1024*1024)
    def test_legacy_exact_layout_only(self):
        rows = b"".join(struct.pack("<HBBII16sI", 0x50aa, k, s, o, n, name.encode(), f)
                        for name,k,s,o,n,f in LEGACY_CORES3)
        sector = rows.ljust(4096,b"\xff")
        self.assertEqual(partition_table(sector, 16*1024*1024)[2]["offset"],0x10000)
        for pos in (0, 4, 32*2+8, 32*3+12, 0x200):
            bad = bytearray(sector)
            bad[pos] ^= 1
            with self.assertRaises(ValueError):
                partition_table(bad,16*1024*1024)
        with self.assertRaises(ValueError):
            partition_table(sector,32*1024*1024)
        # A corrupt MD5 record must not be accepted as legacy.
        wrong=(rows+b"\xeb\xeb"+b"\xff"*14+b"\x00"*16).ljust(4096,b"\xff")
        with self.assertRaisesRegex(ValueError,"MD5 mismatch"):
            partition_table(wrong,16*1024*1024)
    def test_mac(self):
        self.assertEqual(macs("MAC: AA:BB:CC:DD:EE:FF"),{"aa:bb:cc:dd:ee:ff"})

if __name__ == "__main__":
    unittest.main()
