#!/usr/bin/env bash
# Real Tauri/WebKitGTK launch of each built DEB. Isolated HOME, an ephemeral
# virtual display and session bus, no installation and no desktop credentials.
set -euo pipefail
root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
packages="$root/dist/linux/x86_64/release"
for edition in Full Checking Journal; do
  temp=$(mktemp -d)
  (
    trap 'rm -rf -- "$temp"' EXIT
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
