"""Validate the exact qualified PDFium resources before and after packaging."""

import argparse
import json
import pathlib
import sys
import subprocess

ROOT = pathlib.Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools"))
from stage_native_pdf import LOCK, VERIFIER_VERSION, sha, provenance_subjects

TARGETS = {
    "windows-x86_64": "win-x86_64",
    "linux-x86_64": "linux-x86_64",
}


def require(condition, message):
    if not condition:
        raise ValueError(message)


def read(path, size=None):
    require(path.is_file() and not path.is_symlink(), f"Not a regular file: {path.name}")
    if size is not None:
        require(path.stat().st_size == size, f"Size mismatch: {path.name}")
    return path.read_bytes()


def files(directory):
    require(directory.is_dir() and not directory.is_symlink(), "Invalid runtime directory")
    result = set()
    for path in directory.rglob("*"):
        require(
            not path.is_symlink() and (path.is_dir() or path.is_file()), "Unexpected runtime link"
        )
        if path.is_file():
            result.add(path.relative_to(directory).as_posix())
    return result


def metadata(target, runtime):
    row = LOCK["targets"][target]
    expected = {
        *row["notice_sha256"],
        "notices-combined.txt",
        "published-provenance.json",
        "build-info.json",
    }
    expected.add(row["library"])
    require(files(runtime) == expected, "PDFium runtime differs from qualified file list")
    for name, digest in row["notice_sha256"].items():
        require(sha(read(runtime / name)) == digest, f"License notice differs: {name}")
    require(
        sha(read(runtime / "notices-combined.txt")) == row["notices_utf8_sha256"],
        "Combined licenses differ",
    )
    raw = read(runtime / "published-provenance.json")
    require(sha(raw) == row["provenance_sha256"], "Publisher proof differs")
    subjects = provenance_subjects(json.loads(raw), row)
    info = json.loads(read(runtime / "build-info.json"))
    require(
        info
        == {
            "target": target,
            "version": row["version"],
            "wheel": row["wheel"],
            "wheel_sha256": row["wheel_sha256"],
            "library_sha256": row["library_sha256"],
            "published_provenance_subjects": subjects,
            "cryptographic_attestation_verified": True,
            "verifier": VERIFIER_VERSION,
            "notices_utf8_sha256": row["notices_utf8_sha256"],
        },
        "Missing independent Sigstore proof",
    )
    require(
        sha(read(runtime / row["library"], row["library_size"])) == row["library_sha256"],
        "Unqualified native library",
    )
    return row


def verify_windows(runtime, executable):
    row = metadata("win-x86_64", runtime)
    binary = read(executable)
    require(
        read(runtime / row["library"]) in binary,
        "Standalone Windows executable lacks exact embedded PDFium",
    )
    require(
        read(runtime / "notices-combined.txt") in binary,
        "Standalone Windows executable lacks full component notices",
    )


def selftest(executable):
    # This early native command exits before any desktop profile opens. Windows
    # GUI binaries may produce no stdout, so the real exit status is authoritative.
    subprocess.run(
        [str(executable.resolve()), "--evalvium-native-pdf-self-test"], check=True, timeout=90
    )
    print("native-pdf self-test OK:", executable.name)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument(
        "command",
        choices=["verify", "verify-windows", "selftest-windows"],
    )
    p.add_argument("platform", choices=TARGETS)
    p.add_argument("runtime", type=pathlib.Path)
    p.add_argument("paths", nargs="*", type=pathlib.Path)
    a = p.parse_args()
    target = TARGETS[a.platform]
    if a.command == "verify":
        metadata(target, a.runtime)
    else:
        require(a.platform == "windows-x86_64", "Windows only")
        verify_windows(a.runtime, *a.paths)
        if a.command == "selftest-windows":
            selftest(a.paths[0])
    print(f"{a.command}: {a.platform} qualified PDFium resources")


if __name__ == "__main__":
    main()
