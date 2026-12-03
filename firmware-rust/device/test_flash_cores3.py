"""Host-only regression tests; never access USB or invoke esptool."""
import hashlib
import importlib.util
from pathlib import Path
import struct
import unittest
import tempfile
from types import SimpleNamespace
from unittest.mock import Mock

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
        for candidate in flash.SETTINGS_ENTRIES:
            data[candidate[3]]=0
        with self.assertRaisesRegex(ValueError,"not erased"):
            flash.settings_table(data)
        for candidate in flash.SETTINGS_ENTRIES:
            data[candidate[3]]=0xff
        data[0x8000:0x9000]=table
        self.assertIsNone(flash.settings_table(data))
        self.assertEqual(flash.select_app(data,797056)["offset"],0x10000)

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


class UpdateBackupTests(unittest.TestCase):
    def session(self, before, provision=False, corrupt=False):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        session = flash.Session.__new__(flash.Session)
        session.run = Path(tmp.name)
        session.mac = "aa:bb:cc:dd:ee:ff"
        session.args = SimpleNamespace(provision_settings=provision)
        session.identity = Mock()
        session.security = Mock()
        session.backup = Mock(return_value=before)
        def esp(name, command, offset, length, path):
            self.assertEqual(command, "read-flash")
            if length == "ALL":
                data = before
            else:
                start = int(offset, 16)
                data = before[start:start+int(length, 16)]
                if corrupt:
                    data = bytes([data[0] ^ 1]) + data[1:]
            path.write_bytes(data)
            return "MAC: " + session.mac
        session.esp = Mock(side_effect=esp)
        return session

    def test_normal_update(self):
        before = fixture()
        session = self.session(before)
        self.assertEqual(session.update_backup(5000), before)
        session.backup.assert_not_called()
        self.assertEqual((session.run / "app-before.bin").read_bytes(), before[0x10000:0x12000])
        self.assertTrue((session.run / "app-backup.json").is_file())

    def test_mismatch_stops(self):
        session = self.session(fixture(), corrupt=True)
        with self.assertRaisesRegex(ValueError, "reads differ"):
            session.update_backup(5000)
        self.assertFalse((session.run / "app-backup.json").exists())

    def test_unverified_provision_is_blocked(self):
        before = bytearray(b"\xff" * flash.CAPACITY)
        before[0] = before[0x10000] = 0xe9
        for i, (name, k, sub, base, size, flags) in enumerate(flash.LEGACY_CORES3):
            struct.pack_into("<HBBII16sI", before, 0x8000 + i*32,
                             0x50aa, k, sub, base, size, name.encode(), flags)
        session = self.session(bytes(before), provision=True)
        with self.assertRaisesRegex(ValueError, "ownership unverified"):
            session.update_backup(5000)
        session.backup.assert_not_called()
        self.assertFalse((session.run / "app-backup.json").exists())


    def test_restore_verified_app(self):
        before = fixture()
        session = self.session(before)
        session.update_backup(5000)
        session.flash = Mock(return_value=before)
        session.boot = Mock()
        session.restore_app(session.run)
        session.flash.assert_called_once_with(session.run / "restore-app.bin", 0x10000)
        session.boot.assert_called_once()

    def test_restore_corrupt_backup_refused(self):
        session = self.session(fixture())
        session.update_backup(5000)
        (session.run / "app-before.bin").write_bytes(b"\x00" * 8192)
        session.flash = Mock()
        with self.assertRaisesRegex(ValueError, "checksum mismatch"):
            session.restore_app(session.run)
        session.flash.assert_not_called()

    def test_restore_changed_partition_refused(self):
        session = self.session(fixture())
        session.update_backup(5000)
        session.backup.return_value = fixture(app_size=0x300000)
        session.flash = Mock()
        with self.assertRaisesRegex(ValueError, "partition table changed"):
            session.restore_app(session.run)
        session.flash.assert_not_called()


if __name__ == "__main__":
    unittest.main()
