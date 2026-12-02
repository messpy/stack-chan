#!/usr/bin/env python3
"""Local authenticated MCP compatibility bridge for the native Rust AP API.
No USB ownership, no cloud, no flash, no automatic service installation.
Read-only SD catalogue, bounded audition, and explicit music alarm commit.
No legacy Hub-specific operations or direct SD writes.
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
    def call(self,path,method="GET",body=None):
        payload=None if body is None else body.encode("utf-8")
        req=urllib.request.Request(BASE+path,method=method,data=payload,headers={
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
        "clock_now":set(),"sd_alarm_status":set(),"sd_files":{"offset"},"sd_preview":{"index"},
        "sd_alarm_create":{"when","repeat","file"},"sd_alarm_disable":set(),"reminder_list":{"include_completed"},
        "timer_create":{"seconds","title"},"alarm_create":{"when","repeat","title"},
        "reminder_cancel":{"id"},"alarm_stop":set()
    }
    if name not in allowed or set(args)-allowed[name]:raise ValueError("unsupported tool or arguments")
    if name=="clock_now":return clock(device)
    if name=="sd_alarm_status":return device.call("/api/sd-alarm")
    if name=="sd_files":
        offset=integer(args.get("offset",0),0,48)
        return device.call(f"/api/sd/files/{offset}")
    if name=="sd_preview":
        index=integer(args.get("index"),0,47)
        return device.call(f"/api/sd/preview/{index}","POST")
    if name=="sd_alarm_disable":
        result=device.call("/api/sd-alarm/disable","POST")
        if result.get("accepted") is not True:raise RuntimeError("save not accepted")
        return {"accepted":True,"persistent":False,"reboot_expected":True,"verify":"Reconnect AP and check sd_alarm_status for source=flash_disabled"}
    if name=="sd_alarm_create":
        file=args.get("file")
        if not isinstance(file,str) or not file.startswith("/") or len(file.encode("utf-8"))>240 or any(c in file for c in "\r\n\\") or not file.lower().endswith(".wav"):
            raise ValueError("exact WAV path from sd_files required")
        when=args.get("when")
        if not isinstance(when,str) or len(when)>40:raise ValueError("timezone-aware ISO time required")
        due=dt.datetime.fromisoformat(when)
        if due.tzinfo is None or due.second or due.microsecond:raise ValueError("minute-aligned timezone-aware time required")
        due=due.astimezone(JST)
        c=device.call("/api/clock")
        epoch=c.get("epoch")
        if type(epoch) is not int or c.get("rtc_persisted") is not True:raise ValueError("verified device RTC required")
        now=dt.datetime.fromtimestamp(epoch,JST)
        if (due-now).total_seconds()<60:raise ValueError("schedule at least 60 seconds ahead")
        repeat=args.get("repeat","once")
        if repeat not in ("once","daily"):raise ValueError("invalid repeat")
        if repeat=="daily":
            next_due=now.replace(hour=due.hour,minute=due.minute,second=0,microsecond=0)
            if next_due<=now:next_due+=dt.timedelta(days=1)
            if due!=next_due:raise ValueError("daily alarm starts at next JST occurrence")
        # Match the exact path from the onboard validated catalogue. No label guessing.
        offset=0;found=False
        for _ in range(12):
            page=device.call(f"/api/sd/files/{offset}")
            if any(row.get("path")==file for row in page.get("items",[])):found=True;break
            nxt=page.get("next")
            if nxt is None:break
            if type(nxt) is not int or not offset<nxt<=48:raise ValueError("invalid SD catalogue")
            offset=nxt
        if not found:raise ValueError("WAV not found in verified catalogue")
        state=device.call("/api/sd-alarm")
        if state.get("source")=="flash" and state.get("path")==file and state.get("next_due_ms")==int(due.timestamp())*1000 and state.get("daily")== (repeat=="daily") and state.get("media_valid") is True and state.get("state")=="Armed":
            return {"already_exists":True,"verified":True,"persistent":True,"status":state}
        rule=("daily "+due.strftime("%H:%M")) if repeat=="daily" else ("once "+str(int(due.timestamp())))
        result=device.call("/api/sd-alarm/save","POST",rule+"\n"+file+"\n")
        if result.get("accepted") is not True:raise RuntimeError("save not accepted")
        return {"accepted":True,"persistent":False,"reboot_expected":True,"file":file,"due":due.isoformat(),"verify":"Reconnect AP, call sd_alarm_status, compare path and next_due_ms; require Armed, source=flash, media_valid=true, rtc_persisted=true"}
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
    {"name":"sd_alarm_status","description":"Verify saved SD music alarm and actual filename, media, RTC, and playback state","inputSchema":schema({})},
    {"name":"sd_files","description":"List four validated onboard SD WAVs per page; no SD removal","inputSchema":schema({"offset":{"type":"integer","minimum":0,"maximum":48}})},
    {"name":"sd_preview","description":"Play up to ten seconds of an indexed onboard WAV for identification; no reservation change","inputSchema":schema({"index":{"type":"integer","minimum":0,"maximum":47}},["index"])},
    {"name":"sd_alarm_create","description":"Explicitly save a music alarm with exact SD path and reboot; must verify after reconnect, not claim persistence at acceptance","inputSchema":schema({"when":STR,"file":STR,"repeat":{"type":"string","enum":["once","daily"]}},["when","file"])},
    {"name":"sd_alarm_disable","description":"Explicitly disable persistent music alarm and reboot; verify after reconnect","inputSchema":schema({})},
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
    print("[INFO] MCP bridge listening only on 127.0.0.1:8090; AP connection required",flush=True)
    with HTTPServer(("127.0.0.1",8090),Handler) as server:server.serve_forever()

def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("mode",choices=("check","serve"))
    p.add_argument("--ap-config",type=Path,default=Path.home()/".config/stackchan/rust-local-ap.json")
    args=p.parse_args()
    device=Device(private_json(args.ap_config)["web_token"])
    if args.mode=="check":
        print(json.dumps(clock(device),ensure_ascii=False));return
    token=os.environ.get("STACKCHAN_MCP_TOKEN","")
    if len(token)<32 or not token.isascii() or not token.isalnum():
        raise ValueError("set independent alphanumeric STACKCHAN_MCP_TOKEN (at least 32 characters)")
    if token==device.token:raise ValueError("local token must differ from AP token")
    serve(device,token)

if __name__=="__main__":
    try:main()
    except (ValueError,RuntimeError,OSError,KeyError,TypeError) as e:
        print("[FATAL] STEP=MCP REASON="+str(e));raise SystemExit(1)
