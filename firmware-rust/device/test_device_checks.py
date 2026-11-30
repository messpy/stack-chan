import hashlib
import struct
import unittest
from check_boot import validate, STAGES
from backup_check import partition_table, macs

def boot():
    return "\n".join("[startup] "+x for x in STAGES) + "\n" + "\n".join(
        f"[face] state=alive updated_frames={n*100} uptime_ms={n*30000} window_frames=100 window_ms=30000 avg_draw_ms=4 max_draw_ms=8"
        for n in (1,2))

class Checks(unittest.TestCase):
    def test_boot(self):
        self.assertEqual(validate(boot()), (60000,200))
    def test_missing_heartbeat(self):
        with self.assertRaises(ValueError):
            validate(boot().rsplit("\n",1)[0])
    def test_reset(self):
        with self.assertRaises(ValueError):
            validate(boot()+"\nrst:0x1")
    def test_order(self):
        with self.assertRaises(ValueError):
            validate(boot().replace(STAGES[2], "missing"))
    def test_partition(self):
        entry = struct.pack("<HBBII16sI", 0x50aa, 0, 0, 0x10000, 0x100000, b"factory", 0)
        checksum = b"\xeb\xeb" + b"\xff"*14 + hashlib.md5(entry).digest()
        sector = (entry+checksum).ljust(4096,b"\xff")
        self.assertEqual(partition_table(sector, 16*1024*1024)[0]["label"],"factory")
        with self.assertRaises(ValueError):
            partition_table(sector[:40]+b"X"+sector[41:],16*1024*1024)
    def test_mac(self):
        self.assertEqual(macs("MAC: AA:BB:CC:DD:EE:FF"),{"aa:bb:cc:dd:ee:ff"})

if __name__ == "__main__":
    unittest.main()
