#!/usr/bin/env bash
# Build locally on the target OS; never tags, publishes or uploads artifacts.
set -euo pipefail
shopt -s nullglob
root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
edition=${1:-all}
arch=${2:-native}
format=${3:-default}
case "$edition" in full|checking|journal|all) ;; *) echo "Usage: $0 [full|checking|journal|all] [native|universal|aarch64|x86_64] [default|deb|appimage|dmg]" >&2; exit 2;; esac
args=()
cli=(cargo tauri)
if command -v tauri >/dev/null 2>&1; then cli=(tauri); fi
os=$(uname -s)
cd "$root/src-tauri"
native=$(rustc -vV | sed -n 's/^host: //p')
target=""
case "$os" in
  Darwin)
    os=macos; [ "$format" != default ] || format=dmg
    [ "$format" = dmg ] || { echo "macOS builds app + dmg" >&2; exit 2; }
    case "$arch" in native) arch=${native%%-*};; universal) target=universal-apple-darwin;; aarch64|x86_64) target="$arch-apple-darwin";; *) echo "Unknown CPU: $arch" >&2; exit 2;; esac
    # Local, ad-hoc signing only. Never submit to Apple's notary service as
    # a side effect of inherited developer credentials.
    unset APPLE_ID APPLE_PASSWORD APPLE_TEAM_ID APPLE_API_KEY APPLE_API_KEY_PATH APPLE_API_ISSUER
    export APPLE_SIGNING_IDENTITY="-"
    args+=(--bundles app,dmg)
    export MACOSX_DEPLOYMENT_TARGET=${MACOSX_DEPLOYMENT_TARGET:-12.0}
    ;;
  Linux)
    os=linux
    case "$arch" in native) arch=${native%%-*};; aarch64|x86_64) [ "$arch" = "${native%%-*}" ] || { echo "Build Linux packages on native $arch" >&2; exit 2; };; *) echo "Unknown CPU: $arch" >&2; exit 2;; esac
    case "$format" in deb|appimage) args+=(--bundles "$format");; default) args+=(--bundles deb,appimage);; *) echo "Linux builds deb and/or appimage" >&2; exit 2;; esac
    ;;
  *) echo "Windows: use tools/editions.ps1 and tools/make_setup.ps1" >&2; exit 2;;
esac
profile=release
if [ "${PV_DEBUG_BUNDLE:-0}" = 1 ]; then args+=(--debug); profile=debug; fi
if [ -n "$target" ]; then args+=(--target "$target"); fi
if [ -n "${CARGO_TARGET_DIR:-}" ]; then
  mkdir -p "$CARGO_TARGET_DIR"; targetdir=$(cd "$CARGO_TARGET_DIR" && pwd)
else
  targetdir=$(cargo metadata --format-version 1 --no-deps --locked | node -p "JSON.parse(require('fs').readFileSync(0,'utf8')).target_directory")
fi
mkdir -p "$targetdir" "$root/dist/$os/$arch/$profile"
lock="$targetdir/.proverka-packaging.lock"
mkdir "$lock" || { echo "Another packaging run or stale lock: $lock" >&2; exit 1; }
marker="$lock/start"
trap 'unlink "$marker" 2>/dev/null || true; rmdir "$lock"' EXIT
base="$targetdir${target:+/$target}/$profile/bundle"
out="$root/dist/$os/$arch/$profile"
editions=("$edition")
if [ "$edition" = all ]; then editions=(journal checking full); fi
for ed in "${editions[@]}"; do
  extra=()
  case "$ed" in full) tag=Full;; checking) tag=Checking;; journal) tag=Journal;; esac
  if [ "$ed" != full ]; then
    extra+=(--features "$ed-only")
    # Apply physical edition display metadata, not productName/identifier.
    # Tauri CLI reads this overlay before Cargo (bundle names and launcher files).
    if [ "$os" = macos ]; then
      overlay="macos/$ed/brand.json"
    else
      overlay="linux/$ed.brand.json"
    fi
    extra+=(--config "$overlay")
  fi
  touch "$marker"
  "${cli[@]}" build --ci "${args[@]}" ${extra[@]+"${extra[@]}"} -- --locked
  prefix="Evalvium-$tag-$os-$arch"
  for kind in deb appimage dmg; do
    case "$kind:$os:$format" in deb:linux:default|appimage:linux:default|deb:linux:deb|appimage:linux:appimage|dmg:macos:dmg) ;; *) continue;; esac
    suffix=$kind; [ "$kind" != appimage ] || suffix=AppImage
    candidates=()
    for file in "$base/$kind/"*."$suffix"; do [ ! "$file" -nt "$marker" ] || candidates+=("$file"); done
    if [ "${#candidates[@]}" != 1 ]; then echo "Expected exactly one newly built $suffix in $base/$kind" >&2; exit 1; fi
    cp -p "${candidates[0]}" "$out/$prefix.$suffix"
    printf 'Built %s\n' "$out/$prefix.$suffix"
  done
done
