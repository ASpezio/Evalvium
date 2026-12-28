"""Offline release-contract fixtures; real wheel verification runs in native-pdfium."""

import hashlib
import json
import pathlib
import tempfile
import unittest
from unittest.mock import patch
import pdfium_package as p
from stage_native_pdf import canonical_json, sha


class PackagedPdfiumTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = pathlib.Path(self.temp.name)
        self.runtime = self.root / "qualified"
        (self.runtime / "notices").mkdir(parents=True)
        self.lib = b"\x7fELF synthetic exact fixture"
        self.notice = b"Copyright fixture"
        self.combined = b"PDFium 8216 fixture complete notices"
        self.proof = b"{}\n"
        self.subject = [["pypdfium2-team/pypdfium2", "main.yaml", "fixture"]]
        self.row = dict(
            library="libpdfium.so",
            library_size=len(self.lib),
            library_sha256=sha(self.lib),
            notice_sha256={"notices/fixture.txt": sha(self.notice)},
            notices_utf8_sha256=sha(self.combined),
            provenance_sha256=sha(self.proof),
            wheel="synthetic.whl",
            wheel_sha256="1" * 64,
            version={"build": 8216},
        )
        self.info = dict(
            target="linux-x86_64",
            version=self.row["version"],
            wheel=self.row["wheel"],
            wheel_sha256=self.row["wheel_sha256"],
            library_sha256=self.row["library_sha256"],
            published_provenance_subjects=self.subject,
            cryptographic_attestation_verified=True,
            verifier=p.VERIFIER_VERSION,
            notices_utf8_sha256=sha(self.combined),
        )
        self.output = {
            "libpdfium.so": self.lib,
            "notices/fixture.txt": self.notice,
            "notices-combined.txt": self.combined,
            "published-provenance.json": self.proof,
            "build-info.json": canonical_json(self.info),
        }
        for name, value in self.output.items():
            (self.runtime / name).write_bytes(value)
        for obj in (
            patch.object(p, "LOCK", {"targets": {"linux-x86_64": self.row}}),
            patch.object(p, "provenance_subjects", return_value=self.subject),
        ):
            obj.start()
            self.addCleanup(obj.stop)

    def test_exact_headless_runtime(self):
        self.assertEqual(p.metadata("linux-x86_64", self.runtime), self.row)
        self.assertEqual(set(p.TARGETS), {"windows-x86_64", "linux-x86_64"})

    def test_mutated_library_and_any_notice_rejected(self):
        for name in (
            "libpdfium.so",
            "notices/fixture.txt",
            "notices-combined.txt",
            "published-provenance.json",
        ):
            with self.subTest(name=name):
                (self.runtime / name).write_bytes(self.output[name] + b"!")
                with self.assertRaises(ValueError):
                    p.metadata("linux-x86_64", self.runtime)
                (self.runtime / name).write_bytes(self.output[name])

    def test_missing_extra_or_unqualified_metadata_rejected(self):
        b = self.runtime / "build-info.json"
        b.write_bytes(canonical_json({**self.info, "cryptographic_attestation_verified": False}))
        with self.assertRaisesRegex(ValueError, "Sigstore"):
            p.metadata("linux-x86_64", self.runtime)
        b.write_bytes(self.output["build-info.json"])
        (self.runtime / "extra.txt").write_text("extra")
        with self.assertRaisesRegex(ValueError, "file list"):
            p.metadata("linux-x86_64", self.runtime)
        (self.runtime / "extra.txt").unlink()
        (self.runtime / "notices/fixture.txt").unlink()
        with self.assertRaises(ValueError):
            p.metadata("linux-x86_64", self.runtime)

    def test_windows_exe_must_embed_binary_and_complete_notices(self):
        self.info["target"] = "win-x86_64"
        (self.runtime / "build-info.json").write_bytes(canonical_json(self.info))
        exe = self.root / "Evalvium.exe"
        with patch.object(p, "LOCK", {"targets": {"win-x86_64": self.row}}):
            exe.write_bytes(b"MZ" + self.lib)
            with self.assertRaisesRegex(ValueError, "notices"):
                p.verify_windows(self.runtime, exe)
            exe.write_bytes(b"MZ" + self.lib + self.combined)
            p.verify_windows(self.runtime, exe)
            exe.write_bytes(b"MZ" + self.combined)
            with self.assertRaisesRegex(ValueError, "embedded PDFium"):
                p.verify_windows(self.runtime, exe)
