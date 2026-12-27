import json
import tempfile
import unittest
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from generate import S, generate


class ContributorFixture(unittest.TestCase):
    def test_examples_are_reproducible_and_distinct(self):
        sample = Path(__file__).with_name("sample")
        with tempfile.TemporaryDirectory() as temp:
            built = generate(Path(temp))
            inputs = sorted(p.relative_to(sample) for p in sample.rglob("*") if p.is_file())
            self.assertEqual(inputs, sorted(p.relative_to(built) for p in built.rglob("*") if p.is_file()))
            for rel in inputs:
                self.assertEqual((sample / rel).read_bytes(), (built / rel).read_bytes())
            with self.assertRaises(ValueError):
                generate(built)  # never overwrite a person's submissions
        expected = json.loads((sample / "expected.json").read_text(encoding="utf-8"))
        for path in sorted(sample.rglob("*.xlsx")):
            ident = path.parent.name[-2:]
            with ZipFile(path) as book:
                self.assertIsNone(book.testzip())
                sheet = ET.fromstring(book.read("xl/worksheets/sheet1.xml"))
            c = sheet.find(f'.//{{{S}}}c[@r="C2"]')
            self.assertEqual(c.findtext(f"{{{S}}}f"), expected[ident]["formula"])
            self.assertEqual(int(c.findtext(f"{{{S}}}v")), expected["cached_total"])


if __name__ == "__main__":
    unittest.main()
