#!/usr/bin/env python3
"""Проверить единый production lock и независимость фактического графа переносимого ядра."""
import json
import os
from pathlib import Path
import subprocess
import tomllib

ROOT = Path(__file__).resolve().parents[2]
HOST = ROOT / "src-tauri"
STAND = ROOT / "tools/devserver"
FUZZ = STAND / "fuzz"


def cargo(cwd, *args):
    return subprocess.check_output(["cargo", *args], cwd=cwd, text=True)


def metadata(cwd, manifest="Cargo.toml"):
    return json.loads(cargo(cwd, "metadata", "--locked", "--format-version=1", "--no-deps",
                            "--manifest-path", manifest))


def require(ok, message):
    if not ok:
        raise SystemExit(message)


def main():
    packages = {"evalvium", "evalvium-local-asr", "devserver", "evalvium-engine", "tauri-plugin-notification", "tauri-plugin-single-instance"}
    require(not (STAND / "Cargo.lock").exists(), "Стенд не должен иметь свой Cargo.lock")
    for cwd, manifest in [(ROOT, "tools/devserver/Cargo.toml"), (STAND, "Cargo.toml"), (HOST, "Cargo.toml")]:
        result = metadata(cwd, manifest)
        require(Path(result["workspace_root"]) == HOST, f"Другое рабочее пространство: {cwd}")
        require({p["name"] for p in result["packages"]} == packages, "Изменился состав workspace")
        if not os.environ.get("CARGO_TARGET_DIR") and not os.environ.get("CARGO_BUILD_TARGET_DIR"):
            expected = (HOST if cwd == HOST else STAND) / "target"
            require(Path(result["target_directory"]) == expected, f"Неожиданный каталог сборки: {result['target_directory']}")
    require(Path(metadata(FUZZ)["workspace_root"]) == FUZZ and (FUZZ / "Cargo.lock").is_file(), "Fuzz требует своего nightly lock")
    for pkg in ("devserver", "evalvium-engine"):
        # --target all включает зависимости Windows при запуске проверки на Linux.
        graph = cargo(STAND, "tree", "--locked", "-p", pkg, "--target", "all", "--edges", "normal,build",
                      "--prefix", "none", "--format", "{p}")
        names = {line.split(" ", 1)[0] for line in graph.splitlines() if line}
        require("evalvium-engine" in names and not any(n == "tauri" or n.startswith("tauri-") or n in {"evalvium","tinyasr","evalvium-local-asr"} for n in names),
                f"{pkg}: headless код получил зависимость от настольной оболочки")
    # Защитить проверенное ребро Windows-графа при слиянии ранее отдельных резолвов.
    lock = tomllib.loads((HOST / "Cargo.lock").read_text())["package"]
    suffix = [p for p in lock if p["name"] == "dirs-sys" and p["version"] == "0.5.0"]
    if suffix:
        require(all("windows-sys 0.61.2" in p["dependencies"] for p in suffix), "Изменилась проверенная зависимость dirs-sys 0.5.0")
    print("Один Cargo.lock для приложения, ядра и стенда; headless без Tauri; отдельный fuzz workspace.")


if __name__ == "__main__":
    main()
