"""Evalvium 3 packaging contracts; legacy IDs remain for safe upgrades."""
import json
import plistlib
import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SRC = ROOT / "src-tauri"
BRAND = {
    "full": ("Evalvium", "Evalvium"),
    "checking": ("Evalvium — Grading", "Evalvium — Проверка"),
    "journal": ("Evalvium — Gradebook", "Evalvium — Журнал"),
}
def load(path): return json.loads(path.read_text())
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
        main = load(SRC/"tauri.conf.json")
        self.assertEqual(main["productName"], "Evalvium")
        self.assertEqual(main["identifier"], "com.spezio.proverka")
        self.assertEqual(main["version"], "3.0.0")
        self.assertEqual(main["app"]["windows"][0]["title"], "Evalvium")
        for edition, (en, ru) in BRAND.items():
            linux = merge(main, load(SRC/"tauri.linux.conf.json"))
            mac = merge(main, load(SRC/"tauri.macos.conf.json"))
            if edition != "full":
                linux = merge(linux, load(SRC/f"linux/{edition}.brand.json"))
                mac = merge(mac, load(SRC/f"macos/{edition}/brand.json"))
            for conf in (linux,mac):
                self.assertEqual(conf["productName"], main["productName"])
                self.assertEqual(conf["identifier"], main["identifier"])
                self.assertEqual(conf["version"], main["version"])
                for icon in conf["bundle"]["icon"]:
                    self.assertTrue((SRC/icon).is_file())
            with (SRC/mac["bundle"]["macOS"]["infoPlist"]).open("rb") as f:
                self.assertEqual(plistlib.load(f)["CFBundleDisplayName"],en)
            # Unique destination per localization after merge patch.
            resources=mac["bundle"]["resources"]
            for lang,title in (("ru",ru),("en",en)):
                keys=[p for p,dst in resources.items() if dst==f"{lang}.lproj/InfoPlist.strings"]
                self.assertEqual(len(keys),1)
                self.assertIn(f'"CFBundleDisplayName" = "{title}";',(SRC/keys[0]).read_text())
            self.assertEqual(linux["bundle"]["linux"]["deb"]["depends"],["libsecret-tools","libglib2.0-bin","xdg-utils"])
            desktop=(SRC/linux["bundle"]["linux"]["deb"]["desktopTemplate"]).read_text()
            self.assertIn(f"Name={en}\n",desktop)
            self.assertIn(f"Name[ru]={ru}\n",desktop)
            for x in ("Exec={{exec}}","Icon={{icon}}","StartupWMClass=Evalvium"):
                self.assertIn(x,desktop)
    def test_windows_legacy_paths_and_release_names(self):
        src=(ROOT/"tools/setup.nsi").read_text(encoding="utf-8-sig")
        for x in ('!define APP "Evalvium"','!define LEGACY_APP "Проверка заданий"',
                  '!define LEGACY_EXE "Проверка заданий.exe"','!define AUMID "com.spezio.proverka"',
                  '!define REGKEY "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\ProverkaZadaniy"',
                  'InstallDir "$LOCALAPPDATA\\Programs\\${APP}"',
                  'OutFile "..\\dist\\Evalvium-Setup.exe"',
                  'OutFile "..\\dist\\Evalvium-Checking-Setup.exe"',
                  'OutFile "..\\dist\\Evalvium-Journal-Setup.exe"'):
            self.assertIn(x,src)
        self.assertIn('WriteRegStr ${ROOT} "${REGKEY}" "DisplayName" "${TITLE}"',src)
        self.assertIn('Delete "$DESKTOP\\${LEGACY_APP}.lnk"',src)
        msi=(ROOT/"tools/enterprise/package.wxs").read_text()
        self.assertIn('UpgradeCode="4A6FF70D-8BEE-43D8-A5BA-B03C266A9D82"',msi)
        self.assertIn('Name="$(var.Exe)"',msi)
        self.assertIn('Name="$(var.Title)"',msi)
    def test_bridge_transaction(self):
        src=(ROOT/"tools/setup.nsi").read_text(encoding="utf-8-sig")
        self.assertIn('"/EVALVIUMBRIDGE"',src)
        self.assertIn('!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipBridge',src)
        self.assertIn('ReadRegStr $PreviousDir HKCU "${REGKEY}" "InstallLocation"',src)
        self.assertIn('ReadRegStr $PreviousDir HKLM "${REGKEY}" "InstallLocation"',src)
        self.assertIn('!insertmacro EnsureClosed "$INSTDIR\\$ExistingExe"',src)
        self.assertNotIn('CopyFiles /SILENT /FILESONLY "$PreviousDir',src)
        self.assertIn('Call RollbackInstall',src)
        self.assertLess(src.index('Call CommitShortcuts'),src.index('Delete "$INSTDIR\\$ExistingExe"'))
        self.assertNotIn('RMDir /r "$INSTDIR"',src)
        self.assertIn('!insertmacro RegistryFields RestoreValue HKCU',src)
        self.assertIn('!insertmacro RegistryFields RestoreValue HKLM',src)
        conf=load(SRC/"tauri.linux.conf.json")["bundle"]["linux"]["deb"]
        self.assertEqual(conf["conflicts"],["proverka-zadaniy"])
        self.assertEqual(conf["replaces"],["proverka-zadaniy"])

if __name__=="__main__":unittest.main()
