"""Проверка точного дерева Git snapshot c2e03f26442ab2e4b9e14c3919a85eede2f86d84."""
import hashlib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2] / "third_party" / "tinyasr"
EXPECTED = {"Cargo.toml": "23592e87e9ab4211b50490d267fc4fa648f87811",
            "LICENSE": "d645695673349e3947e8e5ae42332d0ac3164cd7",
            "README.md": "7d1f616fdeb6bdde7f38ab4b007a24ba4b36b201",
            "src": "f596a55ada330c910aa9c13bd56b6475279cfb08"}

def oid(p):
    if p.is_symlink():
        raise ValueError(f"Недопустимая ссылка: {p.name}")
    if p.is_dir():
        items = sorted(p.iterdir(), key=lambda x: x.name + ("/" if x.is_dir() else ""))
        body = b"".join((b"40000 " if x.is_dir() else b"100644 ") + x.name.encode()
                        + b"\x00" + oid(x) for x in items)
        kind = "tree"
    else:
        body, kind = p.read_bytes(), "blob"
    return hashlib.sha1(f"{kind} {len(body)}\x00".encode() + body).digest()

if __name__ == "__main__":
    if {p.name: oid(p).hex() for p in ROOT.iterdir()} != EXPECTED:
        raise SystemExit("TinyASR: локальная копия отличается от зафиксированного коммита")
    print("TinyASR: source tree, manifest, README and Apache license match pinned commit.")
