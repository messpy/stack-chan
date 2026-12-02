"""Create or reuse private offline-first AP credentials; never print secrets."""
import json
import os
from pathlib import Path
import secrets
import stat
import sys
from network_config import parse

def ensure(path):
    path=Path(path)
    path.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
    data={"mode":"off","ssid":"","password":"","ap_ssid":"StackChan-"+secrets.token_hex(3),
          "ap_password":secrets.token_hex(16),"web_token":secrets.token_hex(16)}
    try:
        fd=os.open(path, os.O_WRONLY|os.O_CREAT|os.O_EXCL|os.O_NOFOLLOW, 0o600)
    except FileExistsError:
        fd=os.open(path,os.O_RDONLY|os.O_NOFOLLOW|os.O_NONBLOCK)
        with os.fdopen(fd,"r") as f:
            st=os.fstat(f.fileno())
            if not stat.S_ISREG(st.st_mode) or st.st_uid!=os.getuid() or st.st_mode&0o077 or st.st_size>4096:
                raise ValueError("existing private file is not safe")
            old=json.load(f)
        parse(old)
        if old["mode"]!="off" or not old.get("ap_ssid") or not old.get("ap_password") or not old.get("web_token") or any(old.get(k) for k in ("servo_enabled","mic_enabled","ir_tx_pin","ir_rx_pin","ir_confirmed")):
            raise ValueError("existing file is not an offline-first AP config; use explicit --wifi-config")
        return False
    with os.fdopen(fd,"w") as f:
        json.dump(data,f,indent=2)
        f.write("\n")
        f.flush()
        os.fsync(f.fileno())
    return True

if __name__=="__main__":
    os.umask(0o077)
    try:
        if len(sys.argv)!=2: raise ValueError("one private path required")
        print("[INFO] private AP config "+("created" if ensure(sys.argv[1]) else "reused"))
    except (OSError,ValueError,TypeError):
        print("[FATAL] STEP=private_config REASON=unsafe or invalid private file",file=sys.stderr)
        sys.exit(1)
