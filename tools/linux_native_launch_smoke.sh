#!/usr/bin/env bash
# Real Tauri/WebKitGTK launch of each built DEB. Isolated HOME, an ephemeral
# virtual display and session bus, no installation and no desktop credentials.
set -euo pipefail
root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
packages="$root/dist/linux/x86_64/release"
# WebKit and the session bus may outlive the application process briefly.
# Reap only processes carrying this run's unique QA_TEMP marker before removing
# its isolated profile. pidfds prevent signalling an unrelated recycled PID.
cleanup() {
  local original_status=$? cleanup_status=0
  env -u QA_TEMP python3 - "$temp" <<'PY_CLEANUP' || cleanup_status=$?
import os
import shutil
import signal
import sys
import time
from pathlib import Path

temp = Path(sys.argv[1])
marker = b"QA_TEMP=" + os.fsencode(temp)

def owned_processes():
    for entry in Path("/proc").iterdir():
        if not entry.name.isdecimal() or int(entry.name) == os.getpid():
            continue
        try:
            fd = os.pidfd_open(int(entry.name))
        except (ProcessLookupError, PermissionError):
            continue
        try:
            # The exact environment marker is generated for this edition only.
            if marker in (entry / "environ").read_bytes().split(b"\0"):
                yield fd
        except (FileNotFoundError, ProcessLookupError, PermissionError):
            pass
        finally:
            os.close(fd)

def wait_for_exit(seconds, sig=None):
    deadline = time.monotonic() + seconds
    while True:
        alive = False
        for fd in owned_processes():
            alive = True
            if sig is not None:
                try:
                    signal.pidfd_send_signal(fd, sig)
                except ProcessLookupError:
                    pass
        if not alive:
            return True
        if time.monotonic() >= deadline:
            return False
        time.sleep(0.1)

if not wait_for_exit(2) and not wait_for_exit(2, signal.SIGTERM):
    if not wait_for_exit(2, signal.SIGKILL):
        sys.exit(f"Test processes still running for {temp}")

# A late filesystem operation can race with removal. Retry only this
# disposable profile, and fail if it cannot actually be removed.
for attempt in range(10):
    try:
        shutil.rmtree(temp)
    except FileNotFoundError:
        if temp.exists():
            time.sleep(0.2)
            continue
    except OSError:
        if attempt == 9:
            raise
        time.sleep(0.2)
        continue
    if not temp.exists():
        break
else:
    sys.exit(f"Could not remove test profile {temp}")
PY_CLEANUP
  # Preserve failed launch/assertion status even if cleanup succeeds.
  if (( original_status != 0 )); then
    exit "$original_status"
  fi
  exit "$cleanup_status"
}
for edition in Full Checking Journal; do
  temp=$(mktemp -d)
  (
    trap cleanup EXIT
    dpkg-deb -x "$packages/Evalvium-$edition-linux-x86_64.deb" "$temp/package"
    export HOME="$temp/home" XDG_CONFIG_HOME="$temp/home/config" XDG_DATA_HOME="$temp/home/data" XDG_CACHE_HOME="$temp/home/cache" XDG_RUNTIME_DIR="$temp/home/run"
    mkdir -p "$HOME" "$XDG_CONFIG_HOME" "$XDG_DATA_HOME" "$XDG_CACHE_HOME" "$XDG_RUNTIME_DIR"
    chmod 700 "$XDG_RUNTIME_DIR"
    unset PROVERKA_DATA EVALVIUM_DATA DBUS_SESSION_BUS_ADDRESS
    export GDK_BACKEND=x11 LIBGL_ALWAYS_SOFTWARE=1
    export QA_APP="$temp/package/usr/bin/Evalvium" QA_TEMP="$temp"
    timeout 40s xvfb-run -a -s '-screen 0 1440x1000x24 -nolisten tcp' dbus-run-session -- bash -c '
      set -euo pipefail
      "$QA_APP" --tray > "$QA_TEMP/app.log" 2>&1 &
      pid=$!
      trap '\''kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true'\'' EXIT
      wid=""
      for _ in $(seq 1 36); do
        kill -0 "$pid" || { cat "$QA_TEMP/app.log"; exit 1; }
        wid=$(xdotool search --onlyvisible --pid "$pid" 2>/dev/null | head -1 || true)
        [ -z "$wid" ] || break
        sleep 0.5
      done
      [ -n "$wid" ] || { cat "$QA_TEMP/app.log"; exit 1; }
      title=$(xdotool getwindowname "$wid")
      [[ "$title" == *Evalvium* ]] || { echo "Bad window title: $title"; exit 1; }
      timeout 10s "$QA_APP" > "$QA_TEMP/second.log" 2>&1
      kill -0 "$pid"
      xdotool search --onlyvisible --pid "$pid" >/dev/null
      echo "Visible native WebKitGTK window; second launch preserved first instance: $title"
    '
  )
  echo "$edition: native launch PASS"
done
