"""Host-only regression tests; never access USB or invoke esptool."""
import hashlib
import importlib.util
from pathlib import Path
import struct
import tempfile
from unittest.mock import Mock
import unittest

spec = importlib.util.spec_from_file_location("flash_cores3", Path(__file__).with_name("flash-cores3.py"))
flash = importlib.util.module_from_spec(spec)
spec.loader.exec_module(flash)


def fixture(ota=False, active=False, app_size=0x200000):
    data = bytearray(b"\xff" * flash.CAPACITY)
    data[0] = 0xe9
    data[0x10000] = 0xe9
    entries = [struct.pack("<HBBII16sI", 0x50aa, 0, 0x10 if ota else 0,
                           0x10000, app_size, b"app", 0)]
    if ota:
        entries.append(struct.pack("<HBBII16sI", 0x50aa, 1, 0, 0xe000, 0x2000, b"otadata", 0))
        if active:
            data[0xe000] = 1
    table = b"".join(entries)
    table += b"\xeb\xeb" + b"\xff"*14 + hashlib.md5(table).digest()
    data[0x8000:0x8000+len(table)] = table
    return bytes(data)


class FlashPlanTests(unittest.TestCase):
    def test_factory_and_default_ota(self):
        for ota in (False, True):
            self.assertEqual(flash.select_app(fixture(ota), 12345)["offset"], 0x10000)

    def test_physical_legacy_layout(self):
        from backup_check import LEGACY_CORES3
        data=bytearray(b"\xff"*flash.CAPACITY)
        data[0]=data[0x10000]=0xe9
        table=b"".join(struct.pack("<HBBII16sI",0x50aa,k,s,o,n,name.encode(),f)
                       for name,k,s,o,n,f in LEGACY_CORES3)
        data[0x8000:0x8000+len(table)]=table
        app=flash.select_app(data,797056)
        self.assertEqual((app["offset"],app["size"]),(0x10000,0xf90000))
    def test_settings_partition_plan_preserves_legacy_and_rejects_nonempty_gap(self):
        from backup_check import LEGACY_CORES3, SETTINGS_ENTRY, partition_table
        data=bytearray(b"\xff"*flash.CAPACITY)
        data[0]=data[0x10000]=0xe9
        rows=b"".join(struct.pack("<HBBII16sI",0x50aa,k,s,o,n,name.encode(),f)
                      for name,k,s,o,n,f in LEGACY_CORES3)
        data[0x8000:0x8000+len(rows)]=rows
        table=flash.settings_table(data)
        self.assertEqual(table[:len(rows)],rows)
        self.assertEqual(partition_table(table,len(data))[-1]["offset"],SETTINGS_ENTRY[3])
        data[0xff0000]=0
        with self.assertRaisesRegex(ValueError,"not erased"):
            flash.settings_table(data)
        data[0xff0000]=0xff
        data[0x8000:0x9000]=table
        self.assertIsNone(flash.settings_table(data))
        self.assertEqual(flash.select_app(data,797056)["offset"],0x10000)

    def test_range_preflight_reads_only_boot_metadata(self):
        data = fixture(ota=True)
        reads = []
        def read(offset, size):
            reads.append((offset, size))
            return data[offset:offset + size]
        app = flash.select_app_ranges(data[0x8000:0x9000], 12345, read)
        self.assertEqual(app["offset"], 0x10000)
        self.assertEqual(reads, [(0, 4096), (0xe000, 8192), (0x10000, 4096)])

    def test_active_ota_refused(self):
        with self.assertRaisesRegex(ValueError, "nonempty OTA"):
            flash.select_app(fixture(True, True), 12345)

    def test_large_app_and_corrupt_table_refused(self):
        with self.assertRaisesRegex(ValueError, "exceeds"):
            flash.select_app(fixture(), 0x200001)
        bad = bytearray(fixture())
        bad[0x8004] ^= 1
        with self.assertRaises(ValueError):
            flash.select_app(bad, 12345)

    def test_only_app_sectors_may_change(self):
        old = fixture()
        new = bytearray(old)
        image = b"\xe9" * 5000
        app = flash.select_app(old, len(image))
        new[0x10000:0x10000+len(image)] = image
        flash.compare_app_write(old, new, app, image)
        new[0x9000] = 0
        with self.assertRaisesRegex(ValueError, "outside"):
            flash.compare_app_write(old, new, app, image)

    def test_corrupt_app_readback_refused(self):
        old = fixture()
        with self.assertRaisesRegex(ValueError, "readback differs"):
            flash.compare_app_write(old, old, flash.select_app(old, 100), b"\0" * 100)

    def test_settings_readback_uses_the_settings_capture(self):
        with tempfile.TemporaryDirectory() as temp:
            session = flash.Session.__new__(flash.Session)
            session.run = Path(temp)
            session.mac = "aa:bb:cc:dd:ee:ff"
            session.identity = Mock()
            session.security = Mock()
            def esp(name, *args):
                if name == "settings-readback":
                    args[-1].write_bytes(b"settings readback")
                return "MAC: " + session.mac
            session.esp = esp
            (session.run / "after.bin").write_bytes(b"initial app readback")
            table = session.run / "settings-partition.bin"
            table.write_bytes(b"settings")
            self.assertEqual(session.flash(table, 0x8000, "settings-"), b"settings readback")

    def test_security_fail_closed(self):
        ok = "Secure Boot: Disabled\nFlash Encryption: Disabled\n"
        flash.security_ok(ok)
        for bad in ("", ok.replace("Boot: Disabled", "Boot: Enabled"), ok + "USB Access: Disabled\n",
                    ok.replace("Encryption: Disabled", "Encryption: Enabled")):
            with self.assertRaises(ValueError):
                flash.security_ok(bad)

    def test_image_chip_id(self):
        image = bytearray(24)
        image[0], image[12] = 0xe9, 9
        flash.check_image(image)
        image[12] = 0
        with self.assertRaisesRegex(ValueError, "ESP32-S3"):
            flash.check_image(image)


if __name__ == "__main__":
    unittest.main()
