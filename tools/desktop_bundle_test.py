"""Windows x64 desktop distribution; the Linux devserver is a test host only."""

import json
import struct
import unittest
from pathlib import Path

SRC = Path(__file__).resolve().parents[1] / "src-tauri"


class DesktopBundles(unittest.TestCase):
    def test_platform_formats_and_resources(self):
        self.assertEqual(
            {p.name for p in SRC.glob("tauri.*.conf.json")}, {"tauri.windows.conf.json"}
        )
        self.assertFalse(json.loads((SRC / "tauri.conf.json").read_text())["bundle"]["active"])
        bundle = json.loads((SRC / "tauri.windows.conf.json").read_text())["bundle"]
        self.assertTrue(bundle["active"])
        self.assertEqual(bundle["targets"], ["nsis"])
        self.assertTrue((SRC / bundle["windows"]["nsis"]["installerHooks"]).is_file())

    def test_windows_edition_icons_include_the_desktop_and_high_dpi_sizes(self):
        for d in (SRC / "icons", SRC / "icons/checking", SRC / "icons/journal"):
            icon = (d / "icon.ico").read_bytes()
            reserved, typ, count = struct.unpack_from("<HHH", icon)
            self.assertEqual((reserved, typ), (0, 1))
            self.assertEqual(
                [icon[6 + 16 * i] or 256 for i in range(count)],
                [16, 20, 24, 32, 40, 48, 64, 96, 128, 256],
            )


if __name__ == "__main__":
    unittest.main()
