"""Автономные отрицательные проверки побайтовой сверки vendor."""
import hashlib
import io
from pathlib import Path
import tarfile
import tempfile
import unittest

from vendor_diff import OMITTED, delta, upstream_files, vendor_files


class VendorDiffTest(unittest.TestCase):
    def archive(self, root, entries):
        path = root / "pkg.crate"
        with tarfile.open(path, "w:gz") as t:
            for name in sorted(OMITTED | set(entries)):
                data = name.encode()
                record = tarfile.TarInfo(f"pkg-1/{name}")
                record.size = len(data)
                t.addfile(record, io.BytesIO(data))
        return path, hashlib.sha256(path.read_bytes()).hexdigest()

    def test_digest_and_exact_omissions(self):
        with tempfile.TemporaryDirectory() as tmp:
            path, sha = self.archive(Path(tmp), ["src/lib.rs", "LICENSE"])
            files = upstream_files(path, "pkg-1", sha)
            self.assertEqual(set(files), {"src/lib.rs", "LICENSE"})
            self.assertEqual(delta(files, files), b"")
            with self.assertRaises(ValueError):
                upstream_files(path, "pkg-1", "f" * 64)
            with self.assertRaises(ValueError):
                upstream_files(path, "another-1", sha)

    def test_new_removed_and_altered_files_change_reviewed_diff(self):
        base = {"a": b"original\n", "copy": b"copy"}
        reviewed = {"a": b"patched\n", "copy": b"copy"}
        expected = delta(base, reviewed)
        for actual in [base, {"a": reviewed["a"]}, reviewed | {"x": b""},
                       reviewed | {"a": b"patched"}, reviewed | {"copy": b"copy\x00"}]:
            with self.subTest(actual=actual):
                self.assertNotEqual(delta(base, actual), expected)

    def test_links_do_not_stand_in_for_reviewed_files(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "LICENSE").write_text("licence")
            try:
                (root / "extra").symlink_to(root / "LICENSE")
            except OSError:
                self.skipTest("Создание символических ссылок недоступно")
            with self.assertRaises(ValueError):
                vendor_files(root)


if __name__ == "__main__":
    unittest.main()
