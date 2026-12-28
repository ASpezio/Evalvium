"""Offline Windows release graph checks, using only Python's standard library."""

import json
import re
import unittest
from release_artifacts import ROOT, NODE, RUST, NATIVE_GATES


class Graph(unittest.TestCase):
    def setUp(self):
        self.text = (ROOT / ".github/workflows/release.yml").read_text(encoding="utf-8")
        doc = self.text.split("\njobs:\n", 1)[1]
        marks = list(re.finditer(r"^  ([a-z][a-z-]+):\s*$", doc, re.M))
        self.jobs = {
            m[1]: doc[m.start() : marks[i + 1].start() if i + 1 < len(marks) else None]
            for i, m in enumerate(marks)
        }

    def test_windows_console_encoding_and_regression(self):
        workflow_env = self.text.split("\njobs:\n", 1)[0]
        self.assertIn("PYTHONUTF8: '1'", workflow_env)
        self.assertIn("PYTHONIOENCODING: utf-8", workflow_env)
        self.assertIn("PYTHONIOENCODING: cp1252:strict", self.jobs["plan"])

    def test_no_posix_product_jobs_or_platform_artifacts(self):
        self.assertNotIn("desktop-packages", self.jobs)
        b = self.jobs["windows-packages"]
        self.assertIn("windows-2025", b)
        self.assertNotIn("matrix.", b)
        for target in (
            "macos-15",
            "macos-aarch64",
            "macos-x86_64",
            "linux-aarch64",
            ".AppImage",
            ".dmg",
            "build-desktop.sh",
        ):
            self.assertNotIn(target, self.text)
        self.assertIn("for target in win-x86_64 linux-x86_64; do", self.jobs["native-pdfium"])

    def test_final_publisher_depends_on_actual_native_and_quality_checks(self):
        final = self.jobs["publish"]
        self.assertIn("refs/heads/main", final)
        self.assertNotIn("always()", final)
        deps = re.search(r"needs: \[(.*?)\]", final).group(1).split(", ")
        self.assertEqual(
            set(deps),
            {
                "plan",
                "native-pdfium",
                "ui",
                "quality",
                "sqlite-volume",
                "subject-runtime",
                "parser-qualification",
                "windows-review",
                "windows-packages",
            },
        )
        self.assertIn("parser-fuzz.yml", self.jobs["parser-qualification"])
        self.assertIn("check-mobile.cjs", self.jobs["ui"])
        self.assertEqual(self.text.count("contents: write"), 1)
        self.assertIn("release_artifacts.py collect dist", final)
        self.assertIn("Test-EditionAssets -WithSetups", final)
        self.assertIn("publish_release.py dist", final)

    def test_failed_preconditions_are_not_skipped(self):
        for key in ("ui", "windows-review", "windows-packages"):
            b = self.jobs[key]
            self.assertIn("!cancelled()", b)
            self.assertIn("needs.native-pdfium.result != 'success'", b)
            self.assertIn("run: exit 1", b)
        self.assertIn("needs.plan.result != 'success'", self.jobs["windows-packages"])
        self.assertIn("needs.plan.outputs.candidate == ''", self.jobs["windows-packages"])

    def test_windows_qualifies_all_editions_on_pr_and_on_main(self):
        b = self.jobs["windows-packages"]
        for token in (
            "verify windows-x86_64",
            "make_setup.ps1 -NoPause -BuildOnly",
            "windows_glass_smoke.ps1",
            "windows_edition_smoke.ps1",
            "editions_archive_smoke.ps1",
            "editions_setup_smoke.ps1",
            "native_parser_gate.py",
            "stage windows-x86_64",
            "-Prebuilt",
            NODE,
            RUST,
        ):
            self.assertIn(token, b)
        for gate in NATIVE_GATES:
            self.assertIn("- name: " + gate, b)
        self.assertLess(b.index("native_parser_gate.py"), b.index("release_artifacts.py stage"))
        self.assertLess(
            b.index("release_artifacts.py stage"), b.index("Upload exact qualified Windows package")
        )
        self.assertIn(
            "selftest-windows", (ROOT / "tools/editions.ps1").read_text(encoding="utf-8-sig")
        )
        self.assertIn(
            "selftest-windows",
            (ROOT / "tools/editions_setup_smoke.ps1").read_text(encoding="utf-8-sig"),
        )

    def test_restored_unsigned_apps_are_reverified_before_signing_or_installer(self):
        b = self.jobs["windows-packages"]
        self.assertLess(b.index("restore dist"), b.index("selftest-windows"))
        self.assertLess(b.index("selftest-windows"), b.index("sign_windows_edition.ps1"))
        self.assertLess(b.index("sign_windows_edition.ps1"), b.index("-Prebuilt"))
        self.assertIn("if: needs.plan.outputs.reuse == '0'", b)
        self.assertIn("if: needs.plan.outputs.reuse != '0'", b)
        self.assertNotIn("restore", self.jobs["publish"])

    def test_attestation_has_no_checkout_and_secret_access_is_main_only(self):
        att = self.jobs["attest-candidates"]
        for x in (
            "author_association == 'OWNER'",
            "head.repo.id == github.event.repository.id",
            "needs: [plan, windows-packages]",
            "subject-digest",
            "actions/attest@",
        ):
            self.assertIn(x, att)
        for x in ("checkout@", "unzip", "secrets."):
            self.assertNotIn(x, att)
        steps = [s for s in self.jobs["windows-packages"].split("\n      - ") if "secrets." in s]
        self.assertEqual(len(steps), 2)
        for s in steps:
            self.assertIn(
                "if: github.event_name != 'pull_request' && github.ref == 'refs/heads/main'", s
            )
            self.assertIn("sign_windows_edition.ps1", s)
        self.assertNotIn("pull_request_target:", self.text)
        self.assertNotIn("secrets.", self.jobs["publish"])

    def test_no_workflow_wide_cancellation_or_shortcutting_checks(self):
        self.assertNotIn("concurrency:", self.text.split("\njobs:", 1)[0])
        self.assertEqual(self.text.count("cancel-in-progress:"), 1)
        self.assertIn("cancel-in-progress: false", self.jobs["publish"])
        self.assertNotIn("concurrency:", self.jobs["windows-packages"])
        self.assertNotIn("continue-on-error:", self.jobs["windows-packages"])

    def test_devcontainer_headless_without_credentials_or_native_desktop(self):
        d = json.loads((ROOT / ".devcontainer/devcontainer.json").read_text())
        df = (ROOT / ".devcontainer/Dockerfile").read_text()
        self.assertEqual(d["build"]["context"], ".")
        self.assertEqual(d["remoteUser"], "evalvium")
        for t in ("runArgs", "privileged", "mounts"):
            self.assertNotIn(t, d)
        for t in (f"node:{NODE}", f"rust:{RUST}", "USER evalvium"):
            self.assertIn(t, df)
        self.assertEqual(len(re.findall("FROM .*?@sha256:[0-9a-f]{64}", df)), 2)
        for t in ("COPY . ", "@tauri-apps/cli", "libwebkit2gtk"):
            self.assertNotIn(t, df)
