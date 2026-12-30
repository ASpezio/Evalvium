"""Time the identical workspace test-build command before/after, with no GUI or network."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
from time import perf_counter


def source_fingerprint(root: Path) -> str:
    """Reject measurements contaminated by live Rust edits in either crate."""
    targets = [root / "tools/devserver/src", root / "src-tauri/src/engine"]
    paths = {p for target in targets for p in target.rglob("*.rs")}
    paths.update(p for p in [root / "src-tauri/src/engine/Cargo.toml",
                             root / "tools/devserver/Cargo.toml",
                             root / "src-tauri/Cargo.lock", root / "tools/devserver/Cargo.lock"] if p.is_file())
    h = hashlib.sha256()
    for path in sorted(paths):
        h.update(str(path.relative_to(root)).encode())
        h.update(b"\x00")
        h.update(hashlib.sha256(path.read_bytes()).digest())
    return h.hexdigest()

def measure(before: Path, after: Path, jobs: int) -> dict:
    if jobs < 1:
        raise ValueError("jobs must be positive")
    result = {"cargo": subprocess.check_output(["cargo", "-V"], text=True).strip(),
              "rustc": subprocess.check_output(["rustc", "-Vv"], text=True).strip(),
              "jobs": jobs, "profile": "test, no debug information, no incremental",
              "command": ["cargo", "test", "--offline", "--locked", "--no-run",
                          "--manifest-path", "tools/devserver/Cargo.toml", "-p", "devserver", "-p", "evalvium-engine"]}
    for kind, root in (("before", before), ("after", after)):
        if not (root / "tools/devserver/Cargo.toml").is_file():
            raise ValueError(f"{kind}: not an Evalvium checkout")
        # A fresh target, never cargo clean in an existing developer directory.
        with TemporaryDirectory(prefix="evalvium-core-build-") as target:
            env = dict(os.environ, CARGO_TARGET_DIR=target, CARGO_BUILD_JOBS=str(jobs),
                       CARGO_PROFILE_TEST_INCREMENTAL="false", CARGO_PROFILE_TEST_DEBUG="0")
            fingerprint = source_fingerprint(root)
            timings = {"rust_inputs_sha256": fingerprint}
            for mode in ("cold_target", "warm_target"):
                start = perf_counter()
                subprocess.run(result["command"], cwd=root, env=env, check=True)
                elapsed = perf_counter() - start
                if source_fingerprint(root) != fingerprint:
                    raise RuntimeError(f"{kind}: sources changed during build; rerun against an immutable snapshot")
                timings[mode] = round(elapsed, 3)
            result[kind] = timings
    return result


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("before", type=Path)
    p.add_argument("after", type=Path)
    p.add_argument("--jobs", type=int, default=2)
    a = p.parse_args()
    print(json.dumps(measure(a.before, a.after, a.jobs), indent=2))
