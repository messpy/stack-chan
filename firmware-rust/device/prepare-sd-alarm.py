#!/usr/bin/env python3
"""Prepare ONE persistent offline alarm on an explicitly mounted FAT32 SD card.
No flash, no formatting, no automatic audio selection or SD file deletion.
"""
import argparse
import datetime as dt
import os
from pathlib import Path
import struct
import subprocess
import tempfile

JST=dt.timezone(dt.timedelta(hours=9))
MAX_SECONDS=900
NAME="SCALARM.TXT"

def validate_wav(path):
    size=path.stat().st_size
    with path.open("rb") as f:
        h=f.read(44)
    if len(h)!=44 or not 46<=size<=44+MAX_SECONDS*48000 or size%2:
        raise ValueError("WAV size outside supported range")
    if h[:4]!=b"RIFF" or h[8:16]!=b"WAVEfmt " or h[36:40]!=b"data":
        raise ValueError("expected canonical 44-byte WAV header")
    riff,fmt,encoding,channels,rate,byte_rate,align,bits,data_size=(
        struct.unpack_from("<I",h,4)[0],struct.unpack_from("<I",h,16)[0],
        *struct.unpack_from("<HHIIHH",h,20),struct.unpack_from("<I",h,40)[0])
    if (riff,fmt,encoding,channels,rate,byte_rate,align,bits,data_size)!=(size-8,16,1,1,24000,48000,2,16,size-44):
        raise ValueError("expected mono 24 kHz PCM16 WAV with consistent size")
    return data_size/48000

def media_path(root,value):
    # Accept a path relative to the SD root, or an absolute host path under it.
    raw=Path(value)
    path=(raw if raw.is_absolute() else root/raw).resolve(strict=True)
    rel=path.relative_to(root)
    if not path.is_file() or path.suffix.lower()!=".wav":
        raise ValueError("select an existing WAV on the chosen SD")
    name=path.name
    text="/"+rel.as_posix()
    if len(text.encode())>240 or len(name.encode())>120 or "\\" in text or any(ord(c)<32 or 127<=ord(c)<=159 for c in text):
        raise ValueError("filename/path unsupported by device")
    return path,text

def reservation(at,daily=False,date=None,now=None):
    if len(at)!=5 or at[2]!=":" or not (at[:2]+at[3:]).isascii() or not (at[:2]+at[3:]).isdigit():
        raise ValueError("time must be HH:MM")
    h,m=map(int,at.split(":"))
    if not 0<=h<24 or not 0<=m<60:raise ValueError("invalid time")
    now=(now or dt.datetime.now(JST)).astimezone(JST)
    if daily:
        if date:raise ValueError("--daily cannot be combined with --date")
        return f"daily {at}",None
    day=dt.date.fromisoformat(date) if date else now.date()
    due=dt.datetime.combine(day,dt.time(h,m),JST)
    if not date and due<=now:due+=dt.timedelta(days=1)
    if due<=now:raise ValueError("alarm must be in the future")
    epoch=int(due.timestamp())
    if not 1_700_000_000<=epoch<4_102_444_800:raise ValueError("time outside RTC range")
    return f"once {epoch}",due

def verify_mount(value):
    root=Path(value).resolve(strict=True)
    if not root.is_dir() or root==Path("/") or root==Path.home() or root==Path("/boot") or Path("/boot") in root.parents:
        raise ValueError("refusing system directory")
    result=subprocess.run(["findmnt","--mountpoint",str(root),"--noheadings","--output","FSTYPE"],capture_output=True,text=True,check=False)
    if result.returncode!=0 or result.stdout.strip()!="vfat":
        raise ValueError("select the exact mounted FAT32 SD root (vfat)")
    return root

def write_manifest(root,data,replace=False):
    target=root/NAME
    if target.is_symlink():raise ValueError("manifest must not be a symlink")
    if target.exists():
        if not target.is_file() or target.stat().st_size>512:raise ValueError("unexpected existing manifest")
        if target.read_bytes()==data:return False
        if not replace:raise ValueError("different manifest exists; inspect it, then explicitly use --replace")
        # Backup old reservation without touching any audio or legacy files.
        with tempfile.NamedTemporaryFile(dir=root,prefix="SCALARM-",suffix=".BAK",delete=False) as backup:
            backup.write(target.read_bytes());backup.flush();os.fsync(backup.fileno())
        print("[INFO] Previous manifest backup:",Path(backup.name).name)
    tmp=None
    try:
        with tempfile.NamedTemporaryFile(dir=root,prefix="SCALARM-",suffix=".TMP",delete=False) as f:
            tmp=Path(f.name);f.write(data);f.flush();os.fsync(f.fileno())
        os.replace(tmp,target);tmp=None
        fd=os.open(root,os.O_RDONLY|os.O_DIRECTORY)
        try:os.fsync(fd)
        finally:os.close(fd)
        if target.read_bytes()!=data:raise OSError("manifest readback mismatch")
        return True
    finally:
        if tmp is not None:tmp.unlink(missing_ok=True)

def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--sd-root",required=True)
    p.add_argument("--list",action="store_true")
    p.add_argument("--file")
    p.add_argument("--at")
    p.add_argument("--date")
    p.add_argument("--daily",action="store_true")
    p.add_argument("--replace",action="store_true")
    p.add_argument("--yes",action="store_true",help="write only the validated manifest")
    args=p.parse_args()
    root=verify_mount(args.sd_root)
    if args.list:
        if args.file or args.at or args.date or args.yes or args.replace or args.daily:raise ValueError("--list is read-only and cannot be combined with changes")
        for folder in (root,root/"stackchan",root/"music"):
            if not folder.is_dir():continue
            for path in sorted(folder.iterdir()):
                if path.is_file() and path.suffix.lower()==".wav":
                    try:
                        checked,rel=media_path(root,str(path))
                        print(f"[INFO] {rel} duration={validate_wav(checked):.1f}s")
                    except (OSError,ValueError):
                        print(f"[WARN] unsupported WAV: {path.name}")
        return
    if not args.file or not args.at:raise ValueError("--file and --at required")
    path,rel=media_path(root,args.file)
    duration=validate_wav(path)
    rule,due=reservation(args.at,args.daily,args.date)
    data=(rule+"\n"+rel+"\n").encode("utf-8")
    if len(data)>512:raise ValueError("manifest too large")
    print(f"[CHECK] filename={path.name} duration={duration:.1f}s")
    print(f"[CHECK] schedule={due.isoformat() if due else rule+' JST'}")
    if not args.yes:
        print("[INFO] Dry run only. Add --yes to write the SD manifest.")
        return
    changed=write_manifest(root,data,args.replace)
    print(f"[INFO] PASS STEP=SD_MANIFEST changed={changed}; eject safely, insert card, and verify device clock and alarm status")

if __name__=="__main__":
    try:main()
    except (OSError,ValueError,subprocess.SubprocessError) as e:
        raise SystemExit("[FATAL] STEP=SD_MANIFEST REASON="+str(e))
