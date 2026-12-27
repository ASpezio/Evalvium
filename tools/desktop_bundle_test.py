"""Static contracts for native bundling; not a substitute for native launch tests."""
import json
import plistlib
import struct
import unittest
from pathlib import Path

SRC = Path(__file__).resolve().parents[1] / "src-tauri"
def config(name):
    return json.loads((SRC / name).read_text())


class DesktopBundles(unittest.TestCase):
    def test_platform_formats_and_resources(self):
        for os, formats in (("macos", {"app", "dmg"}), ("linux", {"deb", "appimage"}), ("windows", {"nsis"})):
            bundle = config(f"tauri.{os}.conf.json")["bundle"]
            self.assertEqual(set(bundle["targets"]), formats)
            for src, name in bundle.get("resources", {}).items():
                self.assertTrue((SRC / src).is_file())
                self.assertIn(name, {"guide-ru.md", "guide-en.md", "ru.lproj/InfoPlist.strings", "en.lproj/InfoPlist.strings"})
        self.assertNotIn("targets", config("tauri.conf.json")["bundle"])
        win = config("tauri.windows.conf.json")["bundle"]["windows"]["nsis"]
        self.assertTrue((SRC / win["installerHooks"]).is_file())

    def test_edition_icons_and_apple_permissions(self):
        for d in (SRC / "icons", SRC / "icons/checking", SRC / "icons/journal"):
            icon = (d / "icon.icns").read_bytes()
            self.assertEqual(icon[:4], b"icns")
            self.assertEqual(struct.unpack(">I", icon[4:8])[0], len(icon))
            pos = 8
            while pos < len(icon):
                size = struct.unpack(">I", icon[pos + 4:pos + 8])[0]
                self.assertGreater(size, 8)
                self.assertLessEqual(pos + size, len(icon))
                self.assertEqual(icon[pos + 8:pos + 16], b"\x89PNG\r\n\x1a\n")
                pos += size
        with (SRC / "Info.plist").open("rb") as f:
            info = plistlib.load(f)
        self.assertEqual(set(info["CFBundleLocalizations"]), {"ru", "en"})
        self.assertIn("NSMicrophoneUsageDescription", info)
        self.assertNotIn("NSCameraUsageDescription", info)
        with (SRC / "Entitlements.plist").open("rb") as f:
            self.assertEqual(plistlib.load(f), {"com.apple.security.device.audio-input": True})


if __name__ == "__main__":
    unittest.main()
