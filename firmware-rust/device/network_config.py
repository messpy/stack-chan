"""Produce private, compile-time Wi-Fi test config; never print credentials."""
import json
import os
import stat
from pathlib import Path

def parse(data):
    if not isinstance(data, dict) or not {"mode", "ssid", "password"} <= set(data) or set(data) - {"mode", "ssid", "password", "ap_ssid", "ap_password", "web_token", "servo_enabled", "ir_tx_pin", "ir_rx_pin", "ir_confirmed", "mic_enabled", "usb_token"}:
        raise ValueError("expected mode, ssid, password")
    mode, ssid, password = (data[k] for k in ("mode", "ssid", "password"))
    if not all(isinstance(x, str) for x in (mode, ssid, password)):
        raise ValueError("configuration fields must be strings")
    if mode not in ("off", "station", "ap"):
        raise ValueError("invalid Wi-Fi mode")
    if mode == "off":
        if ssid or password:
            raise ValueError("off requires empty credentials")
    elif not (1 <= len(ssid.encode("utf-8")) <= 32 and
              not any(ord(c)<32 or 127<=ord(c)<=159 for c in ssid) and
              8 <= len(password) <= 63 and all(32<=ord(c)<=126 for c in password)):
        raise ValueError("invalid WPA2 credentials")
    ap_ssid = data.get("ap_ssid", ssid if mode == "ap" else "")
    ap_password = data.get("ap_password", password if mode == "ap" else "")
    if not isinstance(ap_ssid, str) or not isinstance(ap_password, str):
        raise ValueError("AP credentials must be strings")
    if ap_ssid or ap_password:
        if not (1 <= len(ap_ssid.encode("utf-8")) <= 32 and
                not any(ord(c)<32 or 127<=ord(c)<=159 for c in ap_ssid) and
                8 <= len(ap_password) <= 63 and all(32<=ord(c)<=126 for c in ap_password)):
            raise ValueError("invalid AP WPA2 credentials")
        if mode == "station" and (ap_ssid == ssid or ap_password == password):
            raise ValueError("AP credentials must differ from STA credentials")
    token = data.get("web_token", "")
    if not isinstance(token, str) or (token and (not ap_ssid or len(token) != 32 or any(c not in "0123456789abcdef" for c in token))):
        raise ValueError("web_token must be 32 lowercase hex characters with AP credentials")
    usb_token = data.get("usb_token", token)
    if not isinstance(usb_token, str) or (usb_token and (len(usb_token) != 32 or any(c not in "0123456789abcdef" for c in usb_token))):
        raise ValueError("usb_token must be 32 lowercase hex characters")
    if type(data.get("servo_enabled", False)) is not bool:
        raise ValueError("servo_enabled must be boolean")
    tx,rx,confirmed=(data.get("ir_tx_pin",0),data.get("ir_rx_pin",0),data.get("ir_confirmed",False))
    if type(tx) is not int or type(rx) is not int or type(confirmed) is not bool:
        raise ValueError("invalid IR pin fields")
    if (tx,rx,confirmed)!=(0,0,False) and not (confirmed and (tx,rx) in ((1,2),(2,1))):
        raise ValueError("IR requires confirmed distinct GPIO1/2")
    if type(data.get("mic_enabled",False)) is not bool:
        raise ValueError("mic_enabled must be boolean")
    if data.get("mic_enabled",False) and (mode!="ap" or not token):
        raise ValueError("microphone test requires authenticated AP mode")
    return mode, ssid, password

def rust_string(value):
    # Rust byte escapes must be ASCII, so encode each non-ASCII character as a
    # Unicode scalar escape rather than inserting untrusted source code.
    return '"' + ''.join("\\u{" + format(ord(c), "x") + "}" for c in value) + '"'

def generate(path, source=None, fixture=None):
    if source is not None:
        if os.environ.get("GITHUB_ACTIONS") == "true":
            raise ValueError("private Wi-Fi config not allowed in CI")
        source = Path(source)
        if not stat.S_ISREG(source.stat().st_mode) or source.stat().st_mode & 0o077:
            raise ValueError("private Wi-Fi file must be regular and mode 0600 or stricter")
        if source.stat().st_size > 4096:
            raise ValueError("Wi-Fi config too large")
        try:
            data = json.loads(source.read_text())
        except (UnicodeError, ValueError):
            raise ValueError("invalid private Wi-Fi JSON") from None
    elif fixture:
        if fixture not in ("station", "ap", "mic"):
            raise ValueError("invalid CI fixture")
        data = {"mode":"ap" if fixture=="mic" else fixture, "ssid":"StackWiFi-CI-NOT-FOR-USE", "password":"test-only-not-secret"}
    else:
        data = {"mode":"off", "ssid":"", "password":""}
    if fixture == "ap":
        data["web_token"] = "0123456789abcdef0123456789abcdef"
        data["servo_enabled"] = True
        data.update(ir_tx_pin=1,ir_rx_pin=2,ir_confirmed=True)
    if fixture=="mic":
        data.update(web_token="0123456789abcdef0123456789abcdef",mic_enabled=True)
    mode, ssid, password = parse(data)
    variant={"off":"Off","station":"Station","ap":"AccessPoint"}[mode]
    text = "use stackchan_super_core::network::wifi::Mode;\n"
    text += f"pub const MODE: Mode = Mode::{variant};\n"
    text += f"pub const SSID: &str = {rust_string(ssid)};\n"
    text += f"pub const PASSWORD: &str = {rust_string(password)};\n"
    text += f"pub const AP_SSID: &str = {rust_string(data.get('ap_ssid', ssid if mode == 'ap' else ''))};\n"
    text += f"pub const AP_PASSWORD: &str = {rust_string(data.get('ap_password', password if mode == 'ap' else ''))};\n"
    text += f"pub const WEB_TOKEN: &str = {rust_string(data.get('web_token', ''))};\n"
    text += f"pub const USB_TOKEN: &str = {rust_string(data.get('usb_token', data.get('web_token', '')))};\n"
    text += "pub const SERVO_ENABLED: bool = " + str(data.get("servo_enabled", False)).lower() + ";\n"
    text += f"pub const IR_TX_PIN: u8 = {data.get('ir_tx_pin',0)};\n"
    text += "pub const MIC_ENABLED: bool = " + str(data.get("mic_enabled",False)).lower() + ";\n"
    Path(path).write_text(text)
    Path(path).chmod(0o600)
    return mode
