"""Evalvium 3 packaging contracts; legacy IDs remain for safe upgrades."""

import json
import re
import tomllib
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SRC = ROOT / "src-tauri"
BRAND = {
    "full": ("Evalvium", "Evalvium"),
    "checking": ("Evalvium — Grading", "Evalvium — Проверка"),
    "journal": ("Evalvium — Gradebook", "Evalvium — Журнал"),
}


def load(path):
    return json.loads(path.read_text())


def merge(base, patch):
    if not isinstance(patch, dict):
        return patch
    result = dict(base or {})
    for key, value in patch.items():
        if value is None:
            result.pop(key, None)
        else:
            result[key] = merge(result.get(key), value)
    return result


class BrandContract(unittest.TestCase):
    def test_native_brand_preserves_singleton_identity(self):
        main = load(SRC / "tauri.conf.json")
        self.assertEqual(main["productName"], "Evalvium")
        self.assertEqual(main["identifier"], "com.spezio.proverka")
        with (SRC / "Cargo.toml").open("rb") as f:
            version = tomllib.load(f)["package"]["version"]
        self.assertRegex(version, r"^[0-9]+\.[0-9]+\.[0-9]+$")
        self.assertEqual(main["version"], version)
        self.assertEqual(main["app"]["windows"][0]["title"], "Evalvium")
        windows = merge(main, load(SRC / "tauri.windows.conf.json"))
        self.assertEqual(windows["bundle"]["targets"], ["nsis"])
        self.assertTrue(windows["bundle"]["active"])
        self.assertFalse(main["bundle"]["active"])
        for icon in windows["bundle"]["icon"]:
            self.assertTrue((SRC / icon).is_file())

    def test_windows_legacy_paths_and_release_names(self):
        src = (ROOT / "tools/setup.nsi").read_text(encoding="utf-8-sig")
        for x in (
            '!define APP "Evalvium"',
            '!define LEGACY_APP "Проверка заданий"',
            '!define LEGACY_EXE "Проверка заданий.exe"',
            '!define AUMID "com.spezio.proverka"',
            '!define REGKEY "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\ProverkaZadaniy"',
            'InstallDir "$LOCALAPPDATA\\Programs\\${APP}"',
            'OutFile "..\\dist\\Evalvium-Setup.exe"',
            'OutFile "..\\dist\\Evalvium-Checking-Setup.exe"',
            'OutFile "..\\dist\\Evalvium-Journal-Setup.exe"',
        ):
            self.assertIn(x, src)
        self.assertIn('WriteRegStr ${ROOT} "${REGKEY}" "DisplayName" "${TITLE}"', src)
        self.assertIn('Delete "$DESKTOP\\${LEGACY_APP}.lnk"', src)
        msi = (ROOT / "tools/enterprise/package.wxs").read_text()
        self.assertIn('UpgradeCode="4A6FF70D-8BEE-43D8-A5BA-B03C266A9D82"', msi)
        self.assertIn('Name="$(var.Exe)"', msi)
        self.assertIn('Name="$(var.Title)"', msi)

    def test_bridge_transaction(self):
        src = (ROOT / "tools/setup.nsi").read_text(encoding="utf-8-sig")
        self.assertIn('"/EVALVIUMBRIDGE"', src)
        self.assertIn("!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipBridge", src)
        self.assertIn('ReadRegStr $PreviousDir HKCU "${REGKEY}" "InstallLocation"', src)
        self.assertIn('ReadRegStr $PreviousDir HKLM "${REGKEY}" "InstallLocation"', src)
        self.assertIn('!insertmacro EnsureClosed "$INSTDIR\\$ExistingExe"', src)
        self.assertNotIn('CopyFiles /SILENT /FILESONLY "$PreviousDir', src)
        self.assertIn("Call RollbackInstall", src)
        self.assertLess(
            src.index("Call CommitShortcuts"), src.index('Delete "$INSTDIR\\$ExistingExe"')
        )
        self.assertNotIn('RMDir /r "$INSTDIR"', src)
        self.assertIn("!insertmacro RegistryFields RestoreValue HKCU", src)
        self.assertIn("!insertmacro RegistryFields RestoreValue HKLM", src)


if __name__ == "__main__":
    unittest.main()
