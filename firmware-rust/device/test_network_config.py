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
    def test_web_token(self):
        base = dict(mode="ap",ssid="StackWiFi",password="12345678")
        self.assertEqual(parse(dict(base,web_token="a"*32))[0],"ap")
        for token in ("bad", "A"*32, 12):
            with self.assertRaises(ValueError):
                parse(dict(base,web_token=token))
        with self.assertRaises(ValueError):
            parse(dict(base,mode="station",web_token="a"*32))
    def test_servo_opt_in(self):
        base=dict(mode="off",ssid="",password="")
        self.assertEqual(parse(dict(base,servo_enabled=True))[0],"off")
        for invalid in ("true",1,None):
            with self.assertRaises(ValueError):
                parse(dict(base,servo_enabled=invalid))
if __name__=="__main__":
    unittest.main()
