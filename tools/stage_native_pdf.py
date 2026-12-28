"""Build-time-only qualification, staging and deterministic license preservation.

Requires the exact publisher and complete Sigstore verification for release
staging. Never imports or executes code from the PDFium wheel.
"""

import argparse
import base64
import hashlib
import io
import json
import pathlib
import subprocess
import tempfile
import urllib.request
import zipfile

ROOT = pathlib.Path(__file__).resolve().parents[1]
LOCK_PATH = ROOT / "tools/native-pdfium-lock.json"
LOCK = json.loads(LOCK_PATH.read_text(encoding="utf-8"))
PUBLISHER = "https://github.com/pypdfium2-team/pypdfium2"
VERIFIER_VERSION = "0.0.32"


def sha(data):
    return hashlib.sha256(data).hexdigest()


def canonical_json(value):
    return (
        json.dumps(value, sort_keys=True, ensure_ascii=True, separators=(",", ":")) + "\n"
    ).encode()


def get(url, n):
    if not url.startswith(("https://files.pythonhosted.org/", "https://pypi.org/")):
        raise ValueError("Nonofficial URL")
    with urllib.request.urlopen(url, timeout=60) as response:
        if not response.url.startswith(("https://files.pythonhosted.org/", "https://pypi.org/")):
            raise ValueError("Nonofficial redirect")
        data = response.read(n + 1)
    if len(data) > n:
        raise ValueError("Response limit exceeded")
    return data


def notices_text(notices):
    chunks = [
        "PDFium 8216 and pypdfium2 5.16.1 bundled component notices\n",
        "Upstream PDFium: https://pdfium.googlesource.com/pdfium/\n",
        "Binary builder: https://github.com/bblanchon/pdfium-binaries\n",
        "Packager: https://github.com/pypdfium2-team/pypdfium2\n",
        "Complete original notice texts; filename, encoding and SHA-256 preserve provenance.\n",
    ]
    for name, raw in sorted(notices.items()):
        try:
            text = raw.decode("utf-8")
            encoding = "utf-8"
        except UnicodeDecodeError:
            text = raw.decode("iso-8859-1")
            encoding = "iso-8859-1"
        chunks.extend([f"\n=== {name} ({encoding}, SHA-256 {sha(raw)}) ===\n", text, "\n"])
    return "".join(chunks).encode("utf-8")


def extract(data, row):
    files = {}
    library = row["library"]
    notices = 0
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        raw = archive.read("pypdfium2_raw/" + library)
        if len(raw) != row["library_size"] or sha(raw) != row["library_sha256"]:
            raise ValueError("Extracted library mismatch")
        version = json.loads(archive.read("pypdfium2_raw/version.json"))
        if version != row["version"] or version["flags"] or version["build"] != 8216:
            raise ValueError("Wrong pinned PDFium build or flags")
        files[library] = raw
        for item in archive.infolist():
            if "/licenses/" not in item.filename or item.is_dir():
                continue
            if item.file_size > 200_000 or notices + item.file_size > 2_000_000:
                raise ValueError("License size exceeded")
            suffix = item.filename.split("/licenses/", 1)[1]
            if any(not x or x in (".", "..") or "\\" in x or ":" in x for x in suffix.split("/")):
                raise ValueError("Invalid notice path")
            name = "notices/" + suffix
            if name in files:
                raise ValueError("Duplicate notice path")
            files[name] = archive.read(item)
            notices += item.file_size
    if notices != row["license_bytes"] or len(files) != row["license_files"] + 1:
        raise ValueError("Incomplete license notices")
    return files


def provenance_subjects(provenance, row):
    subjects = []
    for bundle in provenance["attestation_bundles"]:
        publisher = bundle["publisher"]
        for attestation in bundle["attestations"]:
            statement = json.loads(base64.b64decode(attestation["envelope"]["statement"]))
            if not any(
                s.get("digest", {}).get("sha256") == row["wheel_sha256"]
                and s.get("name") == row["wheel"]
                for s in statement["subject"]
            ):
                raise ValueError("Provenance subject mismatch")
            subjects.append(
                [
                    publisher.get("repository"),
                    publisher.get("workflow"),
                    statement.get("predicateType"),
                ]
            )
    if subjects != row["published_provenance_matches_subject"] or not subjects:
        raise ValueError("Unexpected publisher or workflow")
    return subjects


def attest(verifier, wheel, provenance):
    version = subprocess.check_output([verifier, "--version"], text=True, timeout=30)
    if VERIFIER_VERSION not in version.split():
        raise ValueError("Unpinned pypi-attestations verifier")
    proof = subprocess.run(
        [
            verifier,
            "verify",
            "pypi",
            "--repository",
            PUBLISHER,
            "--provenance-file",
            str(provenance),
            str(wheel),
        ],
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        check=True,
        timeout=120,
    ).stdout
    if f"OK: {wheel.name}" not in proof:
        raise ValueError("No affirmative attestation verification")
    print(proof.strip())


def stage(target, out, wheel=None, provenance_file=None, verifier=None):
    if not verifier:
        raise ValueError("Independent pinned Sigstore verifier required")
    row = LOCK["targets"][target]
    data = pathlib.Path(wheel).read_bytes() if wheel else get(row["wheel_url"], row["wheel_size"])
    if len(data) != row["wheel_size"] or sha(data) != row["wheel_sha256"]:
        raise ValueError("Wheel digest mismatch; nothing staged")
    raw_prov = (
        pathlib.Path(provenance_file).read_bytes()
        if provenance_file
        else get(
            f"https://pypi.org/integrity/{LOCK['wheel_package']}/{LOCK['wheel_version']}/{row['wheel']}/provenance",
            2_000_000,
        )
    )
    if len(raw_prov) > 2_000_000:
        raise ValueError("Provenance too large")
    provenance = json.loads(raw_prov)
    subjects = provenance_subjects(provenance, row)
    proof = canonical_json(provenance)
    if sha(proof) != row["provenance_sha256"]:
        raise ValueError("Provenance differs from reviewed lock")
    out = pathlib.Path(out)
    if out.exists():
        raise ValueError("Destination must be new; no overwrite")
    with tempfile.TemporaryDirectory(prefix="evalvium-pdfium-attest-") as directory:
        actual = pathlib.Path(directory) / row["wheel"]
        actual.write_bytes(data)
        prov = actual.with_suffix(".provenance.json")
        prov.write_bytes(proof)
        attest(verifier, actual, prov)
    files = extract(data, row)
    notices = {n: b for n, b in files.items() if n.startswith("notices/")}
    combined = notices_text(notices)
    if {n: sha(b) for n, b in notices.items()} != row["notice_sha256"] or sha(combined) != row[
        "notices_utf8_sha256"
    ]:
        raise ValueError("Unreviewed license notice")
    files["notices-combined.txt"] = combined
    files["published-provenance.json"] = proof
    files["build-info.json"] = canonical_json(
        {
            "target": target,
            "version": row["version"],
            "wheel": row["wheel"],
            "wheel_sha256": row["wheel_sha256"],
            "library_sha256": row["library_sha256"],
            "published_provenance_subjects": subjects,
            "cryptographic_attestation_verified": True,
            "verifier": VERIFIER_VERSION,
            "notices_utf8_sha256": row["notices_utf8_sha256"],
        }
    )
    out.mkdir(parents=True)
    for name, value in files.items():
        p = out / name
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_bytes(value)
    print(
        target,
        "PDFium qualified:",
        row["library_size"],
        "native bytes;",
        row["license_bytes"],
        "raw notice bytes; Sigstore signature verified",
    )


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("target", choices=LOCK["targets"])
    cli.add_argument("destination")
    cli.add_argument("--wheel", help="Exact cached official wheel")
    cli.add_argument("--provenance-file", help="Exact reviewed PEP 740 JSON")
    cli.add_argument("--verifier", required=True, help="Pinned pypi-attestations executable")
    a = cli.parse_args()
    stage(a.target, a.destination, a.wheel, a.provenance_file, a.verifier)
