"""Host-only fake API regression tests, no device or HTTP traffic."""
import datetime as dt
import importlib.util
from pathlib import Path
import unittest
import sys
import json
from unittest import mock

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
    def test_jsonrpc_and_clock(self):
        d=Device()
        result=bridge.rpc(d,{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"clock_now","arguments":{}}})
        self.assertFalse(result["result"]["isError"])
        self.assertIn("2026-12-03T03:35:00+09:00",result["result"]["content"][0]["text"])
        with self.assertRaises(ValueError):bridge.rpc(d,{"jsonrpc":"2.0","method":"tools/call","params":{"name":"alarm_stop"}})
        self.assertFalse(any(method=="POST" for method,_ in d.calls))

class SoundCliTests(unittest.TestCase):
    def test_japanese_filename_is_transmitted_as_utf8(self):
        device = object.__new__(bridge.UsbDevice)
        device.token = "0" * 32
        device.ident = 7
        device.serial = mock.Mock()
        device.serial.write.side_effect = len
        device.serial.read.return_value = b'@SC {"id":8,"ok":true,"result":{"accepted":true}}\n'
        file = "/sd/朝の音.wav"
        self.assertEqual(device.call("/api/sound/alarm", "POST", file=file), {"accepted": True})
        frame = device.serial.write.call_args.args[0]
        self.assertIn(file.encode("utf-8"), frame)
        self.assertEqual(json.loads(frame)["file"], file)

    def test_usb_sound_cli_routes(self):
        class FakeUsb:
            def __init__(self, token, port):
                self.serial = mock.Mock()

            def call(self, path, method="GET", *, file=None):
                sent.append((method, path, file))
                if path == "/api/clock":
                    return {"epoch": Device().epoch}
                return {"accepted": True}

        sent = []
        for args in [
            ["sound-set", "--alarm", "/sd/朝.wav"],
            ["sound-set", "--timer", "builtin"],
            ["alarm-add", "--at", "07:30", "--daily", "--file", "/sd/個別.wav"],
            ["sound-list"],
            ["settings-save"],
        ]:
            with mock.patch.object(bridge, "UsbDevice", FakeUsb), mock.patch.object(
                bridge, "private_json", return_value={"usb_token": "0" * 32}
            ), mock.patch.object(sys, "argv", ["sc", *args, "--usb", "fake"]), mock.patch("builtins.print"):
                bridge.main()
        self.assertEqual(sent, [
            ("POST", "/api/sound/alarm", "/sd/朝.wav"),
            ("POST", "/api/sound/timer", "builtin"),
            ("GET", "/api/clock", None),
            ("POST", "/api/reminders/alarm/7/30/daily", "/sd/個別.wav"),
            ("GET", "/api/sound", None),
            ("POST", "/api/settings/save", None),
        ])

class SDFilesTests(unittest.TestCase):
    def test_walks_directories_and_consumes_pages(self):
        device = mock.Mock()
        device.call.side_effect = [
            {"items": [{"name": "音楽", "kind": "directory", "bytes": 0}], "next": 4},
            {"items": [{"name": "alarm.WAV", "kind": "file", "bytes": 44}], "next": None},
            {"items": [{"name": "朝.mp3", "kind": "file", "bytes": 999}], "next": None},
        ]
        self.assertEqual(bridge.sd_audio_list(device), {"files": [
            {"path": "/sd/alarm.WAV", "bytes": 44},
            {"path": "/sd/音楽/朝.mp3", "bytes": 999},
        ]})
        self.assertEqual(device.call.call_args_list, [
            mock.call("/api/sd/audio", file="/sd"),
            mock.call("/api/sd/audio", cursor=4),
            mock.call("/api/sd/audio", file="/sd/音楽"),
        ])

    def test_rename_uses_explicit_usb_post(self):
        send = mock.Mock(return_value={"renamed": True})
        serial = mock.Mock()
        class FakeUsb:
            def __init__(self, token, port):
                self.call = send
                self.serial = serial

        argv = ["sc", "sd-rename", "--file", "/sd/music/朝.wav", "--name",
                "Supernisite.wav", "--usb", "fake"]
        with mock.patch.object(bridge, "UsbDevice", FakeUsb), mock.patch.object(
            bridge, "private_json", return_value={"usb_token": "0" * 32}
        ), mock.patch.object(sys, "argv", argv), mock.patch("builtins.print"):
            bridge.main()
        send.assert_called_once_with("/api/sd/audio/rename", "POST",
                                     file="/sd/music/朝.wav", name="Supernisite.wav")
        serial.close.assert_called_once()

    def test_repeated_cursor_is_rejected(self):
        device = mock.Mock()
        device.call.return_value = {"items": [], "next": 3}
        with self.assertRaisesRegex(RuntimeError, "cursor repeated"):
            bridge.sd_audio_list(device)

class SDUploadTests(unittest.TestCase):
    def test_stream_sends_bounded_ordered_chunks_and_final_name(self):
        import base64
        import io
        import zlib

        data = bytes(range(256)) * 17
        device = mock.Mock()
        device.call.side_effect = [
            {"cursor": 99, "offset": 0, "name": "file-動画.mp4"},
            {"cursor": 99, "offset": 2048},
            {"cursor": 99, "offset": 4096},
            {"cursor": 99, "offset": 4352},
            {"saved": True},
        ]
        result = bridge.upload_stream(device, io.BytesIO(data), len(data), "/sd", "動画.mp4")
        self.assertEqual(result["path"], "/sd/file-動画.mp4")
        self.assertEqual(result["bytes"], len(data))
        calls = device.call.call_args_list
        self.assertEqual(calls[0], mock.call("/api/sd/upload/start", "POST",
                                            file="/sd", name="動画.mp4", size=len(data)))
        self.assertEqual([call.kwargs["offset"] for call in calls[1:-1]], [0, 2048, 4096])
        self.assertEqual(b"".join(base64.b64decode(call.kwargs["data"]) for call in calls[1:-1]), data)
        self.assertEqual(calls[-1], mock.call("/api/sd/upload/finish", "POST", cursor=99, crc32=zlib.crc32(data)))

    def test_interruption_aborts_but_ambiguous_finish_does_not_retry(self):
        import io
        for fail_at_finish in (False, True):
            device = mock.Mock()
            responses = [{"cursor": 99, "offset": 0, "name": "note.txt"}]
            if fail_at_finish:
                responses += [{"cursor": 99, "offset": 2}]
            responses += [RuntimeError("USB timeout")]
            device.call.side_effect = responses + [{"aborted": True}]
            with self.assertRaisesRegex(RuntimeError, "USB timeout"):
                bridge.upload_stream(device, io.BytesIO(b"ok"), 2, "/sd", "note.txt")
            last = device.call.call_args.args[0]
            self.assertEqual(last, "/api/sd/upload/finish" if fail_at_finish else "/api/sd/upload/abort")

if __name__=="__main__":unittest.main()
