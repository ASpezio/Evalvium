"""Contract tests: tiny synthetic packages, no network/credentials or native code."""

import contextlib
import copy
import hashlib
import io
import json
import os
import stat
import subprocess as sp
import tempfile
import unittest
import warnings
import zipfile
from pathlib import Path
from unittest import mock

import release_artifacts as ra


class ReleaseContract(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.tmp = Path(tmp.name)
        env = {
            "GITHUB_REPOSITORY": "owner/demo",
            "GITHUB_REPOSITORY_ID": "101",
            "GITHUB_SHA": "1" * 40,
            "GITHUB_EVENT_NAME": "push",
            "GITHUB_REF": "refs/heads/main",
            "GITHUB_OUTPUT": str(self.tmp / "outputs"),
            "GITHUB_RUN_ID": "20",
            "GITHUB_RUN_ATTEMPT": "3",
            "ImageVersion": "20261227.1",
            "ImageOS": "win25",
            "RUNNER_ARCH": "X64",
            "RUNNER_TEMP": str(self.tmp),
            "RUSTFLAGS": "-D warnings",
            "CARGO_INCREMENTAL": "0",
            # Real release configuration must not leak into synthetic fixtures.
            "EVALVIUM_NATIVE_IMAGES": "{}",
            "EVALVIUM_BUILD_EPOCH": "1",
            "FORCE_NATIVE": "",
        }
        patch = mock.patch.dict(os.environ, env)
        patch.start()
        self.addCleanup(patch.stop)
        self.r = ra.recipe(ra.WINDOWS)
        self.proved = set()
        self.run = {"id": 10, "run_attempt": 2, "head_sha": "2" * 40}
        self.files = {}
        self.artifacts = {}
        self.count = 0

    def bundle(
        self,
        r=None,
        *,
        run=10,
        attempt=2,
        commit="3" * 40,
        event="pull_request",
        mutate=None,
        extra=None,
    ):
        r = copy.deepcopy(r or self.r)
        bodies = {n: (n + "-bin").encode() for n in ra.names(r["platform"])}
        m = {
            "recipe": r,
            "files": {
                n: {"size": len(b), "sha256": hashlib.sha256(b).hexdigest()}
                for n, b in bodies.items()
            },
            "commit": commit,
            "event": event,
            "run_id": run,
            "run_attempt": attempt,
            "repository_id": 101,
            "observed": {
                "image_version": "20261227.1",
                "image_os": "synthetic",
                "rust": ra.RUST,
                "node": ra.NODE,
                "runner_arch": "fixture",
                "xcode": "Xcode fixture",
                "sdk": "1",
                "clang": "fixture",
                "cc": "fixture",
                "webkitgtk": "fixture",
                "pkg_config": "fixture",
            },
        }
        m["build_id"] = ra.build_id(r, m["observed"])
        if mutate:
            mutate(m, bodies)
        self.count += 1
        path = self.tmp / f"{self.count}.zip"
        with zipfile.ZipFile(path, "w") as z:
            for n, b in bodies.items():
                z.writestr(n, b)
            z.writestr("manifest.json", json.dumps(m))
            if extra:
                extra(z)
        a = {
            "name": ra.artifact_label(r["tree"], r["platform"], attempt),
            "id": self.count,
            "size_in_bytes": path.stat().st_size,
            "digest": "sha256:" + ra.sha(path),
            "expired": False,
        }
        self.files[a["id"]] = path.read_bytes()
        self.artifacts.setdefault(run, []).append(a)
        return path, a

    def check(self, path, **kwargs):
        return ra.checked_archive(
            path, self.tmp / f"dest-{path.name}", self.r, 10, 2, 101, **kwargs
        )

    def test_checkout_line_endings_do_not_change_lock_recipe_but_binary_digests_stay_exact(self):
        lock = self.tmp / "Cargo.lock"
        lock.write_bytes(b'[[package]]\nname = "demo"\n')
        recipe, original = ra.lock_sha256(lock), ra.sha(lock)
        lock.write_bytes(b'[[package]]\r\nname = "demo"\r\n')
        self.assertEqual(recipe, ra.lock_sha256(lock))
        self.assertNotEqual(original, ra.sha(lock))
        lock.write_bytes(b'[[package]]\r\nname = "other"\r\n')
        self.assertNotEqual(recipe, ra.lock_sha256(lock))

    def test_exact_delivery_names_and_editions(self):
        allfiles = {n for p in ra.PLATFORMS for n in ra.names(p)}
        self.assertEqual(
            allfiles,
            {
                "Evalvium.exe",
                "Evalvium-Setup.exe",
                "Evalvium-Checking.exe",
                "Evalvium-Checking-Setup.exe",
                "Evalvium-Journal.exe",
                "Evalvium-Journal-Setup.exe",
            },
        )
        for retired in ("linux-x86_64", "macos-aarch64", "macos-x86_64"):
            with self.assertRaises(ValueError):
                ra.names(retired)

    def test_archive_roundtrip(self):
        path, _ = self.bundle()
        m = self.check(path)
        self.assertEqual(len(m["files"]), 6)
        for n, r in m["files"].items():
            self.assertEqual(r["sha256"], ra.sha(self.tmp / f"dest-{path.name}" / n))

    def test_recipe_mismatches_rejected(self):
        for key in (
            "tree",
            "version",
            "platform",
            "runner",
            "editions",
            "flags",
            "rust",
            "node",
            "lock_sha256",
            "pdfium_lock_sha256",
            "build_policy_epoch",
        ):
            with self.subTest(key=key):
                path, _ = self.bundle(mutate=lambda m, b: m["recipe"].update({key: "changed"}))
                with self.assertRaises(ValueError):
                    self.check(path)

    def test_repository_run_attempt_commit(self):
        for key, value in [
            ("repository_id", 10),
            ("run_id", 90),
            ("run_attempt", 9),
            ("commit", "11"),
        ]:
            path, _ = self.bundle(mutate=lambda m, b: m.update({key: value}))
            with self.subTest(key=key), self.assertRaises(ValueError):
                self.check(path)
        path, _ = self.bundle()
        with self.assertRaises(ValueError):
            self.check(path, commit="4" * 40)

    def test_content_mismatch_rejected(self):
        def changed(m, b):
            n = next(iter(b))
            b[n] = b[n][:-1] + b"x"

        p, _ = self.bundle(mutate=changed)
        with self.assertRaisesRegex(ValueError, "сумма"):
            self.check(p)

    def test_missing_extra_duplicate_entries(self):
        p, _ = self.bundle(mutate=lambda m, b: b.pop(next(iter(b))))
        with self.assertRaisesRegex(ValueError, "Состав ZIP"):
            self.check(p)
        with warnings.catch_warnings():
            warnings.simplefilter("ignore")
            p, _ = self.bundle(extra=lambda z: z.writestr("manifest.json", "{}"))
        with self.assertRaisesRegex(ValueError, "Состав ZIP"):
            self.check(p)
        p, _ = self.bundle(extra=lambda z: z.writestr("notes.txt", "unexpected"))
        with self.assertRaisesRegex(ValueError, "Состав ZIP"):
            self.check(p)

    def test_required_metadata_and_limits(self):
        for mutation in [
            lambda m, b: m["observed"].update(image_version=""),
            lambda m, b: m["files"].pop(next(iter(b))),
            lambda m, b: m["files"][next(iter(b))].update(size=999),
            lambda m, b: m["files"][next(iter(b))].update(sha256="x"),
        ]:
            p, _ = self.bundle(mutate=mutation)
            with self.assertRaises(ValueError):
                self.check(p)
        p, _ = self.bundle()
        with mock.patch.object(ra, "MAX_PACKAGE", 20), self.assertRaises(ValueError):
            self.check(p)

    def test_native_stage_and_shared_bytes(self):
        r = self.r
        src = self.tmp / "native"
        src.mkdir()
        dst = self.tmp / "staged"
        for n in ra.names(r["platform"]):
            (src / n).write_bytes((n + "-fixture").encode())

        def tool(*args):
            if args[0] == "rustc":
                return f"host: x86_64-pc-windows-msvc\nrelease: {ra.RUST}"
            if args[0] == "node":
                return "v" + ra.NODE
            return os.environ["GITHUB_SHA"]

        with mock.patch.object(ra, "recipe", return_value=r), mock.patch.object(
            ra, "native_source", return_value=src
        ), mock.patch.object(ra, "out", side_effect=tool):
            ra.stage(r["platform"], dst)
        m = json.loads((dst / "manifest.json").read_text())
        self.assertEqual(m["run_id"], 20)
        self.assertEqual(m["recipe"], r)
        for n in ra.names(r["platform"]):
            self.assertEqual(ra.sha(dst / n), ra.sha(src / n))
            self.assertEqual((src / n).stat().st_ino, (dst / n).stat().st_ino)

    def test_wrong_compiler_host_rejected(self):
        def wrong(*args):
            if args[0] == "rustc":
                return f"host: x86_64-unknown-linux-gnu\nrelease: {ra.RUST}"
            return "v" + ra.NODE

        with mock.patch.object(ra, "recipe", return_value=self.r), mock.patch.object(
            ra, "out", side_effect=wrong
        ), self.assertRaisesRegex(ValueError, "компилятор"):
            ra.stage(ra.WINDOWS, self.tmp / "unused")

    def test_current_epoch_in_recipe(self):
        with mock.patch.dict(os.environ, {"EVALVIUM_BUILD_EPOCH": "changed"}):
            self.assertNotEqual(self.r, ra.recipe(ra.WINDOWS))

    def test_sdk_pin_and_observed_id(self):
        p, _ = self.bundle(mutate=lambda m, b: m["observed"].update(cc="other"))
        with self.assertRaisesRegex(ValueError, "SDK"):
            self.check(p)
        with mock.patch.dict(
            os.environ,
            {"EVALVIUM_NATIVE_IMAGES": '{"windows-x86_64":{"image_version":"different"}}'},
        ):
            r = ra.recipe(ra.WINDOWS)
            p, _ = self.bundle(r)
            with self.assertRaisesRegex(ValueError, "политик"):
                ra.checked_archive(p, self.tmp / "pinned", r, 10, 2, 101)

    def test_source_filters(self):
        pr = {
            "merged_at": "t",
            "merge_commit_sha": "1" * 40,
            "base": {"repo": {"id": 101}, "ref": "main"},
            "head": {"repo": {"id": 101}},
            "author_association": "OWNER",
        }
        self.assertTrue(ra.trusted_pr(pr, "1" * 40, 101))
        for sub in [
            {"author_association": "MEMBER"},
            {"merged_at": None},
            {"head": {"repo": None}},
            {"head": {"repo": {"id": 2}}},
            {"base": {"repo": {"id": 101}, "ref": "other"}},
            {"merge_commit_sha": "2" * 40},
        ]:
            self.assertFalse(ra.trusted_pr({**pr, **sub}, "1" * 40, 101))
        r = {
            **self.run,
            "path": ra.WORKFLOW,
            "event": "pull_request",
            "conclusion": "success",
            "status": "completed",
            "repository": {"id": 101},
            "head_repository": {"id": 101},
        }
        self.assertTrue(ra.trusted_run(r, "2" * 40, 101))
        for sub in [
            {"path": "other"},
            {"event": "workflow_run"},
            {"head_sha": "1" * 40},
            {"conclusion": "failure"},
            {"status": "in_progress"},
            {"head_repository": None},
        ]:
            self.assertFalse(ra.trusted_run({**r, **sub}, "2" * 40, 101))

    def attestation_fixture(self):
        head = {"repo": {"id": 101}, "sha": self.run["head_sha"]}
        base = {"repo": {"id": 101}, "ref": "main"}
        pr = dict(
            number=17,
            merged_at="now",
            merge_commit_sha=os.environ["GITHUB_SHA"],
            base=base,
            head=head,
            author_association="OWNER",
        )
        run = dict(
            **self.run,
            path=ra.WORKFLOW,
            event="pull_request",
            conclusion=None,
            status="in_progress",
            repository={"id": 101},
            head_repository={"id": 101},
            pull_requests=[dict(number=pr["number"], head=head, base=base)],
        )
        jobs = [
            dict(name="windows-packages", status="completed", conclusion="success"),
            dict(name="attest-windows-candidate", status="queued", conclusion=None),
        ]
        return pr, run, jobs

    def run_attestation_wait(self, *, update=None, make_success=False, bound=11, wait=True):
        pr, run, jobs = self.attestation_fixture()
        if update:
            update(pr, run, jobs)
        clock = [0]
        sleeps = []
        calls = []

        def delay(seconds):
            self.assertGreater(seconds, 0)
            clock[0] += seconds
            sleeps.append(seconds)

        def fetch(path, *, timeout):
            self.assertGreater(timeout, 0)
            self.assertLessEqual(timeout, 10)
            calls.append(path)
            if path.startswith("commits/"):
                return [pr]
            if path.startswith("actions/workflows/"):
                if make_success and sleeps:
                    return {
                        "workflow_runs": [{**run, "status": "completed", "conclusion": "success"}]
                    }
                return {"workflow_runs": [run]}
            if path.startswith("actions/runs/"):
                return {"jobs": jobs}
            self.fail(path)

        with mock.patch.object(
            ra.time, "monotonic", side_effect=lambda: clock[0]
        ), mock.patch.object(ra.time, "sleep", side_effect=delay), mock.patch.object(
            ra, "github", side_effect=fetch
        ):
            result = ra.source_run(wait_seconds=bound if wait else 0)
        return result, sleeps, calls

    def test_owner_pr_completed_native_but_pending_attestation_is_waited_for(self):
        result, sleeps, _ = self.run_attestation_wait(make_success=True)
        self.assertEqual(sleeps, [5])
        self.assertEqual(result["conclusion"], "success")

    def test_no_wait_on_current_required_native_queue(self):
        result, sleeps, _ = self.run_attestation_wait(
            update=lambda p, r, j: j[0].update(status="queued", conclusion=None)
        )
        self.assertIsNone(result)
        self.assertFalse(sleeps)

    def test_no_wait_on_unrelated_or_failed_provenance(self):
        cases = [
            lambda p, r, j: p.update(author_association="MEMBER"),
            lambda p, r, j: r["pull_requests"][0].update(number=19),
            lambda p, r, j: r.update(head_repository={"id": 77}),
            lambda p, r, j: r.update(path=".github/workflows/other.yml"),
            lambda p, r, j: r.update(pull_requests=[]),
            lambda p, r, j: j[-1].update(status="completed", conclusion="failure"),
            lambda p, r, j: j[-1].update(status="completed", conclusion="skipped"),
        ]
        for change in cases:
            with self.subTest(change=change):
                result, sleeps, _ = self.run_attestation_wait(update=change)
                self.assertIsNone(result)
                self.assertFalse(sleeps)

    def test_attestation_wait_deadline_and_collect_without_wait(self):
        result, sleeps, _ = self.run_attestation_wait(bound=11)
        self.assertIsNone(result)
        self.assertEqual(sleeps, [5, 5, 1])
        result, sleeps, calls = self.run_attestation_wait(wait=False)
        self.assertIsNone(result)
        self.assertFalse(sleeps)
        self.assertFalse(any(path.startswith("actions/runs/") for path in calls))

    def native_job(self):
        names = [
            *ra.NATIVE_GATES,
            "Тесты ядра",
            "Сборка трёх программ из одного коммита",
            "Подпись приложений",
            "Подпись установщиков",
        ]
        return {
            "name": "windows-packages",
            "status": "completed",
            "conclusion": "success",
            "labels": ["windows-2025"],
            "steps": [{"name": name, "conclusion": "success"} for name in names],
        }

    def fixture_api(self, endpoint):
        if endpoint.startswith("actions/runs/"):
            if "/attempts/" in endpoint:
                run = int(endpoint.split("/")[2])
                attempt = int(endpoint.split("/")[4])
                self.assertEqual(
                    endpoint, f"actions/runs/{run}/attempts/{attempt}/jobs?per_page=100"
                )
                self.assertIn(attempt, (1, 2, 3))
                return {"jobs": [self.native_job()]}
            return {"artifacts": self.artifacts[int(endpoint.split("/")[2])]}
        if endpoint.startswith("commits/"):
            return {
                "sha": "3" * 40,
                "commit": {"tree": {"sha": self.r["tree"]}},
                "parents": [{"sha": "2" * 40}],
            }
        self.fail(endpoint)

    def fixture_cli(self, args, *, stdout, check, timeout):
        if args[:2] == ["gh", "api"]:
            i = int(args[2].split("/")[-2])
            stdout.write(self.files[i])
            return
        self.assertEqual(args[:3], ["gh", "attestation", "verify"])
        self.assertEqual(args[args.index("--signer-workflow") + 1], "owner/demo/" + ra.WORKFLOW)
        self.assertEqual(args[args.index("--source-digest") + 1], "3" * 40)
        self.assertIn("--deny-self-hosted-runners", args)
        if Path(args[3]).name not in self.proved:
            raise sp.CalledProcessError(1, args)

    def net(self):
        stack = contextlib.ExitStack()
        stack.enter_context(mock.patch.object(ra, "source_run", return_value=self.run))
        stack.enter_context(mock.patch.object(ra, "github", side_effect=self.fixture_api))
        # Patch only explicit gh subprocess.run; git output is real, so isolate gh from check_output's run().
        original = sp.run
        stack.enter_context(
            mock.patch.object(
                sp,
                "run",
                side_effect=lambda args, *a, **kw: (
                    self.fixture_cli(args, **kw) if args[0] == "gh" else original(args, *a, **kw)
                ),
            )
        )
        return stack

    def test_native_pr_reuse_to_complete_main_collection(self):
        # Final output *must* originate from the current main run. Give the
        # unsigned PR and signed-main fixtures distinguishable bytes.
        _, a = self.bundle(self.r)
        self.proved.add(a["name"] + ".zip")

        def signed(manifest, files):
            for name in files:
                files[name] += b"-signed-main"
                manifest["files"][name] = {
                    "size": len(files[name]),
                    "sha256": hashlib.sha256(files[name]).hexdigest(),
                }

        self.bundle(
            self.r, run=20, attempt=3, commit=os.environ["GITHUB_SHA"], event="push", mutate=signed
        )
        with self.net():
            ra.plan()
            row = self.candidate()
            self.assertEqual(row["reuse"], a["id"])
            ra.restore(row, self.tmp / "apps")
            self.assertEqual(
                sorted(n.name for n in (self.tmp / "apps").iterdir()),
                sorted(n for n in ra.names(ra.WINDOWS) if not n.endswith("-Setup.exe")),
            )
            receipt = json.loads((self.tmp / "evalvium-verified-exe-origin.json").read_text())
            self.assertEqual(receipt["digest"], a["digest"])
            ra.collect(self.tmp / "dist")
        self.assertEqual({n.name for n in (self.tmp / "dist").iterdir()}, set(ra.names(ra.WINDOWS)))
        self.assertTrue(
            all(n.read_bytes().endswith(b"-signed-main") for n in (self.tmp / "dist").iterdir())
        )

    def candidate(self):
        return json.loads(
            next(
                l.split("=", 1)[1]
                for l in (self.tmp / "outputs").read_text().splitlines()
                if l.startswith("candidate=")
            )
        )

    def test_unproven_candidate_is_rebuilt_and_restore_repeat_verifies(self):
        _, a = self.bundle()
        with self.net():
            ra.plan()
            self.assertEqual(self.candidate()["reuse"], 0)
            row = {"platform": ra.WINDOWS, "reuse": a["id"], "run": 10, "attempt": 2}
            with self.assertRaises(sp.CalledProcessError):
                ra.restore(row, self.tmp / "apps")
            self.assertFalse((self.tmp / "apps").exists())

    def test_collect_does_not_fall_back_to_pr_or_wrong_commit(self):
        self.bundle()
        self.artifacts[20] = []
        with self.net(), self.assertRaisesRegex(ValueError, "комплект"):
            ra.collect(self.tmp / "dist")
        self.bundle(run=20, attempt=1, commit="f" * 40, event="push")
        with self.net(), self.assertRaisesRegex(ValueError, "Идентификаторы"):
            ra.collect(self.tmp / "dist")
        self.assertFalse((self.tmp / "dist").exists())

    def test_artifact_requires_its_exact_successful_native_parser_producer(self):
        _, old = self.bundle()
        self.proved.add(old["name"] + ".zip")
        self.bundle(run=20, attempt=3, commit=os.environ["GITHUB_SHA"], event="push")
        original = self.native_job()
        missing_parser = copy.deepcopy(original)
        missing_parser["steps"] = [
            s for s in missing_parser["steps"] if s["name"] != "Изолированный парсер Windows"
        ]
        skipped_parser = copy.deepcopy(original)
        next(s for s in skipped_parser["steps"] if s["name"] == "Изолированный парсер Windows")[
            "conclusion"
        ] = "skipped"
        linux_label = {**original, "labels": ["ubuntu-24.04"]}
        false_summary = {**original, "status": "queued"}
        for unqualified in (missing_parser, skipped_parser, linux_label, false_summary):
            with self.subTest(unqualified=unqualified):
                with self.net(), mock.patch.object(self, "native_job", return_value=unqualified):
                    old_out = self.tmp / ("old-" + str(id(unqualified)))
                    with self.assertRaisesRegex(ValueError, "нативная|Нативная"):
                        ra.read_bundle(old, old_out, self.r, self.run, 2, reuse=True)
                    with self.assertRaisesRegex(ValueError, "нативная|Нативная"):
                        ra.collect(self.tmp / "dist")
                    self.assertFalse((self.tmp / "dist").exists())

    def test_changed_github_digest_fails_closed(self):
        _, a = self.bundle()
        a["digest"] = "sha256:" + "1" * 64
        self.proved.add(a["name"] + ".zip")
        with self.net(), self.assertRaisesRegex(ValueError, "Digest"):
            ra.read_bundle(a, self.tmp / "out", self.r, self.run, 2, reuse=True)

    def test_job_retry_uses_last_valid_attempt_not_future_or_expired(self):
        for attempt in (1, 2, 3, 4):
            _, a = self.bundle(attempt=attempt)
            if attempt == 3:
                a["expired"] = True
        with self.net():
            self.assertEqual([n for n, _ in ra.entries(10, ra.WINDOWS, self.r["tree"], 3)], [2, 1])

    def test_pr_and_forced_run_never_query_previous_outputs(self):
        for patch in [
            {"GITHUB_EVENT_NAME": "pull_request"},
            {"FORCE_NATIVE": "true"},
            {"GITHUB_REF": "refs/heads/other"},
        ]:
            with mock.patch.dict(os.environ, patch), mock.patch.object(ra, "source_run") as api:
                ra.plan()
                api.assert_not_called()
        for line in (self.tmp / "outputs").read_text().splitlines():
            if line.startswith("candidate="):
                self.assertEqual(json.loads(line.split("=", 1)[1])["reuse"], 0)

    def test_plan_cli_real(self):
        env = {**os.environ, "GITHUB_EVENT_NAME": "pull_request"}
        cp = sp.run(
            [__import__("sys").executable, str(ra.ROOT / "tools/ci/release_artifacts.py"), "plan"],
            env=env,
            text=True,
            capture_output=True,
            check=True,
        )
        self.assertEqual(json.loads(cp.stdout.strip().splitlines()[-1])["platform"], ra.WINDOWS)
