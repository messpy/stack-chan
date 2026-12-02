import importlib.util
import json
from pathlib import Path
import tempfile
import unittest

spec=importlib.util.spec_from_file_location("local_ap_config",Path(__file__).with_name("local-ap-config.py"))
config=importlib.util.module_from_spec(spec)
spec.loader.exec_module(config)

class LocalAPConfig(unittest.TestCase):
    def test_create_reuse_and_permissions(self):
        with tempfile.TemporaryDirectory() as tmp:
            path=Path(tmp)/"private.json"
            self.assertTrue(config.ensure(path))
            raw=path.read_bytes()
            self.assertEqual(path.stat().st_mode&0o777,0o600)
            d=json.loads(raw)
            self.assertEqual(d["mode"],"off")
            self.assertEqual(len(d["web_token"]),32)
            self.assertNotEqual(d["ap_password"],d["web_token"])
            self.assertFalse(config.ensure(path))
            self.assertEqual(path.read_bytes(),raw)
            path.chmod(0o644)
            with self.assertRaises(ValueError): config.ensure(path)
    def test_refuse_symlink(self):
        with tempfile.TemporaryDirectory() as tmp:
            path=Path(tmp)/"config.json"
            target=Path(tmp)/"target"
            target.write_text("unchanged")
            path.symlink_to(target)
            with self.assertRaises(OSError): config.ensure(path)
            self.assertEqual(target.read_text(),"unchanged")
