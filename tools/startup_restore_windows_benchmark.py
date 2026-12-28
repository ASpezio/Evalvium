"""Windows: время реального защищённого ридера и готовой очереди, только на синтетических работах."""
import argparse
import json
import os
from pathlib import Path
import re
import statistics
import subprocess
import tempfile
import threading
import time
import urllib.request

from startup_restore_smoke import fixture


def measure(binary, profile, ui, count):
    env = {**os.environ, "EVALVIUM_DATA": str(profile), "PROVERKA_DATA": str(profile)}
    started = time.perf_counter()
    proc = subprocess.Popen([str(binary), "serve", "0", str(ui)], env=env, cwd=profile.parent,
                            stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE,
                            creationflags=subprocess.CREATE_NO_WINDOW)
    watchdog = threading.Timer(180, proc.kill)
    watchdog.start()
    try:
        # Стенд открывает локальный сокет только после Core::new, до первого запроса UI.
        first = proc.stderr.readline().decode("utf-8", "replace")
        ready = re.search(r"http://127\.0\.0\.1:\d+", first)
        if not ready:
            raise RuntimeError("Тестовое ядро не запустилось: " + first[:300])
        core_ms = round(1000 * (time.perf_counter() - started))
        base = ready.group()
        session = urllib.request.Request(base + "/dev-session", headers={"Origin": base, "X-Proverka-Client": "devserver"})
        with urllib.request.urlopen(session, timeout=10) as res:
            token = json.load(res)["token"]
        req = urllib.request.Request(base + "/api/state", data=b"{}", headers={
            "Content-Type": "application/json", "Origin": base, "X-Proverka-Session": token})
        with urllib.request.urlopen(req, timeout=90) as res:
            state = json.load(res)
        queue_ms = round(1000 * (time.perf_counter() - started))
        assert not state.get("session_recovery_failed"), "Не удалось восстановить профиль"
        assert len(state["works"]) == count and len(state["tasks"]) == int(count > 0)
        assert all(not w.get("source_unavailable") and w["outcome"]["override_grade"] == 5
                   and len(w["sources"]) == 1 and w["words"] > 0 for w in state["works"])
        assert sum(w["pages"] for w in state["works"]) == int(count > 0)
        return core_ms, queue_ms
    finally:
        watchdog.cancel()
        if proc.poll() is None:
            proc.terminate()
        proc.wait(timeout=10)
        proc.stderr.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binaries", nargs="+", type=Path, help="Собранные devserver.exe для сравнения")
    parser.add_argument("--count", type=int, default=32)
    parser.add_argument("--repeat", type=int, default=3)
    args = parser.parse_args()
    if os.name != "nt" or not 1 <= args.repeat <= 25 or not 0 <= args.count <= 1000:
        parser.error("Нужны Windows, от 0 до 1000 искусственных работ и от 1 до 25 повторов.")
    bins = [b.resolve(strict=True) for b in args.binaries]
    ui = Path(__file__).resolve().parents[1] / "ui"
    with tempfile.TemporaryDirectory(prefix="evalvium-startup-fixture-") as work:
        profiles = {}
        for i, b in enumerate(bins):
            base = Path(work) / str(i)
            base.mkdir()
            profiles[b] = fixture(base, args.count)
        samples = {b: [] for b in bins}
        for run in range(args.repeat + 1):
            for b in (bins if run % 2 == 0 else bins[::-1]):
                ms = measure(b, profiles[b], ui, args.count)
                if run:
                    samples[b].append(ms)
        for b, times in samples.items():
            print(json.dumps({"build": b.name, "submissions": args.count, "supplements": args.count,
                              "core_ms": statistics.median(x for x, _ in times),
                              "queue_ms": statistics.median(y for _, y in times), "samples_ms": times}))


if __name__ == "__main__":
    main()
