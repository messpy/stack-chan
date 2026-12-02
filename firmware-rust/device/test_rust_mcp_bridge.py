"""Host-only fake API regression tests, no device or HTTP traffic."""
import datetime as dt
import importlib.util
from pathlib import Path
import unittest

spec=importlib.util.spec_from_file_location("bridge",Path(__file__).with_name("rust-mcp-bridge.py"))
bridge=importlib.util.module_from_spec(spec)
spec.loader.exec_module(bridge)

class Device:
    def __init__(self):
        self.items=[];self.calls=[]
        self.epoch=int(dt.datetime(2026,12,3,3,35,tzinfo=bridge.JST).timestamp())
    def call(self,path,method="GET"):
        self.calls.append((method,path))
        if path=="/api/clock":return {"epoch":self.epoch}
        if path=="/api/reminders":return {"items":list(self.items),"persistent":False}
        if path=="/api/reminders/alarm/7/10/once":
            self.items.append({"id":1,"kind":"alarm","hour":7,"minute":10,"daily":False});return {"accepted":True}
        if path=="/api/reminders/cancel/1":self.items=[];return {"accepted":True}
        if path=="/api/reminders/stop-ringing":return {"accepted":True}
        raise AssertionError(path)

class BridgeTests(unittest.TestCase):
    def test_alarm_and_idempotent_same_reservation(self):
        d=Device();args={"when":"2026-12-03T07:10:00+09:00","title":"test"}
        a=bridge.tools_call(d,"alarm_create",args)
        self.assertEqual(a["item"]["id"],1);self.assertFalse(a["persistent"])
        b=bridge.tools_call(d,"alarm_create",args)
        self.assertTrue(b["already_exists"])
        self.assertEqual(d.calls.count(("POST","/api/reminders/alarm/7/10/once")),1)
        self.assertTrue(bridge.tools_call(d,"reminder_cancel",{"id":"1"})["cancelled"])
    def test_unsupported_and_wrong_day_do_not_write(self):
        d=Device()
        for name,args in [
            ("alarm_create",{"when":"2026-12-04T07:10:00+09:00"}),
            ("alarm_create",{"when":"2026-12-03T07:10:00+09:00","file":"song.wav"}),
            ("timer_create",{"seconds":True}),
            ("reminder_cancel",{"id":"../../1"}),
            ("sound_select",{"name":"song.wav"})]:
            with self.assertRaises(ValueError):bridge.tools_call(d,name,args)
        self.assertFalse(any(method=="POST" for method,_ in d.calls))
    def test_music_alarm_uses_actual_file_and_does_not_claim_persistence(self):
        class SdDevice(Device):
            def call(self,path,method="GET",body=None):
                self.calls.append((method,path))
                if path=="/api/clock":return {"epoch":self.epoch,"rtc_persisted":True}
                if path=="/api/sd/files/0":return {"items":[{"path":"/stackchan/song.wav","index":0}],"next":None}
                if path=="/api/sd-alarm":return {"source":"none"}
                if path=="/api/sd-alarm/save":
                    self.body=body;return {"accepted":True,"persistent":False}
                raise AssertionError(path)
        d=SdDevice();when="2026-12-03T07:10:00+09:00"
        with self.assertRaises(ValueError):bridge.tools_call(d,"sd_alarm_create",{"when":when,"file":"/guess.wav"})
        self.assertFalse(any(method=="POST" for method,_ in d.calls))
        result=bridge.tools_call(d,"sd_alarm_create",{"when":when,"file":"/stackchan/song.wav"})
        self.assertTrue(result["accepted"]);self.assertFalse(result["persistent"])
        self.assertEqual(d.body,"once "+str(int(dt.datetime.fromisoformat(when).timestamp()))+"\n/stackchan/song.wav\n")
    def test_jsonrpc_and_clock(self):
        d=Device()
        result=bridge.rpc(d,{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"clock_now","arguments":{}}})
        self.assertFalse(result["result"]["isError"])
        self.assertIn("2026-12-03T03:35:00+09:00",result["result"]["content"][0]["text"])
        with self.assertRaises(ValueError):bridge.rpc(d,{"jsonrpc":"2.0","method":"tools/call","params":{"name":"alarm_stop"}})
        self.assertFalse(any(method=="POST" for method,_ in d.calls))

if __name__=="__main__":unittest.main()
