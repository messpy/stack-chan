#!/usr/bin/env python3
"""Local authenticated MCP compatibility bridge for the native Rust AP API.
Optional exclusive USB transport; no cloud, no flash, no automatic service installation.
The direct USB CLI also configures SD reminder sounds.
"""
import argparse
import datetime as dt
import hmac
import json
import os
from pathlib import Path
import stat
from http.server import HTTPServer, BaseHTTPRequestHandler
import urllib.request
import urllib.error

BASE = "http://192.168.4.1"
JST = dt.timezone(dt.timedelta(hours=9))
MAX_BODY = 8192

class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *args, **kwargs):
        return None

class Device:
    def __init__(self, token):
        if not isinstance(token,str) or len(token)!=32 or not token.isascii() or not token.isalnum():
            raise ValueError("invalid AP token")
        self.token=token
        self.opener=urllib.request.build_opener(urllib.request.ProxyHandler({}),NoRedirect())
    def call(self,path,method="GET"):
        req=urllib.request.Request(BASE+path,method=method,headers={
            "X-Stackchan-Token":self.token,"Origin":BASE})
        try:
            with self.opener.open(req,timeout=8) as r:
                body=r.read(MAX_BODY+1)
                if len(body)>MAX_BODY:raise ValueError("device response too large")
                value=json.loads(body)
                if not isinstance(value,dict):raise ValueError("invalid device response")
                return value
        except (OSError,urllib.error.URLError,ValueError) as e:
            # No automatic retry of a possibly executed write.
            raise RuntimeError("device request failed; check AP and read current state before retrying") from e

class UsbDevice:
    def __init__(self, token, port):
        if not isinstance(token,str) or len(token)!=32 or any(c not in "0123456789abcdef" for c in token):
            raise ValueError("invalid USB token")
        import serial
        import secrets
        self.token=token
        self.serial=serial.Serial(port,115200,timeout=0.2,write_timeout=2,exclusive=True)
        self.ident=secrets.randbelow(2**31)
    def call(self,path,method="GET",*,file=None,cursor=None,name=None):
        import time
        self.ident=(self.ident+1)%2**32
        request={"id":self.ident,"token":self.token,"method":method,"path":path}
        if file is not None:request["file"]=file
        if cursor is not None:request["cursor"]=cursor
        if name is not None:request["name"]=name
        payload=json.dumps(request,ensure_ascii=False,separators=(",",":")).encode("utf-8")+b"\n"
        if len(payload)>512:raise ValueError("USB request too large")
        try:
            if self.serial.write(payload)!=len(payload):raise RuntimeError("USB short write; inspect state before retrying")
            self.serial.flush()
            deadline=time.monotonic()+8
            pending=bytearray()
            received=frames=invalid=unmatched=0
            overflow=False
            while time.monotonic()<deadline:
                chunk=self.serial.read(128)
                received+=len(chunk)
                for b in chunk:
                    if b==10:
                        line=bytes(pending);pending.clear()
                        if overflow:
                            overflow=False
                            continue
                        # Accept a printer prefix (e.g. CR or log text), but still require matching ID.
                        marker=line.find(b"@SC ")
                        if marker<0:continue
                        frames+=1
                        try:value=json.loads(line[marker+4:])
                        except ValueError:
                            invalid+=1
                            continue
                        if not isinstance(value,dict) or value.get("id")!=self.ident:
                            unmatched+=1
                            continue
                        if value.get("ok") is not True:
                            error = value.get("error")
                            if isinstance(error, str) and error.isascii() and error.replace("_", "").isalnum() and len(error) <= 64:
                                raise RuntimeError(f"USB command rejected: {error}")
                            raise RuntimeError("USB command rejected")
                        result=value.get("result")
                        if not isinstance(result,dict):raise RuntimeError("invalid USB response")
                        return result
                    elif not overflow:
                        if len(pending)<4096:pending.append(b)
                        else:overflow=True
            raise RuntimeError(f"USB response timeout; rx_bytes={received} rpc_frames={frames} invalid_json={invalid} unmatched_id={unmatched}; inspect state before retrying")
        except OSError as e:
            raise RuntimeError("USB transport failed; inspect state before retrying") from e

def clock(device):
    epoch=device.call("/api/clock").get("epoch")
    if type(epoch) is not int or not 1700000000<=epoch<4102444800:
        return {"clockReady":False,"timezone":"Asia/Tokyo","localTime":None,"utc":None}
    now=dt.datetime.fromtimestamp(epoch,dt.timezone.utc)
    return {"clockReady":True,"timezone":"Asia/Tokyo","localTime":now.astimezone(JST).isoformat(),"utc":now.isoformat()}

def rows(device):
    data=device.call("/api/reminders")
    if not isinstance(data.get("items"),list):raise ValueError("invalid reminder list")
    return data

def integer(v,lo,hi):
    if type(v) is not int or not lo<=v<=hi:raise ValueError("integer out of range")
    return v

def tools_call(device,name,args):
    if not isinstance(args,dict):raise ValueError("arguments must be an object")
    allowed={
        "clock_now":set(),"reminder_list":{"include_completed"},
        "timer_create":{"seconds","title"},"alarm_create":{"when","repeat","title"},
        "reminder_cancel":{"id"},"alarm_stop":set()
    }
    if name not in allowed or set(args)-allowed[name]:raise ValueError("unsupported tool or arguments")
    if name=="clock_now":return clock(device)
    if name=="reminder_list":return rows(device)
    if name=="alarm_stop":
        device.call("/api/reminders/stop-ringing","POST")
        return {"accepted":True,"items":rows(device)["items"]}
    if name=="reminder_cancel":
        raw=args.get("id")
        if isinstance(raw,str) and raw.isascii() and raw.isdigit() and len(raw)<=10:raw=int(raw)
        ident=integer(raw,1,4294967295)
        device.call(f"/api/reminders/cancel/{ident}","POST")
        current=rows(device)["items"]
        if any(x.get("id")==ident for x in current):raise RuntimeError("cancellation not confirmed")
        return {"cancelled":True,"id":ident}
    if "title" in args and (not isinstance(args["title"],str) or len(args["title"])>80):
        raise ValueError("invalid title")
    before=rows(device)["items"]
    if name=="timer_create":
        seconds=integer(args.get("seconds"),10,7200)
        path=f"/api/timer/start/{seconds}"
        kind="timer"
    else:
        when=args.get("when")
        if not isinstance(when,str) or len(when)>40:raise ValueError("timezone-aware ISO time required")
        due=dt.datetime.fromisoformat(when)
        if due.tzinfo is None or due.second or due.microsecond:raise ValueError("minute-aligned timezone-aware time required")
        due=due.astimezone(JST)
        now_info=clock(device)
        if not now_info["clockReady"]:raise ValueError("device clock not synchronized")
        now=dt.datetime.fromisoformat(now_info["localTime"])
        next_due=now.replace(hour=due.hour,minute=due.minute,second=0,microsecond=0)
        if next_due<=now:next_due+=dt.timedelta(days=1)
        if due!=next_due:raise ValueError("Rust supports only the next occurrence of a JST time")
        repeat=args.get("repeat","once")
        if repeat not in ("daily","once"):raise ValueError("invalid repeat")
        for x in before:
            if x.get("kind")=="alarm" and x.get("hour")==due.hour and x.get("minute")==due.minute and x.get("daily")== (repeat=="daily"):
                return {"already_exists":True,"item":x,"title_stored":False,"persistent":False}
        kind="alarm";path=f"/api/reminders/alarm/{due.hour}/{due.minute}/{repeat}"
    device.call(path,"POST")
    current=rows(device)["items"]
    prior={x.get("id") for x in before}
    added=[x for x in current if x.get("id") not in prior and x.get("kind")==kind]
    if len(added)!=1:raise RuntimeError("registration not uniquely confirmed; inspect reminder list")
    return {"item":added[0],"title_stored":False,"persistent":False}

def schema(properties,required=()):
    return {"type":"object","properties":properties,"required":list(required),"additionalProperties":False}
STR={"type":"string"}
TOOLS=[
    {"name":"clock_now","description":"Read device clock","inputSchema":schema({})},
    {"name":"reminder_list","description":"List current RAM reservations (not history)","inputSchema":schema({"include_completed":{"type":"boolean"}})},
    {"name":"timer_create","description":"Create RAM timer 10..7200 seconds; title is not stored","inputSchema":schema({"seconds":{"type":"integer","minimum":10,"maximum":7200},"title":STR},["seconds"])},
    {"name":"alarm_create","description":"Create next JST occurrence, minute resolution; built-in tone only; title not stored","inputSchema":schema({"when":STR,"repeat":{"type":"string","enum":["once","daily"]},"title":STR},["when"])},
    {"name":"reminder_cancel","description":"Cancel one current reservation","inputSchema":schema({"id":{"type":["integer","string"]}},["id"])},
    {"name":"alarm_stop","description":"Stop ringing without cancelling future alarms","inputSchema":schema({})}
]

def rpc(device,msg):
    if not isinstance(msg,dict) or msg.get("jsonrpc")!="2.0":raise ValueError("invalid JSON-RPC")
    method=msg.get("method");ident=msg.get("id")
    params=msg.get("params",{})
    if not isinstance(params,dict):raise ValueError("invalid params")
    if method=="notifications/initialized" and "id" not in msg:return None
    # Require IDs for all mutating calls. No notification-driven changes.
    if "id" not in msg:raise ValueError("request id required")
    if method=="initialize":
        result={"protocolVersion":"2025-03-26","capabilities":{"tools":{}},"serverInfo":{"name":"stackchan-rust-ap","version":"0.1.0"}}
    elif method=="ping":result={}
    elif method=="tools/list":result={"tools":TOOLS}
    elif method=="tools/call":
        try:
            data=tools_call(device,params.get("name"),params.get("arguments",{}))
            result={"content":[{"type":"text","text":json.dumps(data,ensure_ascii=False)}],"isError":False}
        except (ValueError,RuntimeError,TypeError,OverflowError) as e:
            result={"content":[{"type":"text","text":str(e)}],"isError":True}
    else:return {"jsonrpc":"2.0","id":ident,"error":{"code":-32601,"message":"method not found"}}
    return {"jsonrpc":"2.0","id":ident,"result":result}

def private_json(path):
    fd=os.open(path,os.O_RDONLY|os.O_NOFOLLOW|os.O_NONBLOCK)
    with os.fdopen(fd,"r") as f:
        s=os.fstat(f.fileno())
        if not stat.S_ISREG(s.st_mode) or s.st_uid!=os.getuid() or s.st_mode&0o077 or s.st_size>4096:
            raise ValueError("unsafe private config file")
        return json.load(f)

def serve(device,token):
    class Handler(BaseHTTPRequestHandler):
        def log_message(self,*args):pass
        def send_json(self,status,value):
            data=json.dumps(value,ensure_ascii=False).encode() if value is not None else b""
            self.send_response(status);self.send_header("Content-Type","application/json");self.send_header("Content-Length",str(len(data)));self.end_headers();self.wfile.write(data)
        def do_POST(self):
            self.connection.settimeout(12)
            if self.path!="/mcp" or self.headers.get("Origin") or self.headers.get("Host")!="127.0.0.1:8090":
                return self.send_json(403,{"error":"forbidden"})
            if not hmac.compare_digest(self.headers.get("Authorization",""),"Bearer "+token):
                return self.send_json(401,{"error":"authorization required"})
            if self.headers.get("Transfer-Encoding") or len(self.headers.get_all("Content-Length",[]))!=1:
                return self.send_json(400,{"error":"invalid length"})
            try:
                n=int(self.headers["Content-Length"])
                if not 0<n<=MAX_BODY:raise ValueError("length")
                result=rpc(device,json.loads(self.rfile.read(n)))
                self.send_json(202 if result is None else 200,result)
            except (ValueError,TypeError,OSError):
                self.send_json(400,{"error":"invalid request"})
    print("[INFO] MCP bridge listening only on 127.0.0.1:8090; selected device transport required",flush=True)
    with HTTPServer(("127.0.0.1",8090),Handler) as server:server.serve_forever()

def sd_audio_list(device, start="/sd"):
    """Walk directories through the authenticated read-only FAT RPC."""
    import time

    todo = [start.rstrip("/")]
    files = []
    pages = 0
    while todo:
        directory = todo.pop()
        if pages:
            time.sleep(0.16)
        page = device.call("/api/sd/audio", file=directory)
        seen = set()
        while True:
            pages += 1
            if pages > 4096:
                raise RuntimeError("SD scan exceeded the directory/page limit")
            items = page.get("items")
            if not isinstance(items, list) or "next" not in page:
                raise RuntimeError("invalid SD directory response")
            for item in items:
                if not isinstance(item, dict):
                    raise RuntimeError("invalid SD directory entry")
                name, kind = item.get("name"), item.get("kind")
                if (not isinstance(name, str) or name in ("", ".", "..")
                        or "/" in name or "\\" in name or kind not in ("file", "directory")):
                    raise RuntimeError("invalid SD directory entry")
                path = f"{directory}/{name}"
                if kind == "directory":
                    if len(path.encode("utf-8")) > 360:
                        raise RuntimeError("SD directory path exceeds the USB limit")
                    todo.append(path)
                else:
                    files.append({"path": path, "bytes": integer(item.get("bytes"), 0, 0xffffffff)})
            cursor = page["next"]
            if cursor is None:
                break
            cursor = integer(cursor, 0, 0xffffffff)
            if cursor in seen:
                raise RuntimeError("SD directory cursor repeated")
            seen.add(cursor)
            # Space out read-only requests so the serial printer drains each page.
            time.sleep(0.16)
            page = device.call("/api/sd/audio", cursor=cursor)
    return {"files": files}

def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("mode",choices=("check","serve","sync","alarm-add","alarm-list","alarm-delete","alarm-stop","timer","sound-set","sound-list","sd-audio-list","sd-rename","settings-save","settings-status"))
    p.add_argument("--ap-config",type=Path,default=Path.home()/".config/stackchan/rust-local-ap.json")
    p.add_argument("--usb", metavar="PORT", help="use exclusive USB RPC instead of AP")
    p.add_argument("--at", help="alarm time HH:MM JST")
    p.add_argument("--daily", action="store_true")
    p.add_argument("--id", type=int)
    p.add_argument("--seconds", type=int)
    p.add_argument("--directory", help="start SD audio listing at this directory (default /sd)")
    p.add_argument("--file", help="SD path for alarm-add or sd-rename")
    p.add_argument("--name", help="new filename in the same directory for sd-rename")
    sound=p.add_mutually_exclusive_group()
    sound.add_argument("--alarm", help="default alarm WAV path or builtin")
    sound.add_argument("--timer", help="default timer WAV path or builtin")
    args=p.parse_args()
    has_sound = args.alarm is not None or args.timer is not None
    if (args.mode=="sound-set") != has_sound:
        p.error("sound-set requires exactly one of --alarm or --timer")
    if args.directory is not None and args.mode != "sd-audio-list":
        p.error("--directory is only valid with sd-audio-list")
    if args.file is not None and args.mode not in ("alarm-add", "sd-rename"):
        p.error("--file is only valid with alarm-add or sd-rename")
    if args.mode == "sd-rename" and (not args.file or not args.name):
        p.error("sd-rename requires --file and --name")
    if args.name is not None and args.mode != "sd-rename":
        p.error("--name is only valid with sd-rename")
    if not args.usb and (args.file is not None or args.mode in ("sound-set","sound-list","sd-audio-list","sd-rename","settings-save","settings-status")):
        p.error("this command requires --usb PORT")
    config=private_json(args.ap_config)
    device=UsbDevice(config.get("usb_token",config.get("web_token")),args.usb) if args.usb else Device(config["web_token"])
    if args.mode=="check":
        print(json.dumps(clock(device),ensure_ascii=False));return
    if args.mode!="serve":
        try:
            if args.mode=="sync":
                import time
                device.call(f"/api/clock/sync/{int(time.time())}/540","POST")
                result=clock(device)
                if not result["clockReady"]:raise RuntimeError("clock sync not confirmed")
            elif args.mode=="alarm-add":
                if not args.at or len(args.at)!=5 or args.at[2]!=":":raise ValueError("--at HH:MM required")
                h,m=map(int,args.at.split(":"))
                integer(h,0,23);integer(m,0,59)
                info=clock(device)
                if not info["clockReady"]:raise ValueError("device clock not synchronized; run sync")
                now=dt.datetime.fromisoformat(info["localTime"])
                due=now.replace(hour=h,minute=m,second=0,microsecond=0)
                if due<=now:due+=dt.timedelta(days=1)
                repeat="daily" if args.daily else "once"
                if args.file is None:
                    result=tools_call(device,"alarm_create",{"when":due.isoformat(),"repeat":repeat})
                else:
                    result=device.call(f"/api/reminders/alarm/{h}/{m}/{repeat}","POST",file=args.file)
            elif args.mode=="sound-set":
                kind,value=("alarm",args.alarm) if args.alarm is not None else ("timer",args.timer)
                result=device.call(f"/api/sound/{kind}","POST",file=value)
            elif args.mode=="sound-list":result=device.call("/api/sound")
            elif args.mode=="sd-audio-list":result=sd_audio_list(device, args.directory or "/sd")
            elif args.mode=="sd-rename":
                result=device.call("/api/sd/audio/rename", "POST", file=args.file, name=args.name)
            elif args.mode=="settings-save":result=device.call("/api/settings/save","POST")
            elif args.mode=="settings-status":result=device.call("/api/settings/status")
            elif args.mode=="alarm-list":result=rows(device)
            elif args.mode=="alarm-delete":result=tools_call(device,"reminder_cancel",{"id":args.id})
            elif args.mode=="alarm-stop":result=tools_call(device,"alarm_stop",{})
            else:result=tools_call(device,"timer_create",{"seconds":args.seconds})
            print(json.dumps(result,ensure_ascii=False))
        finally:
            if isinstance(device,UsbDevice):device.serial.close()
        return
    token=os.environ.get("STACKCHAN_MCP_TOKEN","")
    if len(token)<32 or not token.isascii() or not token.isalnum():
        raise ValueError("set independent alphanumeric STACKCHAN_MCP_TOKEN (at least 32 characters)")
    if token==device.token:raise ValueError("local token must differ from AP token")
    serve(device,token)

if __name__=="__main__":
    try:main()
    except (ValueError,RuntimeError,OSError,KeyError,TypeError) as e:
        print("[FATAL] STEP=MCP REASON="+str(e));raise SystemExit(1)
