"""Host-only regression tests; never access USB or invoke esptool."""
import hashlib
import importlib.util
from pathlib import Path
import struct
import tempfile
from unittest.mock import Mock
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
    def test_settings_partition_plan_preserves_occupied_legacy_gap(self):
        from backup_check import LEGACY_CORES3, SETTINGS_ENTRIES, SETTINGS_ENTRY, pack_entry, partition_table
        data = bytearray(b"\xff" * flash.CAPACITY)
        data[0] = data[0x10000] = 0xe9
        rows = b"".join(map(pack_entry, LEGACY_CORES3))
        data[0x8000:0x8000+len(rows)] = rows
        legacy_offset = SETTINGS_ENTRY[3]
        preferred_offset = next(entry[3] for entry in SETTINGS_ENTRIES if entry[3] == 0xff9000)
        data[legacy_offset] = 0x12
        # Mark all aligned candidates occupied, leaving the historical
        # 4 KiB-aligned pair erased. Use a byte outside that pair in overlaps.
        for entry in SETTINGS_ENTRIES[:-1]:
            base = entry[3]
            data[base + (0x1000 if base == 0xffa000 else 0)] = 0x12
        table = flash.settings_table(data)
        self.assertEqual(table[:len(rows)], rows)
        self.assertEqual(partition_table(table, len(data))[-1]["offset"], preferred_offset)
        self.assertEqual(data[legacy_offset], 0x12)
        with self.assertRaisesRegex(ValueError, "no supported erased"):
            flash.settings_table(data, (SETTINGS_ENTRY,))
        for entry in SETTINGS_ENTRIES:
            data[entry[3] + 0x1000] = 0
        with self.assertRaisesRegex(ValueError, "no supported erased"):
            flash.settings_table(data)
        data[legacy_offset] = 0xff
        data[legacy_offset + 0x1000] = 0xff
        fallback = flash.settings_table(data)
        self.assertEqual(partition_table(fallback, len(data))[-1]["offset"], legacy_offset)

    def test_existing_layouts_preserve_settings_without_reading_data(self):
        from backup_check import LEGACY_CORES3, SETTINGS_ENTRIES, SETTINGS_ENTRY, pack_entry, partition_table
        rows = b"".join(map(pack_entry, LEGACY_CORES3))
        for entry in SETTINGS_ENTRIES:
            sector = (rows + pack_entry(entry)).ljust(flash.SECTOR, b"\xff")
            read = Mock(side_effect=AssertionError("must not inspect or migrate existing settings"))
            self.assertEqual(partition_table(sector, flash.CAPACITY)[-1]["offset"], entry[3])
            self.assertIsNone(flash.settings_table_ranges(sector, read))
            read.assert_not_called()
        with self.assertRaisesRegex(ValueError, "not supported by the selected firmware"):
            flash.settings_table_ranges(
                (rows + pack_entry(SETTINGS_ENTRIES[-1])).ljust(flash.SECTOR, b"\xff"),
                read, (SETTINGS_ENTRY,))

    def test_exported_legacy_source_limits_provisioning(self):
        from backup_check import SETTINGS_ENTRIES, SETTINGS_ENTRY
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            script = root / "firmware-rust/device/backup_check.py"
            script.parent.mkdir(parents=True)
            script.write_text(f"SETTINGS_ENTRY = {SETTINGS_ENTRY!r}\n")
            self.assertEqual(flash.source_settings_entries(root), (SETTINGS_ENTRY,))
            script.write_text(f"SETTINGS_ENTRY = {SETTINGS_ENTRY!r}\nSETTINGS_ENTRIES = {SETTINGS_ENTRIES!r}\n")
            self.assertEqual(flash.source_settings_entries(root), SETTINGS_ENTRIES)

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

    def test_unverified_provision_is_blocked_even_with_erased_tail(self):
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaisesRegex(ValueError, "no unique same-chip"):
                flash.recoverable_settings(Path(tmp), "aa:bb:cc:dd:ee:ff",
                    b"\xff" * flash.SECTOR, b"\xff" * 65536, flash.SETTINGS_ENTRIES)

    def test_legacy_migration_requires_verified_history_and_unchanged_tail(self):
        from backup_check import pack_entry
        from identity_from_backup import FILES
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            history = root / "rust-flash-history"
            history.mkdir(mode=0o700)
            mac = "aa:bb:cc:dd:ee:ff"
            legacy = b"".join(map(pack_entry, flash.LEGACY_CORES3))
            sector = legacy.ljust(flash.SECTOR, b"\xff")
            original = bytearray(b"\xff" * flash.CAPACITY)
            original[0] = original[0x10000] = 0xe9
            original[0x8000:0x9000] = sector
            original[0xff0000] = 0x12
            app = b"\xe9" + b"\x00" * 127
            after_app = bytearray(original)
            after_app[0x10000:0x10000+len(app)] = app
            table = (legacy + pack_entry(flash.SETTINGS_ENTRIES[-1])).ljust(flash.SECTOR, b"\xff")
            after_table = bytearray(after_app)
            after_table[0x8000:0x9000] = table
            for name, data in {
                "flash.bin": original, "verify.bin": original, "partition-table.bin": sector,
                "partition-table.json": b"[]", "rust-app.bin": app, "after.bin": after_app,
                "settings-partition.bin": table, "settings-after.bin": after_table,
            }.items():
                (history / name).write_bytes(data)
            (history / "rust-app.sha256").write_text(flash.sha256(history / "rust-app.bin"))
            (history / "SHA256SUMS").write_text("".join(
                f"{flash.sha256(history/name)}  {name}\n" for name in FILES))
            for name in ("flash-id", "backup", "verify", "write", "readback",
                         "settings-write", "settings-readback"):
                (history / (name + ".log")).write_text("MAC: " + mac)
            for name in ("security", "settings-prewrite-security"):
                (history / (name + ".log")).write_text("Secure Boot: Disabled\nFlash Encryption: Disabled\n")
            tail = bytes(original[0xff0000:])
            self.assertEqual(flash.recoverable_settings(root, mac, sector, tail,
                flash.SETTINGS_ENTRIES), (table, history))
            for identity, current_tail, supported in [
                ("00:11:22:33:44:55", tail, flash.SETTINGS_ENTRIES),
                (mac, tail[:-1] + b"\0", flash.SETTINGS_ENTRIES),
                (mac, tail, (flash.SETTINGS_ENTRY,)),
            ]:
                with self.assertRaisesRegex(ValueError, "no unique same-chip"):
                    flash.recoverable_settings(root, identity, sector, current_tail, supported)
            after_table[-1] = 0
            (history / "settings-after.bin").write_bytes(after_table)
            with self.assertRaisesRegex(ValueError, "no unique same-chip"):
                flash.recoverable_settings(root, mac, sector, tail, flash.SETTINGS_ENTRIES)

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
