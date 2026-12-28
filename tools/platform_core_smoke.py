"""Private, synthetic-only smoke of the real headless engine IPC on Unix (not a desktop release).
Run: python3 tools/platform_core_smoke.py /path/to/devserver
No external HTTP or desktop keyring is required. The executable is restarted.
"""
import json
import os
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import time
from urllib import error, request


class Server:
    def __init__(self, exe, home, profile):
        with socket.socket() as test:
            test.bind(("127.0.0.1", 0))
            port = test.getsockname()[1]
        self.base = f"http://127.0.0.1:{port}"
        env = dict(os.environ, HOME=str(home), XDG_CONFIG_HOME=str(home / ".config"),
                   XDG_DATA_HOME=str(home / ".local/share"), PROVERKA_DATA=str(profile))
        # Never reach the desktop of the user running the test.
        env["DBUS_SESSION_BUS_ADDRESS"] = f"unix:path={home}/no-desktop-bus"
        self.proc = subprocess.Popen([exe, "serve", str(port), "ui"], env=env,
                                     stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
        try:
            for _ in range(160):
                if self.proc.poll() is not None:
                    raise RuntimeError(self.proc.stderr.read().decode())
                try:
                    self.headers = {"Origin": self.base, "Content-Type": "application/json",
                                    "X-Proverka-Client": "devserver"}
                    token = self.read("/dev-session")["token"]
                    self.headers["X-Proverka-Session"] = token
                    return
                except error.URLError:
                    time.sleep(.05)
            raise RuntimeError("stand did not start")
        except BaseException:
            self.stop()
            raise

    def stop(self):
        self.proc.terminate()
        self.proc.wait(timeout=10)
        self.proc.stderr.close()

    def read(self, path, payload=None):
        data = None if payload is None else json.dumps(payload).encode()
        with request.urlopen(request.Request(self.base+path, data=data, headers=self.headers), timeout=12) as res:
            return json.load(res)

    def call(self, name, **args):
        return self.read("/api/"+name, args)

    def reject(self, name, **args):
        try:
            self.call(name, **args)
        except error.HTTPError as ex:
            assert ex.code == 400
            return
        raise AssertionError(f"{name} unexpectedly succeeded")


def run(exe):
    with tempfile.TemporaryDirectory(prefix="pv-platform-test-") as root:
        home, profile = Path(root), Path(root)/"Новый профиль"
        server = Server(exe, home, profile)
        try:
            st = server.call("state")["settings"]
            assert st["ui_language"] == "ru"
            caps = st["platform_capabilities"]
            assert caps["os"] in ("linux", "macos") and not caps["automatic_updates"]
            assert caps["desktop_supported"] is False
            assert not caps["native_powerpoint"] and not caps["python_execution"]
            assert server.call("set_settings", settings={"ui_language":"en"})["ui_language"] == "en"
            server.reject("set_settings", settings={"ui_language": "broken"})
            assert server.call("update_check", auto=False)["supported"] is False
            assert server.call("autostart", action="set", enabled=True)["supported"] is False
            for backend in ("microsoft", "libreoffice"):
                server.reject("office_reference_view", backend=backend, path="/test/report.doc", confirmed=True, source_revision="0"*64)
            server.reject("update_download", url="https://github.com/x/not-a-native-package.exe",
                          size=600000, version="99.0.0", digest="")
            server.reject("update_download", url="https://github.com/ASpezio/Evalvium/releases/download/v99.0.0/Evalvium.exe", size=600000, version="99.0.0", digest="sha256:"+"a"*64)
            server.reject("update_apply", script=str(profile/"invalid.ps1"))
            assert not (profile/"updates").exists()
            # No active process, no native AppContainer, no code is executed.
            server.reject("subject_execution_policy", enabled=True)
            server.call("journal_set", group="QA", student="Fixture A", code="PR1", grade=4, comment="fixture")
            server.call("journal_storage_switch", target="sqlite", confirmed=True)
            server.call("journal_set", group="QA", student="Fixture A", code="PR1", grade=5, comment="updated")
        finally:
            server.stop()
        server = Server(exe, home, profile)
        try:
            assert server.call("state")["settings"]["ui_language"] == "en"
            assert "Fixture A" in json.dumps(server.call("journal"), ensure_ascii=False)
            server.call("journal_storage_switch", target="json", confirmed=True)
            assert "Fixture A" in (profile/"journal.json").read_text()
            server.reject("vault_enable", password="no")
            assert not (profile/"vault.json").exists()
            if caps["os"] == "linux":
                server.reject("vault_enable")  # no desktop Secret Service in this fixture
                assert not (profile/"vault.json").exists()
            server.call("vault_enable", password="test password only")
            meta=json.loads((profile/"vault.json").read_text())
            assert "pw" in meta and "wrapped" not in meta and "Fixture A" not in (profile/"journal.json").read_bytes().decode(errors="ignore")
            server.call("vault_lock")
            assert server.call("vault_status")["locked"]
            assert server.call("vault_status")["ui_language"] == "en"
            server.call("set_settings", settings={"ui_language":"ru"})
        finally:
            server.stop()
        server = Server(exe, home, profile)
        try:
            locked=server.call("state")
            assert locked["vault_locked"] and locked["settings"]["ui_language"] == "ru"
            server.reject("vault_unlock", password="not the fixture password")
            server.call("vault_unlock", password="test password only")
            assert "Fixture A" in json.dumps(server.call("journal"), ensure_ascii=False)
            assert not server.call("vault_status")["locked"]
        finally:
            server.stop()
    print("PASS: real headless engine IPC; locale restart/lock; JSON > SQLite edit > restart > JSON; encrypted password-only restart/recovery; foreign updater and execution denied.")

if __name__ == "__main__":
    run(Path(sys.argv[1]).absolute())
