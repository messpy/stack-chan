import unittest
from network_config import parse, rust_string

class ConfigTests(unittest.TestCase):
    def test_modes(self):
        for mode in ("station","ap"):
            self.assertEqual(parse(dict(mode=mode,ssid="StackWiFi",password="12345678"))[0],mode)
        self.assertEqual(parse(dict(mode="off",ssid="",password="")),("off","",""))
    def test_invalid(self):
        for ssid, password in (("", "12345678"),("x","short"),("あ"*11,"12345678"),("x\n","12345678")):
            with self.assertRaises(ValueError):
                parse(dict(mode="ap",ssid=ssid,password=password))
    def test_source_escape(self):
        self.assertEqual(rust_string('a"\\'),'"\\u{61}\\u{22}\\u{5c}"')
if __name__=="__main__":
    unittest.main()
