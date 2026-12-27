#!/usr/bin/env bash
# Проверяем версии из lock-файла приложения, не запускаем графическую сессию пользователя.
set -euo pipefail
root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
cd "$root/src-tauri"
[[ $(uname -s) == Linux ]] || { echo "Требуется Linux" >&2; exit 1; }
log=$(mktemp)
trap 'unlink "$log"' EXIT
profile=${EVALVIUM_DBUS_TEST_PROFILE:-release}
common=(cargo test --locked --profile "$profile")
# Сначала компилируем: таймаут шины ниже измеряет тест, не скорость компилятора.
"${common[@]}" --no-run -p tauri-plugin-notification --lib --test linux_dbus
"${common[@]}" --no-run -p tauri-plugin-single-instance --test dbus_errors --test instance_lock
run() {
  local expected=$1
  shift
  timeout 180s dbus-run-session -- env EVALVIUM_PRIVATE_TEST_BUS=1 "$@" 2>&1 | tee "$log"
  grep -Eq "^test result: ok\\. $expected passed; 0 failed;" "$log"
}
run '[1-9][0-9]*' "${common[@]}" -p tauri-plugin-notification --lib
run 1 "${common[@]}" -p tauri-plugin-notification --test linux_dbus -- --exact desktop_notification_round_trip --ignored
run 1 "${common[@]}" -p tauri-plugin-single-instance --test dbus_errors -- --exact dbus_setup_errors --ignored
# second_instance это вспомогательный дочерний процесс, а не самостоятельный тест.
run 5 "${common[@]}" -p tauri-plugin-single-instance --test instance_lock -- --ignored --skip second_instance --test-threads=1
