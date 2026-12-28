"""Проверяемые пакеты Evalvium: сборка, безопасное повторное использование, выдача.

Никакой код из полученного ZIP не исполняется. Источник доверия — API GitHub
и GitHub Attestations защищённого репозитория, а не поля чужого манифеста.
"""

import argparse
import hashlib
import json
import os
import re
import shutil
import stat
import subprocess as sp
import tempfile
import time
import tomllib
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
WINDOWS = "windows-x86_64"
PLATFORMS = {WINDOWS: "windows-2025"}
RUST, NODE = "1.100.1", "22.24.0"
WORKFLOW = ".github/workflows/release.yml"
MAX_FILE, MAX_PACKAGE = 512 << 20, 2 << 30


def require(value, message):
    if not value:
        raise ValueError(message)


def out(*args, timeout=300):
    # GitHub CLI returns UTF-8 JSON, regardless of the runner console code page.
    return sp.check_output(args, encoding="utf-8", cwd=ROOT, timeout=timeout).strip()


def sha(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def lock_sha256(path):
    # Git for Windows can materialise a tracked text blob with CRLF. The tree
    # already pins the exact Git bytes; normalize line endings only for TOML
    # recipe comparison, never for a package's digest or an attestation.
    return hashlib.sha256(path.read_bytes().replace(b"\r\n", b"\n")).hexdigest()


def names(platform):
    require(platform in PLATFORMS, "Неизвестная платформа")
    return sorted(
        f"Evalvium{ed}{ext}"
        for ed in ("", "-Checking", "-Journal")
        for ext in (".exe", "-Setup.exe")
    )


def repo():
    value = os.environ["GITHUB_REPOSITORY"]
    require(re.fullmatch(r"[\w.-]+/[\w.-]+", value), "Некорректный репозиторий")
    return value


def github(path, *, timeout=300):
    return json.loads(out("gh", "api", f"repos/{repo()}/{path}", timeout=timeout))


def build_id(recipe_data, observed):
    # The source-tree ID and build ID answer different questions. A compiler/SDK
    # or hosted-image upgrade changes the latter, even for an identical tree.
    encoded = json.dumps(
        {"recipe": recipe_data, "observed": observed},
        sort_keys=True,
        separators=(",", ":"),
        ensure_ascii=True,
    )
    return hashlib.sha256(encoded.encode("ascii")).hexdigest()


def validate_observations(r, obs):
    required = {"image_version", "image_os", "rust", "node", "runner_arch"}
    require(
        all(isinstance(obs.get(k), str) and obs[k] for k in required),
        "Неполное описание инструментов",
    )
    require(
        all(obs.get(k) == v for k, v in r["environment_pin"].items()),
        "Версия образа или SDK не разрешена политикой",
    )


def recipe(platform):
    require(platform == WINDOWS, "Windows x64 only")
    policy = json.loads(os.environ.get("EVALVIUM_NATIVE_IMAGES") or "{}")
    require(isinstance(policy, dict), "Состав политики образов")
    # Legacy entries for retired platforms have no bearing on the Windows recipe.
    image_pin = policy.get(platform, {})
    require(
        isinstance(image_pin, dict)
        and set(image_pin) <= {"image_version", "image_os"}
        and all(isinstance(v, str) and v for v in image_pin.values()),
        "Неверные версии платформенного SDK",
    )
    return dict(
        schema=2,
        environment_pin=image_pin,
        tree=out("git", "rev-parse", "HEAD^{tree}"),
        version=tomllib.loads((ROOT / "src-tauri/Cargo.toml").read_text(encoding="utf-8"))[
            "package"
        ]["version"],
        platform=platform,
        runner=PLATFORMS[platform],
        editions=["full", "checking-only", "journal-only"],
        flags={
            "profile": "release",
            "rustflags": "-D warnings",
            "cargo_incremental": "0",
            "locked": True,
        },
        rust=RUST,
        node=NODE,
        pdfium_lock_sha256=lock_sha256(ROOT / "tools/native-pdfium-lock.json"),
        lock_sha256={
            p: lock_sha256(ROOT / p)
            for p in (
                "src-tauri/Cargo.lock",
                "tools/devserver/Cargo.lock",
                "tools/devserver/fuzz/Cargo.lock",
            )
        },
        build_policy_epoch=os.environ.get("EVALVIUM_BUILD_EPOCH", "1"),
    )


def native_source(platform):
    require(platform == WINDOWS, "Windows x64 only")
    return ROOT / "dist"


def stage(platform, dest):
    r = recipe(platform)
    require(
        os.environ.get("RUSTFLAGS") == r["flags"]["rustflags"]
        and os.environ.get("CARGO_INCREMENTAL") == r["flags"]["cargo_incremental"],
        "Флаги сборки не совпадают",
    )
    rust_info = out("rustc", "-vV")
    node = out("node", "--version")
    host = "x86_64-pc-windows-msvc"
    require(
        f"host: {host}" in rust_info.splitlines()
        and f"release: {RUST}" in rust_info.splitlines()
        and node == f"v{NODE}",
        "Неподходящий компилятор, архитектура или Node",
    )
    observed = {
        "rust": rust_info,
        "node": node,
        "runner_arch": os.environ["RUNNER_ARCH"],
        "image_version": os.environ["ImageVersion"],
        "image_os": os.environ["ImageOS"],
    }
    validate_observations(r, observed)
    source = native_source(platform)
    dest.mkdir(parents=True, exist_ok=False)
    require(
        out("git", "rev-parse", "HEAD") == os.environ["GITHUB_SHA"], "Проверяется не коммит запуска"
    )
    files = {}
    for name in names(platform):
        path = source / name
        require(
            path.is_file() and not path.is_symlink() and 0 < path.stat().st_size <= MAX_FILE, name
        )
        try:
            os.link(path, dest / name)
        except OSError:
            shutil.copyfile(path, dest / name)
        files[name] = {"size": path.stat().st_size, "sha256": sha(path)}
    manifest = {
        "build_id": build_id(r, observed),
        "recipe": r,
        "files": files,
        "observed": observed,
        "commit": os.environ["GITHUB_SHA"],
        "run_id": int(os.environ["GITHUB_RUN_ID"]),
        "run_attempt": int(os.environ["GITHUB_RUN_ATTEMPT"]),
        "repository_id": int(os.environ["GITHUB_REPOSITORY_ID"]),
        "event": os.environ["GITHUB_EVENT_NAME"],
    }
    origin = Path(os.environ.get("RUNNER_TEMP", dest.parent)) / "evalvium-verified-exe-origin.json"
    if origin.is_file():
        manifest["compiled_from"] = json.loads(origin.read_text(encoding="utf-8"))
    (dest / "manifest.json").write_text(
        json.dumps(manifest, sort_keys=True, indent=2) + "\n", encoding="utf-8"
    )
    print(
        f'{platform}: {len(files)} files, {sum(x["size"] for x in files.values()):,} bytes; manifest saved'
    )


def checked_archive(archive, dest, expected, run_id, attempt, repo_id, commit=None):
    """Только плоский комплект по белому списку; проверка и распаковка потоковая."""
    allowed = names(expected["platform"])
    result = {}
    dest.mkdir(parents=True, exist_ok=False)
    with zipfile.ZipFile(archive) as z:
        infos = z.infolist()
        require(
            sorted(x.filename for x in infos) == sorted([*allowed, "manifest.json"]), "Состав ZIP"
        )
        require(
            all(
                0 < x.file_size <= MAX_FILE
                and not x.flag_bits & 1
                and stat.S_IFMT(x.external_attr >> 16) in (0, stat.S_IFREG)
                for x in infos
            )
            and sum(x.file_size for x in infos) <= MAX_PACKAGE
            and z.getinfo("manifest.json").file_size <= 65536,
            "Архив не соответствует лимитам",
        )
        m = json.loads(z.read("manifest.json"))
        require(
            m["recipe"] == expected
            and m["repository_id"] == repo_id
            and m["run_id"] == run_id
            and m["run_attempt"] == attempt
            and re.fullmatch("[a-f0-9]{40}", m["commit"])
            and (commit is None or m["commit"] == commit),
            "Идентификаторы исходной сборки",
        )
        require(
            sorted(m["files"]) == allowed
            and isinstance(m["observed"]["image_version"], str)
            and m["observed"]["image_version"],
            "Неполное описание сборки",
        )
        validate_observations(expected, m["observed"])
        require(
            m.get("build_id") == build_id(expected, m["observed"]),
            "Идентификатор рецепта и фактического SDK",
        )
        for name in allowed:
            record = m["files"][name]
            size = z.getinfo(name).file_size
            require(size == record["size"] and re.fullmatch("[a-f0-9]{64}", record["sha256"]), name)
            path = dest / name
            with z.open(name) as src, path.open("xb") as f:
                shutil.copyfileobj(src, f, 1024 * 1024)
            require(
                path.stat().st_size == size and sha(path) == record["sha256"],
                f"Контрольная сумма: {name}",
            )
            result[name] = record
    return m


def artifact_label(tree, platform, attempt):
    return f"pkg-{tree}-{platform}-a{int(attempt)}"


def entries(run_id, platform, tree, max_attempt):
    assets = github(f"actions/runs/{int(run_id)}/artifacts?per_page=100")["artifacts"]
    found = []
    for a in assets:
        m = re.fullmatch(re.escape(f"pkg-{tree}-{platform}-a") + r"([1-9]\d*)", a["name"])
        if (
            m
            and int(m[1]) <= max_attempt
            and not a["expired"]
            and re.fullmatch(r"sha256:[a-f0-9]{64}", a.get("digest") or "")
        ):
            found.append((int(m[1]), a))
    return sorted(found, key=lambda v: v[0], reverse=True)


# Verify the actual producer job on the exact artifact attempt. A green
# workflow summary (or an artifact uploaded by another job) is not sufficient.
# These named steps precede publication; both main and PR run all of them.
NATIVE_GATES = (
    "Validate qualified Windows PDFium for embedded builds",
    "Прозрачность Liquid Glass в WebView2",
    "Первый экран журнала и проверки в собранных EXE (UI Automation)",
    "Установщики и сверка распакованного содержимого",
    "Проверка установщика",
    "Размер, SHA-256, ярлыки и сохранение данных при смене сборки",
    "Изолированный парсер Windows",
    "Состав проверенных Windows-пакетов",
    "Upload exact qualified Windows package",
)


def verify_native_job(run_id, attempt, *, reuse):
    data = github(f"actions/runs/{int(run_id)}/attempts/{int(attempt)}/jobs?per_page=100")
    jobs = [job for job in data["jobs"] if job["name"] == "windows-packages"]
    require(len(jobs) == 1, "Не найдена единственная нативная проверка Windows")
    job = jobs[0]
    require(
        job.get("status") == "completed"
        and job.get("conclusion") == "success"
        and PLATFORMS[WINDOWS] in job.get("labels", []),
        "Нативная проверка Windows не завершилась успешно",
    )
    steps = {step["name"]: step.get("conclusion") for step in job.get("steps", [])}
    gates = [*NATIVE_GATES, "Тесты ядра"]
    # PR candidates must be actually compiled, not copied from another artifact.
    if reuse:
        gates.append("Сборка трёх программ из одного коммита")
    else:
        require(
            steps.get("Сборка трёх программ из одного коммита") == "success"
            or steps.get("Restore three unsigned executables from the verified owner PR")
            == "success",
            "Не было ни сборки, ни проверки восстановленных EXE",
        )
        gates.extend(("Подпись приложений", "Подпись установщиков"))
    require(
        all(steps.get(step) == "success" for step in gates),
        "Обязательная нативная проверка Windows не выполнена или пропущена",
    )


def read_bundle(a, dest, r, run, attempt, *, reuse=False):
    rid = int(os.environ["GITHUB_REPOSITORY_ID"])
    aid = int(a["id"])
    size = int(a["size_in_bytes"])
    require(0 < size <= MAX_PACKAGE, "Размер архива GitHub")
    with tempfile.TemporaryDirectory() as td:
        arc = Path(td) / (a["name"] + ".zip")
        with arc.open("xb") as f:
            sp.run(
                ["gh", "api", f"repos/{repo()}/actions/artifacts/{aid}/zip"],
                stdout=f,
                check=True,
                timeout=300,
            )
        require(
            arc.stat().st_size == size and "sha256:" + sha(arc) == a["digest"],
            "Digest архива не совпал с GitHub",
        )
        m = checked_archive(
            arc, dest, r, run["id"], attempt, rid, None if reuse else os.environ["GITHUB_SHA"]
        )
        if not reuse:
            require(m["event"] == os.environ["GITHUB_EVENT_NAME"], "Unexpected source event")
        verify_native_job(run["id"], attempt, reuse=reuse)
        if reuse:
            require(m["event"] == "pull_request", "Не исходная сборка PR")
            git_commit = github("commits/" + m["commit"])
            require(
                git_commit["commit"]["tree"]["sha"] == r["tree"]
                and (
                    git_commit["sha"] == run["head_sha"]
                    or run["head_sha"] in [p["sha"] for p in git_commit["parents"]]
                ),
                "Проверенное дерево не совпало с итоговым",
            )
            # Точная workflow identity и исходный commit включены в аттестацию.
            sp.run(
                [
                    "gh",
                    "attestation",
                    "verify",
                    str(arc),
                    "--repo",
                    repo(),
                    "--signer-workflow",
                    f"{repo()}/{WORKFLOW}",
                    "--source-digest",
                    m["commit"],
                    "--deny-self-hosted-runners",
                ],
                check=True,
                stdout=sp.DEVNULL,
                timeout=90,
            )
    return m


def trusted_pr(pr, sha, repo_id):
    return (
        pr.get("merged_at")
        and pr.get("merge_commit_sha") == sha
        and (pr.get("head", {}).get("repo") or {}).get("id") == repo_id
        and (pr.get("base", {}).get("repo") or {}).get("id") == repo_id
        and pr["base"]["ref"] == "main"
        and pr.get("author_association") == "OWNER"
    )


def same_source(run, head, repo_id):
    return (
        run.get("path") == WORKFLOW
        and run.get("event") == "pull_request"
        and run.get("head_sha") == head
        and (run.get("head_repository") or {}).get("id") == repo_id
        and run.get("repository", {}).get("id") == repo_id
    )


def trusted_run(run, head, repo_id):
    return (
        same_source(run, head, repo_id)
        and run.get("conclusion") == "success"
        and run.get("status") == "completed"
    )


def waiting_for_attestation(run, pr, repo_id, fetch):
    # Never wait for another PR, a fork, a failed run or a native runner queue.
    if not same_source(run, pr["head"]["sha"], repo_id) or run.get("status") not in (
        "queued",
        "in_progress",
        "waiting",
        "requested",
        "pending",
    ):
        return False
    if not any(
        item.get("number") == pr["number"]
        and item.get("head", {}).get("sha") == pr["head"]["sha"]
        and (item.get("head", {}).get("repo") or {}).get("id") == repo_id
        and item.get("base", {}).get("ref") == "main"
        and (item.get("base", {}).get("repo") or {}).get("id") == repo_id
        for item in run.get("pull_requests", [])
    ):
        return False
    if run.get("conclusion") not in (None, ""):
        return False
    jobs = fetch(f"actions/runs/{int(run['id'])}/jobs?filter=latest&per_page=100")["jobs"]
    by_name = {j["name"]: j for j in jobs}
    built = by_name.get("windows-packages", {})
    if built.get("status") != "completed" or built.get("conclusion") != "success":
        return False
    attestation = by_name.get("attest-windows-candidate", {})
    if attestation.get("status") == "completed" and attestation.get("conclusion") != "success":
        return False
    return not any(
        j.get("conclusion")
        in ("failure", "cancelled", "timed_out", "action_required", "startup_failure")
        for j in jobs
    )


def source_run(wait_seconds=0):
    """Wait briefly only for already built, owner-authored candidates.

    Auto-merge may finish the required checks before the independent OIDC
    attestation job reports success. Waiting is never a qualification: only
    a successful complete run and the later archive/attestation checks count.
    The configured deadline bounds polling, sleeps, and per-call timeouts.
    """
    sha_main = os.environ["GITHUB_SHA"]
    rid = int(os.environ["GITHUB_REPOSITORY_ID"])
    deadline = time.monotonic() + wait_seconds

    def fetch(path):
        remaining = deadline - time.monotonic()
        if wait_seconds and remaining <= 0:
            raise TimeoutError("Истекло ожидание подписи кандидата")
        return github(path, timeout=min(10, remaining) if wait_seconds else 10)

    prs = [pr for pr in fetch("commits/" + sha_main + "/pulls") if trusted_pr(pr, sha_main, rid)]
    while prs:
        waiting = False
        for pr in prs:
            head = pr["head"]["sha"]
            require(re.fullmatch("[0-9a-f]{40}", head), "SHA ветки PR")
            status = "" if wait_seconds else "&status=success"
            runs = fetch(
                "actions/workflows/release.yml/runs?event=pull_request"
                + status
                + "&per_page=10&head_sha="
                + head
            )
            # API order is newest first. Prioritize a current already-built run
            # over an older run of the same head that may use a different base.
            for run in runs["workflow_runs"]:
                if trusted_run(run, head, rid):
                    return run
                if wait_seconds and waiting_for_attestation(run, pr, rid, fetch):
                    waiting = True
                    break
        remaining = deadline - time.monotonic()
        if not waiting or remaining <= 0:
            break
        time.sleep(min(5, remaining))
        if time.monotonic() >= deadline:
            break
    return None


def plan():
    tree = out("git", "rev-parse", "HEAD^{tree}")
    row = {"platform": WINDOWS, "reuse": 0, "run": 0, "attempt": 0}
    try:
        protected = os.environ.get("GITHUB_REF") == "refs/heads/main" and os.environ.get(
            "GITHUB_EVENT_NAME"
        ) in ("push", "workflow_dispatch")
        if protected and os.environ.get("FORCE_NATIVE") != "true":
            run = source_run(wait_seconds=90)
            if run:
                for attempt, artifact in entries(run["id"], WINDOWS, tree, run["run_attempt"]):
                    with tempfile.TemporaryDirectory() as td:
                        read_bundle(
                            artifact, Path(td) / "files", recipe(WINDOWS), run, attempt, reuse=True
                        )
                    row.update(reuse=int(artifact["id"]), run=run["id"], attempt=attempt)
                    break
    except (ValueError, KeyError, TypeError, OSError, sp.SubprocessError, zipfile.BadZipFile) as e:
        print(f"Candidate not verified ({type(e).__name__}); rebuilding.")
    payload = json.dumps(row, separators=(",", ":"))
    with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as f:
        f.write(f"tree={tree}\ncandidate={payload}\nreuse={row['reuse']}\n")
    print(payload)


def restore(row, dest):
    """Only reuse the three compiled apps, NEVER install or publish a PR setup."""
    require(
        os.environ["GITHUB_REF"] == "refs/heads/main"
        and os.environ["GITHUB_EVENT_NAME"] in ("push", "workflow_dispatch"),
        "Кандидаты доступны только доверенной main",
    )
    require(row["platform"] == WINDOWS and int(row["reuse"]) > 0, "Invalid candidate")
    r = recipe(WINDOWS)
    run = source_run()
    require(run and run["id"] == row["run"], "Подтверждённый PR изменился")
    picked = next(
        (
            (n, a)
            for n, a in entries(run["id"], WINDOWS, r["tree"], run["run_attempt"])
            if n == row["attempt"] and int(a["id"]) == row["reuse"]
        ),
        None,
    )
    require(picked is not None, "Истёк проверенный кандидат")
    attempt, artifact = picked
    with tempfile.TemporaryDirectory(dir=dest.parent) as tmp:
        files = Path(tmp) / "verified"
        manifest = read_bundle(artifact, files, r, run, attempt, reuse=True)
        dest.mkdir(exist_ok=False)
        app_names = sorted(n for n in names(WINDOWS) if not n.endswith("-Setup.exe"))
        for name in app_names:
            (files / name).rename(dest / name)
        receipt = {
            "artifact": int(artifact["id"]),
            "digest": artifact["digest"],
            "run_id": run["id"],
            "attempt": attempt,
            "commit": manifest["commit"],
            "build_id": manifest["build_id"],
            "observed": manifest["observed"],
            "unsigned_exes": {n: manifest["files"][n] for n in app_names},
        }
        with (Path(os.environ["RUNNER_TEMP"]) / "evalvium-verified-exe-origin.json").open(
            "x", encoding="utf-8"
        ) as f:
            json.dump(receipt, f, sort_keys=True)


def collect(dest):
    """Only this exact trusted main run/commit may supply the six final files."""
    require(
        os.environ["GITHUB_REF"] == "refs/heads/main"
        and os.environ["GITHUB_EVENT_NAME"] in ("push", "workflow_dispatch"),
        "Выпуск доступен только доверенной main",
    )
    run = int(os.environ["GITHUB_RUN_ID"])
    r = recipe(WINDOWS)
    choices = entries(run, WINDOWS, r["tree"], int(os.environ["GITHUB_RUN_ATTEMPT"]))
    require(choices, "Не найден проверенный комплект Windows")
    attempt, artifact = choices[0]
    with tempfile.TemporaryDirectory(dir=dest.parent) as tmp:
        files = Path(tmp) / "verified"
        m = read_bundle(artifact, files, r, {"id": run}, attempt)
        dest.mkdir(exist_ok=False)
        for name in names(WINDOWS):
            (files / name).rename(dest / name)
    require(sorted(x.name for x in dest.iterdir()) == names(WINDOWS), "Неполный комплект")
    print(f"Windows: 6 EXE; artifact {artifact['id']}, run {run}/{attempt}, build {m['build_id']}")


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    tasks = cli.add_subparsers(dest="task", required=True)
    tasks.add_parser("plan")
    s = tasks.add_parser("stage")
    s.add_argument("platform", choices=PLATFORMS)
    s.add_argument("directory", type=Path)
    restore_cmd = tasks.add_parser("restore")
    restore_cmd.add_argument("directory", type=Path)
    c = tasks.add_parser("collect")
    c.add_argument("directory", type=Path)
    args = cli.parse_args()
    if args.task == "plan":
        plan()
    elif args.task == "stage":
        stage(args.platform, args.directory)
    elif args.task == "restore":
        restore(json.loads(os.environ["WINDOWS_CANDIDATE"]), args.directory)
    elif args.task == "collect":
        collect(args.directory)


if __name__ == "__main__":
    main()
