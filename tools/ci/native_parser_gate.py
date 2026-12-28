"""Build and smoke-test the checked-out worker on the current native runner."""

import json
import os
import subprocess as sp
import sys
from pathlib import Path

root = Path(__file__).resolve().parents[2]
manifest = root / "tools/devserver/Cargo.toml"
args = [
    "cargo",
    "build",
    "--locked",
    "--release",
    "--manifest-path",
    str(manifest),
    "--bin",
    "devserver",
    "--message-format=json-render-diagnostics",
]
# Use Cargo's actual executable path even with shared/custom target directories.
p = sp.Popen(args, cwd=root, stdout=sp.PIPE, text=True, encoding="utf-8")
executables = []
for line in p.stdout:
    m = json.loads(line)
    if (
        m.get("reason") == "compiler-artifact"
        and m.get("executable")
        and m["target"]["name"] == "devserver"
    ):
        executables.append(Path(m["executable"]))
if p.wait() or len(executables) != 1 or not executables[0].is_file():
    sys.exit("Не удалось получить нативный devserver")
sp.run(
    [sys.executable, str(root / "tools/parser_worker_smoke.py"), str(executables[0])],
    cwd=root,
    check=True,
)
