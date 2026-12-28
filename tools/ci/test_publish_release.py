"""Simulate the GitHub asset lifecycle; never reach external services."""

import copy
import hashlib
import os
import subprocess as sp
import tempfile
import unittest
from pathlib import Path
from unittest import mock
import publish_release as pub


class PublisherTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.base = Path(tmp.name)
        self.dist = self.base / "dist"
        self.dist.mkdir()
        self.tag = "v3.0.0"
        self.commit = "1" * 40
        self.notes = self.base / "notes"
        self.notes.write_text("fixture")
        self.record = None
        self.payload = {}
        self.events = []
        self.data = {}
        for n in pub.expected_names():
            self.data[n] = n.encode()
            (self.dist / n).write_bytes(self.data[n])
        for patch in (
            mock.patch.dict(
                os.environ,
                {
                    "GITHUB_REF": "refs/heads/main",
                    "GITHUB_EVENT_NAME": "push",
                    "GITHUB_SHA": self.commit,
                    "GITHUB_REPOSITORY": "owner/demo",
                },
            ),
            mock.patch.object(pub, "recipe", return_value={"version": "3.0.0"}),
            mock.patch.object(pub, "out", side_effect=self.cli),
            mock.patch.object(pub, "github", side_effect=self.api),
            mock.patch.object(pub.sp, "run", side_effect=self.download),
        ):
            patch.start()
            self.addCleanup(patch.stop)

    def cli(self, *args):
        if args[:2] == ("git", "rev-parse"):
            return self.commit
        if args[:2] == ("gh", "api"):
            return "66" if self.record else ""
        self.assertEqual(args[:2], ("gh", "release"))
        action = args[2]
        self.events.append(action)
        if action == "create":
            self.assertIn("--draft", args)
            self.record = {
                "draft": True,
                "prerelease": False,
                "target_commitish": self.commit,
                "assets": [],
                "id": 66,
                "tag_name": self.tag,
                "html_url": "https://example.invalid/demo",
            }
        elif action == "upload":
            path = Path(args[4])
            n = path.name
            data = path.read_bytes()
            self.assertTrue(self.record["draft"])
            self.assertNotIn(n, [a["name"] for a in self.record["assets"]])
            ident = len(self.payload) + 1
            self.payload[ident] = data
            self.record["assets"].append(
                {
                    "name": n,
                    "id": ident,
                    "size": len(data),
                    "state": "uploaded",
                    "digest": "sha256:" + hashlib.sha256(data).hexdigest(),
                }
            )
        elif action == "edit":
            self.assertTrue(self.record["draft"])
            self.assertIn("--draft=false", args)
            self.assertEqual(set(a["name"] for a in self.record["assets"]), set(self.data))
            self.record["draft"] = False
        else:
            self.fail(args)
        return ""

    def api(self, path):
        if path.startswith("git/matching-refs/"):
            return []
        if path.startswith("commits/"):
            return {"sha": self.commit}
        self.assertEqual(path, "releases/66")
        return copy.deepcopy(self.record)

    def download(self, args, *, stdout, check, timeout):
        self.assertEqual(args[:2], ["gh", "api"])
        self.assertIn("Accept: application/octet-stream", args)
        i = int(args[-1].split("/")[-1])
        self.events.append("download")
        stdout.write(self.payload[i])

    def test_create_complete_draft_then_publish_and_repeat(self):
        pub.publish(self.dist, self.notes)
        self.assertEqual(self.events, ["create"] + ["upload"] * 6 + ["download"] * 6 + ["edit"])
        self.events.clear()
        pub.publish(self.dist, self.notes)
        self.assertEqual(self.events, ["download"] * 6)

    def test_new_draft_becomes_visible_after_two_empty_reads(self):
        with mock.patch.object(
            pub, "by_tag", wraps=pub.by_tag, side_effect=[None, None, None, mock.DEFAULT]
        ) as reads, mock.patch.object(pub.time, "sleep") as sleep:
            pub.publish(self.dist, self.notes)
        self.assertEqual(reads.call_count, 4)  # исходное чтение и три после создания
        self.assertEqual(sleep.call_args_list, [mock.call(1), mock.call(2)])
        self.assertEqual(self.events, ["create"] + ["upload"] * 6 + ["download"] * 6 + ["edit"])

    def test_created_draft_visibility_timeout_does_not_modify_or_recreate(self):
        with mock.patch.object(pub, "by_tag", return_value=None) as reads, mock.patch.object(
            pub.time, "sleep"
        ) as sleep, self.assertRaisesRegex(ValueError, "черновик пока не виден"):
            pub.publish(self.dist, self.notes)
        self.assertEqual(reads.call_count, 6)
        self.assertEqual(sleep.call_args_list, [mock.call(n) for n in (1, 2, 4, 8)])
        self.assertEqual(self.events, ["create"])
        self.assertTrue(self.record["draft"])

    def test_postcreate_conflict_never_retried_or_modified(self):
        for changed in (
            {"target_commitish": "2" * 40},
            {"draft": False},
            {"prerelease": True},
            {"tag_name": "v9.9.9"},
        ):
            with self.subTest(changed=changed):
                self.events.clear()
                record = {
                    "tag_name": self.tag,
                    "target_commitish": self.commit,
                    "draft": True,
                    "prerelease": False,
                    **changed,
                }
                with mock.patch.object(
                    pub, "by_tag", side_effect=[None, record]
                ), mock.patch.object(pub.time, "sleep") as sleep, self.assertRaisesRegex(
                    ValueError, "другой сборке"
                ):
                    pub.publish(self.dist, self.notes)
                sleep.assert_not_called()
                self.assertEqual(self.events, ["create"])

    def test_postcreate_api_error_propagates_without_retry(self):
        fault = sp.CalledProcessError(1, "gh api", stderr="HTTP 403")
        with mock.patch.object(pub, "by_tag", side_effect=[None, fault]), mock.patch.object(
            pub.time, "sleep"
        ) as sleep, self.assertRaises(sp.CalledProcessError) as caught:
            pub.publish(self.dist, self.notes)
        self.assertIs(caught.exception, fault)
        sleep.assert_not_called()
        self.assertEqual(self.events, ["create"])

    def test_resume_exact_partial_draft(self):
        self.cli("gh", "release", "create", self.tag, "--draft")
        name = next(iter(self.data))
        self.cli("gh", "release", "upload", self.tag, str(self.dist / name))
        self.events.clear()
        pub.publish(self.dist, self.notes)
        self.assertEqual(self.events.count("upload"), 5)
        self.assertEqual(self.events.count("edit"), 1)

    def test_foreign_draft_not_modified(self):
        self.cli("gh", "release", "create", self.tag, "--draft")
        self.record["target_commitish"] = "2" * 40
        self.events.clear()
        with self.assertRaises(ValueError):
            pub.publish(self.dist, self.notes)
        self.assertFalse(self.events)

    def test_foreign_tag_not_modified(self):
        def api(path):
            if path.startswith("git/"):
                return [{"ref": "refs/tags/" + self.tag}]
            return {"sha": "2" * 40}

        with mock.patch.object(pub, "github", side_effect=api), self.assertRaises(ValueError):
            pub.publish(self.dist, self.notes)
        self.assertFalse(self.events)

    def test_existing_naked_tag_even_if_same_commit_cannot_start_draft(self):
        def api(path):
            if path.startswith("git/"):
                return [{"ref": "refs/tags/" + self.tag}]
            return {"sha": self.commit}

        with mock.patch.object(pub, "github", side_effect=api), self.assertRaisesRegex(
            ValueError, "Тег уже существует"
        ):
            pub.publish(self.dist, self.notes)
        self.assertFalse(self.events)

    def test_complete_live_release_of_different_commit_is_not_replaced_or_reported_as_ours(self):
        pub.publish(self.dist, self.notes)
        self.events.clear()
        record = copy.deepcopy(self.record)

        def api(path):
            if path.startswith("commits/"):
                return {"sha": "2" * 40}
            return self.api(path)

        with mock.patch.object(pub, "github", side_effect=api), self.assertRaisesRegex(
            ValueError, "другой коммит"
        ):
            pub.publish(self.dist, self.notes)
        self.assertFalse(self.events)
        self.assertEqual(self.record, record)

    def test_draft_digest_cannot_be_replaced(self):
        self.cli("gh", "release", "create", self.tag, "--draft")
        name = next(iter(self.data))
        self.cli("gh", "release", "upload", self.tag, str(self.dist / name))
        self.record["assets"][0]["digest"] = "sha256:" + "0" * 64
        self.events.clear()
        with self.assertRaises(ValueError):
            pub.publish(self.dist, self.notes)
        self.assertFalse(self.events)

    def test_changed_bytes_behind_digest_not_published(self):
        def corrupt(args, *, stdout, check, timeout):
            stdout.write(b"bad")

        with mock.patch.object(pub.sp, "run", side_effect=corrupt), self.assertRaisesRegex(
            ValueError, "Скачанный файл"
        ):
            pub.publish(self.dist, self.notes)
        self.assertTrue(self.record["draft"])
        self.assertNotIn("edit", self.events)

    def test_lookup_failure_not_treated_as_missing(self):
        with mock.patch.object(
            pub, "by_tag", side_effect=sp.CalledProcessError(1, "gh")
        ), self.assertRaises(sp.CalledProcessError):
            pub.publish(self.dist, self.notes)
        self.assertFalse(self.events)

    def test_already_live_but_incomplete_not_replaced(self):
        self.cli("gh", "release", "create", self.tag, "--draft")
        self.record["draft"] = False
        self.events.clear()
        with self.assertRaisesRegex(ValueError, "неполон"):
            pub.publish(self.dist, self.notes)
        self.assertFalse(self.events)

    def test_exact_windows_release_refuses_extras_or_missing_installer(self):
        self.assertEqual(len(pub.local_files(self.dist)), 6)
        for extra in ("Evalvium-Full.dmg", "Evalvium.AppImage", "Evalvium.exe.sig"):
            path = self.dist / extra
            path.write_bytes(b"unexpected")
            with self.assertRaisesRegex(ValueError, "состав|комплект"):
                pub.local_files(self.dist)
            path.unlink()
        (self.dist / "Evalvium-Journal-Setup.exe").unlink()
        with self.assertRaises(ValueError):
            pub.publish(self.dist, self.notes)
        self.assertFalse(self.events)

    def test_pr_or_feature_branch_cannot_publish(self):
        for env in ({"GITHUB_EVENT_NAME": "pull_request"}, {"GITHUB_REF": "refs/heads/test"}):
            with mock.patch.dict(os.environ, env), self.assertRaises(ValueError):
                pub.publish(self.dist, self.notes)
        self.assertFalse(self.events)
