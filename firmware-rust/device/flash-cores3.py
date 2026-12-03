#!/usr/bin/env python3
"""CoreS3 experimental Rust app-only flashing, backup, and full restore.

Linux, esptool v5. No implicit device selection, erase-all, force, or eFuse writes.
Every write requires a fresh identity/security check and explicit --yes.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import stat
import struct
import subprocess
import sys
import tempfile
import time

from backup_check import macs, partition_table, sha256, verify, LEGACY_CORES3, SETTINGS_ENTRY, SETTINGS_ENTRIES
from check_boot import validate as validate_boot, validate_late_capture

ROOT = Path(__file__).resolve().parent
CAPACITY = 16 * 1024 * 1024
SECTOR = 4096
MAC_RE = re.compile(r"(?:[0-9a-f]{2}:){5}[0-9a-f]{2}")


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def security_ok(log):
    for name in ("Secure Boot", "Flash Encryption"):
        values = re.findall(r"^" + name + r":\s*(\w+)\s*$", log, re.M)
        require(values == ["Disabled"], name + " not confirmed disabled")
    require(not re.search(r"secure download mode|USB Access: Disabled", log, re.I),
            "restricted download/USB mode")


def select_app(flash, image_size):
    """Only unambiguous default boot selection, with existing table preserved."""
    require(len(flash) == CAPACITY, "expected 16 MiB CoreS3 flash")
    require(flash[0] == 0xe9, "existing bootloader image not recognized")
    entries = partition_table(flash[0x8000:0x9000], len(flash))
    apps = [e for e in entries if e["type"] == 0]
    ota = [e for e in entries if e["type"] == 1 and e["subtype"] == 0]
    require(len(ota) <= 1, "multiple OTA data partitions")
    for e in ota:
        require(e["flags"] == 0 and e["size"] == 8192, "unexpected OTA metadata")
        require(flash[e["offset"]:e["offset"]+e["size"]] == b"\xff" * e["size"],
                "nonempty OTA metadata; active slot not established")
    factory = [e for e in apps if e["subtype"] == 0]
    first_ota = [e for e in apps if e["subtype"] == 0x10]
    candidates = factory if factory else first_ota
    require(len(candidates) == 1, "no unique default boot application")
    app = candidates[0]
    require(app["flags"] == 0 and app["offset"] % 65536 == 0,
            "encrypted or unaligned app partition")
    require(flash[app["offset"]] == 0xe9, "default slot has no existing ESP image")
    padded = (image_size + SECTOR - 1) // SECTOR * SECTOR
    require(0 < image_size and padded <= app["size"], "image exceeds app partition")
    return app


def settings_table(flash):
    """Only append a dedicated entry to the exact observed legacy layout."""
    require(len(flash)==CAPACITY, "unexpected flash capacity")
    sector=flash[0x8000:0x9000]
    entries=partition_table(sector,len(flash))
    rows=tuple((e["label"],e["type"],e["subtype"],e["offset"],e["size"],e["flags"]) for e in entries)
    if any(rows==LEGACY_CORES3+(candidate,) for candidate in SETTINGS_ENTRIES):
        return None
    require(rows==LEGACY_CORES3 and sector[160:]==b"\xff"*(4096-160), "unsupported provisioning layout")
    candidate = next((e for e in SETTINGS_ENTRIES if flash[e[3]:e[3]+e[4]] == b"\xff"*e[4]), None)
    require(candidate is not None,"settings target is not erased; refusing (all tail candidates occupied)")
    name,kind,sub,base,size,flags=candidate
    entry=struct.pack("<HBBII16sI",0x50aa,kind,sub,base,size,name.encode(),flags)
    result=(sector[:160]+entry).ljust(4096,b"\xff")
    partition_table(result,len(flash))
    return result

def check_image(image):
    require(len(image) >= 24 and image[0] == 0xe9, "invalid ESP application image")
    require(int.from_bytes(image[12:14], "little") == 9, "not ESP32-S3 image")


def compare_app_write(before, after, app, image):
    require(len(before) == len(after) == CAPACITY, "full readback length mismatch")
    start = app["offset"]
    end = start + ((len(image) + SECTOR - 1) // SECTOR * SECTOR)
    require(after[start:start+len(image)] == image, "app readback differs")
    require(before[:start] == after[:start] and before[end:] == after[end:],
            "bytes outside written app sectors changed")


def find_boot_port(ports, mac):
    """Require the independently known ESP USB serial; never select by tty number."""
    matches = [p.device for p in ports
               if p.vid == 0x303a and p.pid == 0x1001
               and (p.serial_number or "").lower() == mac.lower()]
    require(len(matches) == 1, "expected one matching ESP USB serial device")
    return matches[0]


class Session:
    def __init__(self, args):
        self.args = args
        self.step = "preflight"
        self.run = None
        self.last_log = None
        self.write_started = False
        require(sys.platform.startswith("linux"), "Linux required")
        require(os.environ.get("GITHUB_ACTIONS") != "true", "hardware operations forbidden in CI")
        require(MAC_RE.fullmatch(args.mac.lower()), "independently known chip MAC required")
        self.mac = args.mac.lower()
        if args.mode != "boot":
            require(Path(args.port).is_char_device(), "serial device unavailable")
        for command in ("udevadm", "fuser"):
            require(shutil.which(command), "missing " + command)
        import esptool
        require(esptool.__version__.split(".")[0] == "5", "esptool v5 required")
        if args.mode in ("write", "boot"):
            import serial
            require(hasattr(serial, "Serial"), "pyserial required before writing")
        if args.mode != "boot":
            self.usb = self.usb_path()
            require("usb" in self.usb.lower(), "USB serial device required")
        parent = Path.home() / "Stackchan_Projects/rust-backups"
        parent.mkdir(mode=0o700, parents=True, exist_ok=True)
        self.run = Path(tempfile.mkdtemp(prefix="rust-flash-", dir=parent))
        print("[INFO] PRIVATE_LOG_DIR=" + str(self.run), flush=True)

    def usb_path(self):
        return subprocess.check_output(["udevadm", "info", "-q", "path", "-n", self.args.port],
                                       text=True).strip()

    def check_usb(self):
        require(self.usb_path() == self.usb, "USB path changed")
        require(subprocess.run(["fuser", "-s", self.args.port]).returncode == 1,
                "serial busy or fuser failed")

    def command(self, name, argv, hardware=False):
        self.step = name
        self.last_log = self.run / (name + ".log")
        if hardware:
            self.check_usb()
        print("[ACTION] STEP=" + name, flush=True)
        with self.last_log.open("wb") as f:
            result = subprocess.run(argv, stdout=f, stderr=subprocess.STDOUT, timeout=1800)
        require(result.returncode == 0, "command exit=" + str(result.returncode))
        return self.last_log.read_text(errors="replace")

    def esp(self, name, *argv):
        return self.command(name, [sys.executable, "-m", "esptool", "--chip", "esp32s3",
                            "--port", self.args.port, "--baud", "460800", "--after", "no-reset",
                            *map(str, argv)], hardware=True)

    def identity(self, name):
        log = self.esp(name, "flash-id")
        require(macs(log) == {self.mac}, "chip MAC mismatch")
        require(re.findall(r"Detected flash size:\s*(\d+)\s*MB\b", log, re.I) == ["16"],
                "unexpected flash capacity")

    def security(self, name):
        log = self.esp(name, "get-security-info")
        security_ok(log)

    def backup(self):
        self.identity("flash-id")
        self.security("security")
        for name, filename in (("backup", "flash.bin"), ("verify", "verify.bin")):
            log = self.esp(name, "read-flash", "0", "ALL", self.run / filename)
            require(macs(log) == {self.mac}, "backup chip MAC mismatch")
        self.step = "backup_verify"
        verify(self.run, self.mac)
        return (self.run / "flash.bin").read_bytes()

    def update_backup(self, image_size):
        """Keep full recovery for provisioning; otherwise verify the exact overwritten sectors."""
        self.identity("flash-id")
        self.security("security")
        snapshot = self.run / "before-snapshot.bin"
        log = self.esp("snapshot", "read-flash", "0", "ALL", snapshot)
        require(macs(log) == {self.mac}, "snapshot chip MAC mismatch")
        before = snapshot.read_bytes()
        app = select_app(before, image_size)
        if self.args.provision_settings and settings_table(before) is not None:
            # A partition-table change requires the original full recovery procedure.
            return self.backup()
        start = app["offset"]
        length = ((image_size + SECTOR - 1) // SECTOR) * SECTOR
        saved = self.run / "app-before.bin"
        saved.write_bytes(before[start:start+length])
        verified = self.run / "app-verify.bin"
        log = self.esp("app-backup-verify", "read-flash", hex(start), hex(length), verified)
        require(macs(log) == {self.mac}, "app backup chip MAC mismatch")
        require(verified.stat().st_size == length and sha256(saved) == sha256(verified),
                "independent app backup reads differ")
        (self.run / "app-backup.json").write_text(json.dumps({
            "mac": self.mac, "offset": start, "size": length,
            "partition_sha256": hashlib.sha256(before[0x8000:0x9000]).hexdigest(),
            "sha256": sha256(saved), "snapshot_sha256": hashlib.sha256(before).hexdigest()
        }, indent=2) + "\n")
        print("[INFO] PASS STEP=APP_BACKUP_VERIFY; exact overwritten sectors verified", flush=True)
        return before

    def build(self):
        self.step = "build"
        cmd = ["bash", str(ROOT / "build-cores3.sh")]
        if self.args.wifi_config:
            cmd += ["--wifi-config", str(self.args.wifi_config.resolve())]
        log = self.command("build", cmd)
        matches = re.findall(r"^\[INFO\] BUILD PASS: (.+\.elf)$", log, re.M)
        require(len(matches) == 1, "missing unique build receipt")
        elf = Path(matches[0]).resolve()
        require(elf.is_file() and elf.is_relative_to(ROOT / "runs"), "invalid build path")
        checks = (elf.parent / "SHA256SUMS").read_text()
        require(sha256(elf) + "  " + elf.name in checks.splitlines(), "ELF SHA256 mismatch")
        image = self.run / "rust-app.bin"
        self.command("elf2image", [sys.executable, "-m", "esptool", "--chip", "esp32s3",
                                 "elf2image", "--output", str(image), str(elf)])
        self.command("image-info", [sys.executable, "-m", "esptool", "--chip", "esp32s3",
                                    "image-info", str(image)])
        data = image.read_bytes()
        check_image(data)
        (self.run / "rust-app.sha256").write_text(sha256(image) + "\n")
        return image, data

    def reuse_build(self):
        # No arbitrary binary input: only a prior local flash run, with its
        # successful build receipt, ELF hash, and matching image hash.
        self.step = "resume_build"
        source = self.args.resume_run.resolve()
        parent = (Path.home() / "Stackchan_Projects/rust-backups").resolve()
        require(source.parent == parent and source.name.startswith("rust-flash-"),
                "resume requires prior private rust-flash run")
        st = source.stat()
        require(stat.S_ISDIR(st.st_mode) and st.st_uid == os.getuid() and not st.st_mode & 0o077,
                "resume directory must be private and owned by current user")
        require(not (source / "write.log").exists(), "prior run attempted a write; do not resume")
        def private_file(name):
            path = source / name
            st = path.lstat()
            require(stat.S_ISREG(st.st_mode) and st.st_uid == os.getuid() and not st.st_mode & 0o077,
                    "unsafe resume artifact: " + name)
            return path
        receipt = private_file("build.log").read_text(errors="replace")
        matches = re.findall(r"^\[INFO\] BUILD PASS: (.+\.elf)$", receipt, re.M)
        require(len(matches) == 1, "missing original successful build receipt")
        elf = Path(matches[0]).resolve()
        work = (Path.home() / "Stackchan_Projects/work").resolve()
        require(elf.is_relative_to(work) and elf.name == "stackchan-super-rust-cores3.elf"
                and elf.parent.parent.name == "runs" and elf.is_file(), "unexpected original ELF")
        checks = (elf.parent / "SHA256SUMS").read_text().splitlines()
        require(sha256(elf) + "  " + elf.name in checks, "original ELF SHA256 mismatch")
        # Reconvert instead of trusting a mutable previous BIN.
        previous = private_file("rust-app.bin")
        digest = private_file("rust-app.sha256").read_text().strip()
        require(re.fullmatch(r"[0-9a-f]{64}", digest) and sha256(previous) == digest,
                "previous application SHA256 mismatch")
        image = self.run / "rust-app.bin"
        self.command("elf2image", [sys.executable, "-m", "esptool", "--chip", "esp32s3",
                                 "elf2image", "--output", str(image), str(elf)])
        self.command("image-info", [sys.executable, "-m", "esptool", "--chip", "esp32s3",
                                    "image-info", str(image)])
        require(sha256(image) == digest, "reconverted application differs from prior build")
        data = image.read_bytes()
        check_image(data)
        (self.run / "rust-app.sha256").write_text(digest + "\n")
        (self.run / "resume-source.txt").write_text(str(source) + "\n")
        print("[INFO] PASS STEP=RESUME_BUILD; no Rust recompilation", flush=True)
        return image, data

    def flash(self, image, offset, prefix=""):
        self.identity(prefix+"prewrite-identity")
        self.security(prefix+"prewrite-security")
        self.identity(prefix+"final-identity")
        self.step = "write"
        self.write_started = True
        log = self.esp(prefix+"write", "write-flash", hex(offset), image)
        require(macs(log) == {self.mac}, "write chip MAC not confirmed")
        log = self.esp(prefix+"readback", "read-flash", "0", "ALL", self.run / (prefix+"after.bin"))
        require(macs(log) == {self.mac}, "readback chip MAC mismatch")
        return (self.run / (prefix+"after.bin")).read_bytes()

    def boot(self, reset=True):
        self.step = "boot_log"
        import serial
        from serial.tools import list_ports
        print("[ACTION] Capture USB serial; no flash write.", flush=True)
        connections = 0
        disconnects = 0
        path = self.run / "boot.log"
        self.last_log = path
        deadline = time.monotonic() + self.args.seconds
        link = None
        prompted = False
        with path.open("wb") as f:
            try:
                while time.monotonic() < deadline:
                    try:
                        if link is None:
                            port = find_boot_port(list_ports.comports(), self.mac)
                            require(subprocess.run(["fuser", "-s", port]).returncode == 1,
                                    "serial busy or fuser failed")
                            link = serial.Serial(port, 115200, timeout=0.25, exclusive=True)
                            connections += 1
                            print("[INFO] USB serial connected", flush=True)
                            if reset and not prompted:
                                print("[ACTION] Press RST now; do not hold BOOT.", flush=True)
                                prompted = True
                        chunk = link.read(4096)
                        if chunk:
                            f.write(chunk)
                            f.flush()
                    except (OSError, ValueError, serial.SerialException, subprocess.CalledProcessError):
                        if link is not None:
                            disconnects += 1
                            try:
                                link.close()
                            except OSError:
                                pass
                            link = None
                            f.write(b"\n")
                            f.flush()
                        time.sleep(0.5)
            finally:
                if link is not None:
                    link.close()
        print(f"[INFO] USB connections={connections} disconnects={disconnects}", flush=True)
        evidence = path.read_text(errors="replace")
        if not evidence.strip():
            self.step = "boot_transport"
            raise ValueError("no serial evidence; firmware boot state unknown")
        try:
            validate_boot(evidence)
        except ValueError as error:
            try:
                uptime, frames = validate_late_capture(evidence)
            except ValueError:
                raise error
            print(f"[INFO] PASS STEP=FACE_LIVENESS uptime_ms={uptime} updated_frames={frames}", flush=True)
            print("[WARN] STEP=BOOT_LOG startup stages not captured; boot sequence and physical tests remain unverified", flush=True)
            self.step = "boot_incomplete"
            raise ValueError("face alive; ordered startup not verified")
        print("[INFO] PASS STEP=BOOT_LOG; visual and functional hardware tests remain")

    def restore_app(self, source):
        self.step = "restore_app_source"
        receipt = json.loads((source / "app-backup.json").read_text())
        require(isinstance(receipt, dict), "invalid app backup receipt")
        require(receipt.get("mac") == self.mac, "app backup chip identity mismatch")
        image = source / "app-before.bin"
        duplicate = source / "app-verify.bin"
        require(all(p.is_file() and not p.is_symlink() for p in (image, duplicate)),
                "missing or unsafe app backup")
        data = image.read_bytes()
        length = receipt.get("size")
        require(type(length) is int and length == len(data) and length > 0 and length % SECTOR == 0,
                "invalid app backup length")
        require(sha256(image) == sha256(duplicate) == receipt.get("sha256"),
                "app backup checksum mismatch")
        before = self.backup()
        require(hashlib.sha256(before[0x8000:0x9000]).hexdigest() == receipt.get("partition_sha256"),
                "partition table changed since app backup")
        app = select_app(before, length)
        require(app["offset"] == receipt.get("offset"), "app backup offset mismatch")
        require(data[0] == 0xe9, "invalid original app header")
        local = self.run / "restore-app.bin"
        local.write_bytes(data)
        require(sha256(local) == receipt.get("sha256"), "restore image checksum mismatch")
        after = self.flash(local, app["offset"])
        compare_app_write(before, after, app, data)
        print("[INFO] PASS STEP=RESTORE_APP_READBACK; non-app sectors unchanged")
        self.boot()

    def execute(self):
        if self.args.mode == "boot":
            self.boot(reset=False)
            return
        if self.args.mode == "restore":
            self.step = "restore_source"
            source = self.args.backup.resolve()
            require(source.is_dir(), "backup directory missing")
            if (source / "app-backup.json").is_file():
                self.restore_app(source)
                return
            checks = (source / "SHA256SUMS").read_text().splitlines()
            for name in ("flash.bin", "verify.bin", "partition-table.bin", "partition-table.json"):
                require(sha256(source / name) + "  " + name in checks,
                        "original backup checksum mismatch: " + name)
            # Do not rewrite the original backup manifest during a restore.
            original = (source / "flash.bin").read_bytes()
            require(sha256(source / "flash.bin") == sha256(source / "verify.bin"),
                    "original backup reads differ")
            for name in ("flash-id.log", "backup.log", "verify.log"):
                require(macs((source / name).read_text(errors="replace")) == {self.mac},
                        "original backup chip identity mismatch")
            partition_table(original[0x8000:0x9000], len(original))
            require(len(original) == CAPACITY, "backup capacity mismatch")
            security_ok((source / "security.log").read_text(errors="replace"))
            # Fresh backup even before rollback; retain current state for diagnosis.
            self.backup()
            image = self.run / "restore.bin"
            image.write_bytes(original)
            after = self.flash(image, 0)
            require(after == original, "full restore readback mismatch")
            print("[INFO] PASS STEP=RESTORE_READBACK; press RST and verify original firmware")
            return
        image, data = self.reuse_build() if self.args.resume_run else self.build()
        before = self.update_backup(len(data))
        self.step = "partition_compatibility"
        app = select_app(before, len(data))
        print("[INFO] APP_OFFSET=" + hex(app["offset"]) + " APP_SIZE=" + str(app["size"]))
        (self.run / "plan.json").write_text(json.dumps({
            "app": app, "image_sha256": sha256(image), "image_size": len(data),
            "backup_sha256": hashlib.sha256(before).hexdigest(),
        }, indent=2) + "\n")
        table=settings_table(before) if self.args.provision_settings else None
        if table is not None: print("[INFO] Settings provisioning plan: append 8 KiB in verified erased tail; existing entries unchanged")
        if self.args.mode == "check":
            print("[INFO] PASS STEP=PREFLIGHT; no flash write; press RST to resume original")
            return
        require(sha256(image) == (self.run / "rust-app.sha256").read_text().strip(),
                "application image changed")
        after = self.flash(image, app["offset"])
        self.step = "verify_readback"
        compare_app_write(before, after, app, data)
        print("[INFO] PASS STEP=FLASH_READBACK; non-app sectors unchanged", flush=True)
        if table is not None:
            self.step="provision_settings"
            path=self.run/"settings-partition.bin"
            path.write_bytes(table)
            final=self.flash(path,0x8000,"settings-")
            require(final[0x8000:0x9000]==table and final[:0x8000]==after[:0x8000] and final[0x9000:]==after[0x9000:],"partition readback mismatch")
            print("[INFO] PASS STEP=SETTINGS_PARTITION; all other bytes unchanged",flush=True)
        self.boot()
        # Retain full snapshot on any failure; successful ordinary updates keep
        # the independently verified overwritten sectors and diagnostic receipt.
        if (self.run / "app-backup.json").is_file():
            (self.run / "before-snapshot.bin").unlink()
            (self.run / "after.bin").unlink()


def main():
    os.umask(0o077)
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("mode", choices=("check", "write", "restore", "boot"))
    p.add_argument("--port", default="/dev/ttyACM0")
    p.add_argument("--mac", required=True, help="independently known chip MAC")
    p.add_argument("--wifi-config", type=Path)
    p.add_argument("--backup", type=Path)
    p.add_argument("--resume-run", type=Path, help="reuse prior private successful build, reconvert ELF and verify SHA256")
    p.add_argument("--provision-settings",action="store_true",help="explicitly append dedicated settings partition to verified legacy layout")
    p.add_argument("--seconds", type=int, default=180)
    p.add_argument("--yes", action="store_true", help="approve reset/backup and requested write")
    args = p.parse_args()
    session = None
    try:
        require(not args.provision_settings or args.mode!="restore","provisioning is not restore")
        require(args.yes or args.mode == "boot", "--yes required: even check resets the device")
        require(args.mode != "boot" or not (args.wifi_config or args.resume_run or args.provision_settings),
                "boot capture does not build or provision")
        require(90 <= args.seconds <= 600, "boot capture must be 90..600 seconds")
        require((args.mode == "restore") == bool(args.backup), "--backup required only for restore")
        require(args.mode != "restore" or not args.wifi_config, "no build config for restore")
        require(not args.resume_run or (args.mode != "restore" and not args.wifi_config),
                "resume is exclusive with restore and new Wi-Fi configuration")
        session = Session(args)
        session.execute()
        return 0
    except (OSError, ValueError, ImportError, subprocess.SubprocessError, KeyboardInterrupt) as e:
        print("[FATAL] STEP=" + (session.step if session else "preflight") +
              " REASON=" + str(e), file=sys.stderr)
        if session and session.run:
            print("[INFO] PRIVATE_LOG_DIR=" + str(session.run), file=sys.stderr)
            if session.last_log and session.last_log.exists():
                # The logs may contain network metadata; do not dump unfiltered secrets.
                print("[INFO] FAILED_LOG=" + str(session.last_log), file=sys.stderr)
            if session.write_started:
                print("[WARN] Write attempted; do not assume boot success. Keep backup; use restore mode.", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
