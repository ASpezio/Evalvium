"""Measure restore in an isolated synthetic profile; no teacher files, network or grade generation."""
import argparse
import json
import os
from pathlib import Path
import random
import statistics
import struct
import subprocess
import tempfile
import time
import zipfile
import zlib


def png():
    def chunk(name, data):
        return struct.pack(">I", len(data)) + name + data + struct.pack(">I", zlib.crc32(name + data))
    pixels = random.Random(631).randbytes(96 * 96 * 3)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 96, 96, 8, 2, 0, 0, 0)) + chunk(
        b"IDAT", zlib.compress(b"".join(b"\0" + pixels[i:i + 288] for i in range(0, len(pixels), 288)))) + chunk(b"IEND", b"")


def fixture(root, count):
    docs, profile = root / "synthetic", root / "profile"
    docs.mkdir(); profile.mkdir()
    rows = []
    for i in range(count):
        name = f"Submission-{i:03}.docx"
        file = docs / name
        with zipfile.ZipFile(file, "w", zipfile.ZIP_DEFLATED) as z:
            z.writestr("word/document.xml", f'<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>Independent synthetic submission number {i}. This is only test material.</w:t></w:r></w:p></w:body></w:document>')
            if i == 0:
                # Not referenced in the body: an empty visible-image count alone is not sufficient.
                z.writestr("word/media/image1.png", png())
        source = docs / f"Supplement-{i:03}.txt"
        source.write_text(f"Unique synthetic attachment {i}", encoding="utf-8")
        rows.append({"path": str(file), "group": "Synthetic", "sources": [str(source)],
                     "outcome": {"status": "done", "override_grade": 5}})
    task = docs / "Scanned-assignment.pdf"
    # Task deliberately waits for explicit native PDF preparation; it is not claimed to have text/OCR.
    task.write_bytes(b"%PDF-1.4\n%%EOF\n")
    session = {"version": 1, "tasks": [{"path": str(task), "kind": "task"}] if count else [], "works": rows}
    (profile / "session.json").write_text(json.dumps(session), encoding="utf-8")
    (profile / "settings.json").write_text('{"onboarded":true}', encoding="utf-8")
    return profile


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("devserver", type=Path)
    parser.add_argument("--baseline", type=Path)
    parser.add_argument("--count", type=int, default=32)
    parser.add_argument("--repeat", type=int, default=5)
    parser.add_argument("--browser", action="store_true")
    args = parser.parse_args()
    binaries = {"candidate": str(args.devserver.resolve())}
    if args.baseline:
        binaries["baseline"] = str(args.baseline.resolve())
    if not 1 <= args.repeat <= 25 or not 1 <= args.count <= 1000:
        parser.error("Choose 1–25 rounds and 1–1000 synthetic submissions.")
    with tempfile.TemporaryDirectory(prefix="evalvium-startup-fixture-") as work:
        for count in (0, args.count):
            root = Path(work) / str(count)
            root.mkdir()
            profile = fixture(root, count)
            env = {**os.environ, "PROVERKA_DATA": str(profile), "EVALVIUM_DATA": str(profile)}
            results = {key: [] for key in binaries}
            for run in range(args.repeat + 1):
                keys = list(binaries) if run % 2 == 0 else list(reversed(binaries))
                for key in keys:
                    t0 = time.perf_counter()
                    # Both hosts call the identical Core::new before showing the window or accepting MCP.
                    # EOF exits immediately: includes process startup/exit, not native WebView rendering.
                    subprocess.run([binaries[key], "mcp"], env=env, input=b"", check=True,
                                   stdout=subprocess.DEVNULL, timeout=600)
                    if run:
                        results[key].append(round(1000 * (time.perf_counter() - t0)))
            for key, ms in results.items():
                print(json.dumps({"submissions": count, "supplements": count, "build": key,
                                  "median_ms": statistics.median(ms), "samples_ms": ms}), flush=True)
            if args.browser and count:
                subprocess.run(["node", str(Path(__file__).with_name("startup_restore_ui_smoke.js")),
                                binaries["candidate"], str(profile), str(count)], env=env, check=True, timeout=180)


if __name__ == "__main__":
    main()
