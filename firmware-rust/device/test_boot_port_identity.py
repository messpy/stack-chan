import importlib.util
from pathlib import Path
from types import SimpleNamespace
import unittest

spec = importlib.util.spec_from_file_location("flash_cores3", Path(__file__).with_name("flash-cores3.py"))
flash = importlib.util.module_from_spec(spec)
spec.loader.exec_module(flash)


class BootPortIdentityTests(unittest.TestCase):
    mac = "aa:bb:cc:dd:ee:ff"

    def port(self, device, serial=None, vid=0x303a, pid=0x1001):
        return SimpleNamespace(device=device, serial_number=serial, vid=vid, pid=pid)

    def test_renumbering(self):
        for name in ("/dev/ttyACM0", "/dev/ttyACM1"):
            self.assertEqual(flash.find_boot_port([self.port(name, self.mac.upper())], self.mac), name)

    def test_missing_wrong_or_ambiguous(self):
        for ports in ([], [self.port("wrong", "other")],
                      [self.port("wrong", self.mac, vid=1)],
                      [self.port("a", self.mac), self.port("b", self.mac)]):
            with self.assertRaises(ValueError):
                flash.find_boot_port(ports, self.mac)


class SettingsPlacementTests(unittest.TestCase):
    def image(self):
        import struct
        image = bytearray(b"\xff" * flash.CAPACITY)
        for i, (name, kind, sub, base, size, flags) in enumerate(flash.LEGACY_CORES3):
            struct.pack_into("<HBBII16sI", image, 0x8000 + 32*i,
                             0x50aa, kind, sub, base, size, name.encode(), flags)
        return image

    def test_occupied_first_candidate(self):
        image = self.image()
        image[0xff0000] = 0
        table = flash.settings_table(image)
        entries = flash.partition_table(table, len(image))
        self.assertEqual(entries[-1]["offset"], 0xff2000)
        image[0x8000:0x9000] = table
        image[0xff2000] = 0
        self.assertIsNone(flash.settings_table(image))

    def test_all_candidates_occupied(self):
        image = self.image()
        for entry in flash.SETTINGS_ENTRIES:
            image[entry[3]] = 0
        with self.assertRaises(ValueError):
            flash.settings_table(image)

    def test_legacy_first_candidate(self):
        image = self.image()
        table = flash.settings_table(image)
        self.assertEqual(flash.partition_table(table, len(image))[-1]["offset"], 0xff0000)
