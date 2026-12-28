"""Из полного локального комплекта готовит сверенный черновик, не заменяя живой выпуск."""

import argparse
import os
import re
import subprocess as sp
import tempfile
import time
from pathlib import Path

from release_artifacts import PLATFORMS, ROOT, github, names, out, recipe, repo, require, sha


def expected_names():
    return {n for p in PLATFORMS for n in names(p)}


def local_files(directory):
    expected = expected_names()
    require(
        {p.name for p in directory.iterdir()} == expected,
        "Локальный комплект отличается от списка поставки",
    )
    result = {}
    for name in sorted(expected):
        path = directory / name
        require(path.is_file() and not path.is_symlink() and path.stat().st_size > 0, name)
        result[name] = (path.stat().st_size, sha(path))
    return result


def by_tag(tag):
    # Не превращать сетевую ошибку/403 в «релиза нет». Владелец видит и черновики.
    raw = out(
        "gh",
        "api",
        "--paginate",
        "--jq",
        f'.[] | select(.tag_name == "{tag}") | .id',
        f"repos/{repo()}/releases?per_page=100",
    )
    ids = raw.splitlines()
    require(len(ids) <= 1, "Несколько релизов с одним тегом")
    return github(f"releases/{int(ids[0])}") if ids else None


def read_new_draft(tag):
    # После успешного create список релизов может отставать. Повторяем только
    # пустой ответ, но не создание, не ошибки API и не чтение чужого черновика.
    for delay in (0, 1, 2, 4, 8):
        if delay:
            time.sleep(delay)
        record = by_tag(tag)
        if record is not None:
            return record
    raise ValueError(f"{tag}: созданный черновик пока не виден; повторите только публикацию")


def assets(release):
    data = release["assets"]
    require(len(data) == len({a["name"] for a in data}), "Повтор имени в релизе")
    return {a["name"]: a for a in data}


def download_verify(entries, expected):
    with tempfile.TemporaryDirectory() as td:
        for name, (size, digest) in expected.items():
            a = entries[name]
            require(
                a["state"] == "uploaded"
                and a["size"] == size
                and a.get("digest") == "sha256:" + digest,
                name,
            )
            path = Path(td) / name
            with path.open("xb") as f:
                sp.run(
                    [
                        "gh",
                        "api",
                        "-H",
                        "Accept: application/octet-stream",
                        f"repos/{repo()}/releases/assets/{int(a['id'])}",
                    ],
                    stdout=f,
                    check=True,
                    timeout=300,
                )
            require(
                path.stat().st_size == size and sha(path) == digest,
                "Скачанный файл отличается: " + name,
            )
            path.unlink()  # Только собственный временный файл, не пользовательский профиль.


def publish(directory, notes):
    require(
        os.environ.get("GITHUB_REF") == "refs/heads/main"
        and os.environ.get("GITHUB_EVENT_NAME") in ("push", "workflow_dispatch"),
        "Допускается только запуск защищённой main",
    )
    commit = os.environ["GITHUB_SHA"]
    require(out("git", "rev-parse", "HEAD") == commit, "Другой checkout")
    version = recipe("windows-x86_64")["version"]
    require(re.fullmatch(r"\d+\.\d+\.\d+", version), "Неверная версия")
    tag = "v" + version
    local = local_files(directory)
    record = by_tag(tag)
    if record and not record["draft"]:
        # Последующие push документации с той же версией ничего не перезаписывают.
        require(
            github("commits/" + tag)["sha"] == commit,
            "Тег опубликованного выпуска указывает на другой коммит; замена запрещена",
        )
        original = assets(record)
        require(
            not record["prerelease"] and set(original) == expected_names(),
            "Опубликованный выпуск неполон; автоматическое изменение отключено",
        )
        actual = {}
        for n, a in original.items():
            digest = a.get("digest") or ""
            require(re.fullmatch("sha256:[0-9a-f]{64}", digest) and a["size"] > 0, n)
            actual[n] = (a["size"], digest[7:])
        download_verify(original, actual)
        print(f"{tag} already published; verified {len(original)} files, no replacements.")
        return
    refs = github("git/matching-refs/tags/" + tag)
    if any(x["ref"] == "refs/tags/" + tag for x in refs):
        require(record is not None, "Тег уже существует без черновика; создание выпуска запрещено")
        require(github("commits/" + tag)["sha"] == commit, "Тег указывает на другой коммит")
    if record is None:
        out(
            "gh",
            "release",
            "create",
            tag,
            "--repo",
            repo(),
            "--draft",
            "--target",
            commit,
            "--title",
            "Evalvium " + version,
            "--notes-file",
            str(notes),
        )
        record = read_new_draft(tag)
    require(
        record
        and record["tag_name"] == tag
        and record["draft"]
        and not record["prerelease"]
        and record["target_commitish"] == commit,
        "Черновик принадлежит другой сборке",
    )
    existing = assets(record)
    require(set(existing) <= set(local), "Лишние файлы черновика")
    for n, a in existing.items():
        sz, digest = local[n]
        require(
            a["state"] == "uploaded" and (a["size"], a.get("digest")) == (sz, "sha256:" + digest),
            "Нельзя заменить чужой файл черновика: " + n,
        )
    for n in sorted(local.keys() - existing.keys()):
        out("gh", "release", "upload", tag, str(directory / n), "--repo", repo())
    draft = github(f"releases/{record['id']}")
    require(draft["draft"] and draft["target_commitish"] == commit, "Черновик изменился")
    complete = assets(draft)
    require(set(complete) == set(local), "Неполный выпуск")
    download_verify(complete, local)
    out("gh", "release", "edit", tag, "--repo", repo(), "--draft=false", "--latest")
    live = github(f"releases/{record['id']}")
    require(
        not live["draft"] and live["tag_name"] == tag and github("commits/" + tag)["sha"] == commit,
        "Публикация или SHA тега не подтверждены",
    )
    after = assets(live)
    require(
        {n: (a["id"], a["digest"], a["size"]) for n, a in complete.items()}
        == {n: (a["id"], a["digest"], a["size"]) for n, a in after.items()},
        "Файлы релиза изменились",
    )
    print(f"Published {live['html_url']}; verified {len(complete)} files in the immutable release.")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("directory", type=Path)
    p.add_argument("notes", type=Path)
    a = p.parse_args()
    publish(a.directory, a.notes)
