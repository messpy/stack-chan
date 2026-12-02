"""Synthetic WAV and manifest regression tests, no removable disk required."""
import datetime as dt
import importlib.util
from pathlib import Path
import struct
import tempfile
import unittest

spec=importlib.util.spec_from_file_location("prep",Path(__file__).with_name("prepare-sd-alarm.py"))
prep=importlib.util.module_from_spec(spec);spec.loader.exec_module(prep)
def wave(path,seconds=3):
    size=48000*seconds
    header=struct.pack("<4sI4s4sIHHIIHH4sI",b"RIFF",size+36,b"WAVE",b"fmt ",16,1,1,24000,48000,2,16,b"data",size)
    path.write_bytes(header+b"\x00"*size)
class PrepareTests(unittest.TestCase):
    def test_song_next_alarm_and_manifest(self):
        with tempfile.TemporaryDirectory() as d:
            root=Path(d);song=root/"スーパーにして.wav";wave(song)
            path,rel=prep.media_path(root,song.name)
            self.assertEqual(prep.validate_wav(path),3)
            now=dt.datetime(2026,12,3,3,35,tzinfo=prep.JST)
            rule,due=prep.reservation("07:10",now=now)
            self.assertEqual(due.isoformat(),"2026-12-03T07:10:00+09:00")
            data=(rule+"\n"+rel+"\n").encode()
            self.assertTrue(prep.write_manifest(root,data))
            self.assertFalse(prep.write_manifest(root,data))
            self.assertEqual((root/prep.NAME).read_bytes(),data)
            with self.assertRaises(ValueError):prep.write_manifest(root,b"daily 07:10\n/a.wav\n")
            self.assertTrue(prep.write_manifest(root,b"daily 07:10\n/a.wav\n",True))
            self.assertEqual(next(root.glob("SCALARM-*.BAK")).read_bytes(),data)
    def test_next_day_and_expired(self):
        now=dt.datetime(2026,12,3,8,0,tzinfo=prep.JST)
        self.assertEqual(prep.reservation("07:10",now=now)[1].day,4)
        with self.assertRaises(ValueError):prep.reservation("07:10",date="2026-12-03",now=now)
        with self.assertRaises(ValueError):prep.reservation("25:00",now=now)
    def test_invalid_wav(self):
        with tempfile.TemporaryDirectory() as d:
            p=Path(d)/"bad.wav";wave(p)
            with p.open("r+b") as f:f.seek(24);f.write(struct.pack("<I",44100))
            with self.assertRaises(ValueError):prep.validate_wav(p)
if __name__=="__main__":unittest.main()
