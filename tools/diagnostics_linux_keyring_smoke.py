#!/usr/bin/env python3
"""Real diagnostics UI/ZIP, deterministic offline and synthetic-keyring cases.

Linux QA only. Builds a disposable, offline *devserver*, never the installed
app or release target. No desktop keyring/user profile access, no persistence
of test credentials. Uses Chromium/Playwright already installed for UI QA.
"""
import hmac
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import os
from pathlib import Path
import re
import secrets
import shutil
import subprocess
import sys
import tempfile
import threading

ROOT = Path(__file__).resolve().parents[1]
# This executable lives only inside the private temporary fixture. It accepts
# only the exact secret-tool contract and never prints data to the test logs.
HELPER = '''#!/usr/bin/env python3
import http.client, os, re, sys
if os.getenv("PV_DIAGNOSTICS_EXPECT") == "no-keyring": sys.exit(1)
args=sys.argv[1:]
if not args or args[0] not in ("store","lookup"): sys.exit(2)
store=args.pop(0)=="store"
if store and (not args or args.pop(0)!="--label=Evalvium: local profile protection"): sys.exit(2)
if len(args)!=4 or args[:3]!=["application","ru.pspu.proverka","slot"] or not re.fullmatch("[a-f0-9]{32}",args[3]):sys.exit(2)
value=sys.stdin.buffer.read(65) if store else None
if store and not re.fullmatch(b"[a-f0-9]{64}",value):sys.exit(2)
c=http.client.HTTPConnection("127.0.0.1",int(os.environ["PV_QA_KEYRING_PORT"]),timeout=3)
c.request("PUT" if store else "GET","/"+args[3],body=value,headers={"Authorization":os.environ["PV_QA_KEYRING_COOKIE"]})
r=c.getresponse()
if r.status!=200:sys.exit(1)
data=r.read(65)
if not store:sys.stdout.buffer.write(data)
'''

def run():
    if not sys.platform.startswith("linux"):
        raise SystemExit("Linux QA only")
    chromium=os.environ.get("CHROMIUM")
    if not chromium:
        # Prefer the same installed browser as the other Playwright tests;
        # distribution wrapper scripts can exist without their actual binary.
        try:
            candidate=subprocess.check_output(["node","-e","process.stdout.write(require('playwright').chromium.executablePath())"],cwd=ROOT,text=True,timeout=10).strip()
            if Path(candidate).is_file() and os.access(candidate,os.X_OK):chromium=candidate
        except (OSError,subprocess.SubprocessError):pass
    chromium=chromium or shutil.which("chromium") or shutil.which("google-chrome")
    if not chromium:raise SystemExit("Set CHROMIUM to the local Chromium executable")
    mem={}; cookie=secrets.token_urlsafe(32)
    class Mock(BaseHTTPRequestHandler):
        def log_message(self,*_):pass
        def respond(self,write):
            if not hmac.compare_digest(self.headers.get("Authorization",""),cookie) or not re.fullmatch("/[a-f0-9]{32}",self.path):
                self.send_error(403);return
            if write:
                if self.headers.get("Content-Length")!="64":self.send_error(400);return
                val=self.rfile.read(64)
                if self.path in mem or not re.fullmatch(b"[a-f0-9]{64}",val):self.send_error(400);return
                mem[self.path]=val
            if self.path not in mem:self.send_error(404);return
            out=b"" if write else mem[self.path]
            self.send_response(200);self.send_header("Content-Length",str(len(out)));self.end_headers();self.wfile.write(out)
        def do_GET(self):self.respond(False)
        def do_PUT(self):self.respond(True)
    with tempfile.TemporaryDirectory(prefix="pz-diagnostics-keyring-") as raw, ThreadingHTTPServer(("127.0.0.1",0),Mock) as mock:
        temp=Path(raw);helper=temp/"test-secret-tool";helper.write_text(HELPER);helper.chmod(0o700)
        target=temp/"devserver-target"
        env={**os.environ,"PROVERKA_LIBSECRET_TOOL":str(helper),"CARGO_TARGET_DIR":str(target),"CARGO_PROFILE_DEV_DEBUG":"0","CARGO_INCREMENTAL":"0"}
        subprocess.run(["cargo","build","--offline","--locked","--manifest-path",str(ROOT/"tools/devserver/Cargo.toml"),"--bin","devserver"],env=env,cwd=ROOT,check=True,timeout=900)
        t=threading.Thread(target=mock.serve_forever,daemon=True);t.start()
        try:
            for mode in ("no-keyring","synthetic-keyring"):
                home=temp/mode;home.mkdir(mode=0o700)
                qa={**env, "PV_BUILD":"debug", "PV_UI_DIR":str(ROOT/"ui"), "CHROMIUM":chromium, "HOME":str(home),
                    "XDG_CONFIG_HOME":str(home/".config"),"XDG_DATA_HOME":str(home/".local/share"),
                    "DBUS_SESSION_BUS_ADDRESS":"unix:path="+str(home/"no-session-bus"),"PV_DIAGNOSTICS_EXPECT":mode,
                    "PV_QA_KEYRING_PORT":str(mock.server_port),"PV_QA_KEYRING_COOKIE":cookie}
                subprocess.run(["node",str(ROOT/"tools/diagnostics_smoke.js")],env=qa,cwd=ROOT,check=True,timeout=120)
                assert bool(mem)==(mode=="synthetic-keyring")
                if mode=="synthetic-keyring":
                    # The prior edition used this directory and the same OS
                    # service attribute. A renamed profile must reuse that slot,
                    # not register a second account or rewrite the stored key.
                    current=home/".config"/"evalvium-system-store"
                    legacy=home/".config"/"proverka-system-store"
                    before=(current/"slot").read_bytes()
                    assert len(before)==16 and len(mem)==1
                    current.rename(legacy)
                    subprocess.run(["node",str(ROOT/"tools/diagnostics_smoke.js")],env=qa,cwd=ROOT,check=True,timeout=120)
                    assert (legacy/"slot").read_bytes()==before and len(mem)==1 and not current.exists()
                    # A second real IPC consumer exercises Moodle token exchange,
                    # persisted protection, restart and disconnect without ever
                    # calling the desktop credential store or a real LMS.
                    subprocess.run(["node",str(ROOT/"tools/platform_smoke.js")],env={**qa,"PV_PLATFORM_MOODLE_ONLY":"1"},cwd=ROOT,check=True,timeout=120)
                    assert (legacy/"slot").read_bytes()==before and len(mem)==1 and not current.exists()
                    # Full remembered chat-send consent lifecycle, with actual
                    # encrypted persistence and real local synthetic model IPC.
                    subprocess.run(["node",str(ROOT/"tools/chat_api_smoke.js")],env=qa,cwd=ROOT,check=True,timeout=180)
                    assert (legacy/"slot").read_bytes()==before and len(mem)==1 and not current.exists()
        finally:mock.shutdown();t.join();mem.clear()
    print("PASS: disposable Linux test binary and both diagnostic consent paths; no system credential or profile accessed.")
if __name__=="__main__":run()
