"""Validate built packages on their native CI runner; never install into user data."""
import plistlib
import subprocess as sp
import sys
import tempfile
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
VERSION = tomllib.loads((ROOT / 'src-tauri/Cargo.toml').read_text())['package']['version']


def call(*args, **kwargs):
    return sp.check_output(args, text=True, **kwargs).strip()


def verify_binary(binary, edition, arch):
    assert binary.is_file(), f'missing {binary}'
    info = call('file', '-b', str(binary))
    if sys.platform == 'darwin':
        expected = 'arm64' if arch == 'aarch64' else 'x86_64'
        assert expected in call('lipo', '-archs', str(binary)).split(), info
    else:
        assert 'ELF 64-bit' in info and 'x86-64' in info, info
    data = binary.read_bytes()
    assert f'EVALVIUM_BUILD={VERSION};'.encode() in data, f'bad version: {binary}'
    for variant in ('full', 'checking', 'journal'):
        assert (f'PROVERKA_EDITION={variant};'.encode() in data) == (edition == variant), (binary, variant)


def main(platform):
    osname, arch = platform.split('-', 1)
    expected_suffixes = ('deb', 'AppImage') if osname == 'linux' else ('dmg',)
    out = ROOT / 'dist' / osname / arch / 'release'
    expected = {f'Evalvium-{ed.title()}-{platform}.{ext}' for ed in ('full','checking','journal') for ext in expected_suffixes}
    assert {p.name for p in out.iterdir() if p.is_file()} == expected, out
    for edition in ('full', 'checking', 'journal'):
        for ext in expected_suffixes:
            package = out / f'Evalvium-{edition.title()}-{platform}.{ext}'
            assert package.stat().st_size > 100_000, package
            with tempfile.TemporaryDirectory(prefix='evalvium-native-qa-') as td:
                temp = Path(td)
                if ext == 'deb':
                    for field, value in (('Package','evalvium'), ('Version',VERSION), ('Architecture','amd64')):
                        assert call('dpkg-deb','-f',str(package),field) == value, (package,field)
                    sp.run(['dpkg-deb','-x',str(package),td],check=True)
                    verify_binary(temp/'usr/bin/Evalvium',edition,arch)
                    assert (temp/'usr/share/applications/Evalvium.desktop').is_file(), package
                elif ext == 'AppImage':
                    package.chmod(package.stat().st_mode | 0o100)
                    sp.run([str(package),'--appimage-extract'],cwd=td,check=True,stdout=sp.DEVNULL)
                    binaries = list((temp/'squashfs-root').glob('**/usr/bin/Evalvium'))
                    assert len(binaries) == 1, binaries
                    verify_binary(binaries[0],edition,arch)
                else:
                    mount = temp/'mnt'; mount.mkdir()
                    sp.run(['hdiutil','attach','-nobrowse','-readonly','-mountpoint',str(mount),str(package)],check=True)
                    try:
                        apps = list(mount.glob('*.app'))
                        assert len(apps) == 1, apps
                        app = apps[0]
                        meta = plistlib.loads((app/'Contents/Info.plist').read_bytes())
                        assert meta['CFBundleShortVersionString'] == VERSION, meta
                        verify_binary(app/'Contents/MacOS'/meta['CFBundleExecutable'],edition,arch)
                        sp.run(['codesign','--verify','--deep','--strict',str(app)],check=True)
                    finally:
                        sp.run(['hdiutil','detach',str(mount)],check=True)
            print('verified', package.name, package.stat().st_size, flush=True)


if __name__ == '__main__':
    main(sys.argv[1])
