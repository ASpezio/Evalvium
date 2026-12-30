#!/usr/bin/env python3
"""Сверить каждый файл локальных Rust-портов с точным опубликованным архивом."""
import argparse
import difflib
import hashlib
import io
import pathlib
import sys
import tarfile
import tempfile
import tomllib
import urllib.request

ROOT = pathlib.Path(__file__).resolve().parents[2]
POLICY = pathlib.Path(__file__).with_name("vendor-patches")
VENDOR = ROOT / "src-tauri/vendor/tauri"
# Cargo не использует архивные метаданные публикации у локальной зависимости.
OMITTED = {".cargo_vcs_info.json", "Cargo.lock", "Cargo.toml.orig"}
MAX_ARCHIVE = 16 * 1024 * 1024


def digest(data):
    return hashlib.sha256(data).hexdigest()


def upstream_files(path, name, sha):
    with path.open("rb") as src:
        raw = src.read(MAX_ARCHIVE + 1)
    if len(raw) > MAX_ARCHIVE or digest(raw) != sha:
        raise ValueError(f"{path.name}: архив не совпадает с закреплённым SHA-256")
    files = {}
    # Сравниваем именно те байты, чей хеш уже подтвердили, без повторного открытия кеша.
    with tarfile.open(fileobj=io.BytesIO(raw), mode="r:gz") as archive:
        for member in archive:
            parts = member.name.split("/")
            if parts[0] != name or any(x in (".", "..") for x in parts):
                raise ValueError(f"Недопустимый путь в архиве: {member.name}")
            if member.isdir():
                continue
            key = "/".join(parts[1:])
            if not key or not member.isfile() or key in files:
                raise ValueError(f"Недопустимый элемент в архиве: {member.name}")
            files[key] = archive.extractfile(member).read()
    if not OMITTED.issubset(files):
        raise ValueError(f"{name}: изменился состав упаковочных метаданных")
    return {k: v for k, v in files.items() if k not in OMITTED}


def vendor_files(folder):
    files = {}
    for path in folder.rglob("*"):
        if path.is_symlink() or not (path.is_dir() or path.is_file()):
            raise ValueError(f"Недопустимый тип файла: {path}")
        if path.is_file():
            files[path.relative_to(folder).as_posix()] = path.read_bytes()
    return files


def delta(before, after):
    """Полные хеши дополняют контекстный diff: учитываем байты и последний LF."""
    result = []
    for path in sorted(before.keys() | after.keys()):
        old, new = before.get(path), after.get(path)
        if old == new:
            continue
        result.append(f"file {path}\n  upstream {digest(old) if old is not None else '-'}\n  vendor   {digest(new) if new is not None else '-'}\n".encode())
        left, right = old or b"", new or b""
        if b"\0" in left + right:
            result.append(b"(binary)\n")
        else:
            for line in difflib.diff_bytes(difflib.unified_diff, left.splitlines(True),
                                           right.splitlines(True), ("a/" + path).encode(),
                                           ("b/" + path).encode()):
                result.append(line if line.endswith(b"\n") else line + b"\n\\ No newline at end of file\n")
    return b"".join(result)


def compare(cache, emit_dir):
    records = tomllib.loads((POLICY / "upstream.toml").read_text(encoding="utf-8"))["ports"]
    app_deps = tomllib.loads((ROOT / "src-tauri/Cargo.toml").read_text(encoding="utf-8"))["target"]["cfg(windows)"]["dependencies"]
    actual = {p.name for p in VENDOR.iterdir() if p.is_dir()}
    if actual != set(records):
        raise ValueError(f"Состав vendor отличается от реестра: {actual ^ set(records)}")
    approved = {POLICY / (key + ".diff") for key in records}
    if set(POLICY.glob("*.diff")) != approved:
        raise ValueError("Набор утверждённых патчей не совпадает с реестром портов")
    changed = False
    for folder, record in sorted(records.items()):
        crate = record["crate"]
        version = record["version"]
        package = tomllib.loads((VENDOR / folder / "Cargo.toml").read_text(encoding="utf-8"))["package"]
        dep = app_deps[crate]
        if (package["name"], package["version"], dep["path"], dep["version"]) != (
                crate, version, f"vendor/tauri/{folder}", "=" + version):
            raise ValueError(f"{crate}: манифест или путь не совпадает с опубликованной базой")
        name = f"{crate}-{version}"
        path = cache / f"{name}.crate"
        if not path.exists():
            url = f"https://static.crates.io/crates/{crate}/{name}.crate"
            with urllib.request.urlopen(url, timeout=60) as response:
                raw = response.read(MAX_ARCHIVE + 1)
            if len(raw) > MAX_ARCHIVE or digest(raw) != record["sha256"]:
                raise ValueError(f"{name}: загрузка не совпадает с закреплённым SHA-256")
            path.write_bytes(raw)
        before = upstream_files(path, name, record["sha256"])
        after = vendor_files(VENDOR / folder)
        report = delta(before, after)
        if emit_dir:
            emit_dir.mkdir(parents=True, exist_ok=True)
            (emit_dir / f"{folder}.diff").write_bytes(report)
        expected = (POLICY / f"{folder}.diff").read_bytes()
        if report != expected:
            changed = True
            print(f"{name}: незарегистрированное изменение; сравните полученный diff с проверенным", file=sys.stderr)
        else:
            print(f"{name}: сверено {len(after)} файлов, полный патч совпал")
    if changed:
        raise ValueError("Проверка локальных портов не пройдена")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--archives", type=pathlib.Path, help="каталог кеша исходных .crate")
    parser.add_argument("--emit-dir", type=pathlib.Path, help="сохранить фактические diff для ручного просмотра")
    args = parser.parse_args()
    if args.emit_dir and args.emit_dir.resolve().is_relative_to(POLICY.resolve()):
        parser.error("Нельзя перезаписывать эталон при сверке")
    with tempfile.TemporaryDirectory() as tmp:
        cache = args.archives or pathlib.Path(tmp)
        cache.mkdir(parents=True, exist_ok=True)
        compare(cache, args.emit_dir)


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, tarfile.TarError, KeyError) as error:
        sys.exit(str(error))
