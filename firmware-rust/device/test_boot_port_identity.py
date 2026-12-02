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
