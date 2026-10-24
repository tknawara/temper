#!/usr/bin/env python3
"""Exercise an exact Temper artifact in a private home; no mocked trainer calls."""

from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time
from urllib.error import HTTPError
from urllib.request import Request, urlopen

ROOT = Path(__file__).resolve().parents[1]


def native_path(value: str | dict[str, list[int]]) -> Path:
    """Decode Temper's lossless Unix path representation at JSON boundaries."""
    return Path(
        value if isinstance(value, str) else os.fsdecode(bytes(value["unix_bytes"]))
    )


class Journey:
    def __init__(self, binary: Path, output: Path):
        self.binary = binary.resolve()
        self.output = output.resolve()
        self.output.mkdir(parents=True, exist_ok=True)
        self.home = self.output / "home"
        self.home.mkdir()
        self.env = {
            key: value
            for key, value in os.environ.items()
            if key
            in {
                "PATH",
                "RUSTUP_HOME",
                "CARGO_HOME",
                "TMPDIR",
                "LD_LIBRARY_PATH",
                "SYSTEMROOT",
            }
        }
        self.env.update(
            {
                "HOME": str(self.home),
                "XDG_CONFIG_HOME": str(self.home / "config"),
                "XDG_DATA_HOME": str(self.home / "data"),
                "XDG_STATE_HOME": str(self.home / "state"),
                "GIT_CONFIG_NOSYSTEM": "1",
                "GIT_CONFIG_GLOBAL": str(self.home / ".gitconfig"),
                "GIT_TERMINAL_PROMPT": "0",
                "NO_COLOR": "1",
                "TERM": "dumb",
                "PYTHONDONTWRITEBYTECODE": "1",
                "TEMPER_SERVER_IDLE_SECONDS": "120",
            }
        )
        self.env.setdefault("CARGO_HOME", str(Path.home() / ".cargo"))
        self.env.setdefault("RUSTUP_HOME", str(Path.home() / ".rustup"))
        (self.home / ".gitconfig").write_text(
            "[user]\n\tname = Temper qualification\n\temail = qualification@localhost\n"
        )
        self.rows: list[dict] = []
        self.workspaces: list[Path] = []

    def invoke(
        self,
        *args: str,
        cwd: Path | None = None,
        expect: int = 0,
        extra_env: dict[str, str] | None = None,
    ) -> dict:
        command = [str(self.binary), "--json", "--no-open", *args]
        result = subprocess.run(
            command,
            cwd=cwd or self.output,
            env=self.env | (extra_env or {}),
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            timeout=180,
        )
        record = {
            "command": list(args),
            "cwd": str(cwd or self.output),
            "exit": result.returncode,
            "stdout": result.stdout.decode("utf8"),
            "stderr": result.stderr.decode("utf8", "replace"),
        }
        self.rows.append(record)
        (self.output / "commands.json").write_text(
            json.dumps(self.rows, indent=2) + "\n"
        )
        if result.returncode != expect:
            raise AssertionError(
                f"{command}: expected exit {expect}, got {result.returncode}\n{record}"
            )
        value = json.loads(result.stdout)
        if value["schema_version"] != 1 or "ok" not in value:
            raise AssertionError(f"invalid command envelope: {value}")
        return value.get("data", value)

    def git(self, workspace: Path, *args: str) -> bytes:
        return subprocess.check_output(
            ["git", "-C", str(workspace), *args], env=self.env
        )

    def start(
        self, pack: str, profile: str = "python", name: str | None = None
    ) -> Path:
        workspace = self.output / (name or f"{pack}-{profile}")
        self.invoke("start", pack, "--profile", profile, "--dir", str(workspace))
        self.workspaces.append(workspace)
        return workspace

    def progress(self, workspace: Path) -> dict:
        return json.loads((workspace / ".temper/progress.json").read_text())

    def pack_root(self, workspace: Path) -> Path:
        project = json.loads((workspace / ".temper/project.json").read_text())
        digest = project["pack_digest"].removeprefix("sha256:")
        path = self.home / "data/temper/packs" / digest
        if path.is_dir():
            return path
        matches = [
            path.parent
            for path in (self.home / "data").rglob("pack.json")
            if json.loads(path.read_text())["id"] == project["pack_id"]
        ]
        if not matches:
            raise AssertionError("pinned pack cache missing")
        return matches[0]

    def solution(self, workspace: Path, stage: str, profile: str) -> None:
        pack = self.pack_root(workspace)
        manifest = json.loads((pack / "pack.json").read_text())
        selected = next(item for item in manifest["stages"] if item["id"] == stage)
        source = pack / selected["solutions"][profile]
        project = json.loads((workspace / ".temper/project.json").read_text())
        for relative in project["learner_paths"]:
            path = workspace / relative
            if path.is_dir():
                shutil.rmtree(path)
            elif path.exists():
                path.unlink()
        for path in source.iterdir():
            destination = workspace / path.name
            if path.is_dir():
                shutil.copytree(path, destination, dirs_exist_ok=True)
            else:
                shutil.copy2(path, destination)
            for copied in (
                [destination] + list(destination.rglob("*"))
                if destination.is_dir()
                else [destination]
            ):
                copied.chmod(
                    copied.stat().st_mode | (0o700 if copied.is_dir() else 0o200)
                )

    def close(self) -> None:
        errors = []
        for workspace in self.workspaces:
            try:
                self.invoke("server", "stop", cwd=workspace)
            except (AssertionError, subprocess.SubprocessError, OSError) as error:
                errors.append(str(error))
        if errors:
            raise AssertionError("server cleanup failed: " + "; ".join(errors))


def check_publication(url: str) -> None:
    with urlopen(url, timeout=10) as response:
        body = response.read()
        assert response.status == 200 and b"<html" in body.lower()
        assert "default-src" in response.headers["Content-Security-Policy"]
    prefix = url.rsplit("/pages/", 1)[0]
    for suffix in [
        "/.temper/project.json",
        "/solutions/python/s01/main.py",
        "/tests/run.py",
        "/../pack.json",
        "/%2e%2e/pack.json",
        "/pages/",
        "/diagrams/../../pack.json",
    ]:
        try:
            with urlopen(prefix + suffix, timeout=10) as response:
                raise AssertionError(
                    f"private/path traversal URL returned {response.status}: {suffix}"
                )
        except HTTPError as error:
            assert error.code in {400, 403, 404}
    try:
        with urlopen(
            Request(url, headers={"Host": "attacker.example"}), timeout=10
        ) as response:
            raise AssertionError(f"foreign Host returned {response.status}")
    except HTTPError as error:
        assert error.code in {400, 403, 404, 421}


def exercise(journey: Journey, pack: str, profile: str) -> None:
    name = (
        "binary-cli-python café "
        if (pack, profile) == ("binary-cli", "python")
        else None
    )
    workspace = journey.start(pack, profile, name=name)
    project = json.loads((workspace / ".temper/project.json").read_text())
    assert project["pack_id"] == pack and project["profile"] == profile
    head = journey.git(workspace, "rev-parse", "HEAD")
    progress = journey.progress(workspace)
    failing = journey.invoke("test", cwd=workspace, expect=1)
    assert failing["status"] == "fail" and any(
        case["diagnostics"] for case in failing["result"]["tests"]
    )
    assert journey.git(workspace, "rev-parse", "HEAD") == head
    assert journey.progress(workspace) == progress
    failed_submit = journey.invoke("submit", cwd=workspace, expect=1)
    assert not failed_submit["submitted"] and journey.progress(workspace) == progress
    journey.invoke("note", "Next: preserve binary bytes, including NUL.", cwd=workspace)
    resume = journey.invoke("resume", cwd=workspace)
    assert resume["note"] == "Next: preserve binary bytes, including NUL."
    check_publication(resume["url"])
    journey.invoke("server", "stop", cwd=workspace)
    resume = journey.invoke("resume", cwd=workspace)
    check_publication(resume["url"])
    before = journey.git(workspace, "status", "--porcelain")
    hint = journey.invoke("hint", "--level", "1", cwd=workspace)
    solution = journey.invoke("solution", "show", cwd=workspace)
    assert hint["assistance_recorded"] and solution["workspace_unchanged"]
    assert before == journey.git(workspace, "status", "--porcelain")
    checkpoint = journey.invoke(
        "checkpoint", "-m", "Practice checkpoint", cwd=workspace
    )
    assert checkpoint["current"] == 0 and journey.progress(workspace) == progress
    manifest = json.loads((journey.pack_root(workspace) / "pack.json").read_text())
    for index, stage in enumerate(manifest["stages"]):
        journey.solution(workspace, stage["id"], profile)
        tested = journey.invoke("test", cwd=workspace)
        assert (
            tested["status"] == "pass"
            and journey.progress(workspace)["current"] == index
        )
        submitted = journey.invoke("submit", cwd=workspace)
        assert submitted["submitted"] and submitted["current"] == index + 1
        assert submitted["run"]["candidate_digest"] == tested["candidate_digest"]
        assert journey.progress(workspace)["completed"] == [
            item["id"] for item in manifest["stages"][: index + 1]
        ]
        for relative in project["learner_paths"]:
            path = workspace / relative
            files = sorted(path.rglob("*")) if path.is_dir() else [path]
            for file in files:
                if file.is_file() and "target" not in file.parts:
                    name = file.relative_to(workspace).as_posix()
                    assert (
                        journey.git(workspace, "show", f"HEAD:{name}")
                        == file.read_bytes()
                    ), name
        assert journey.git(workspace, "diff", "--cached", "--name-only") == b""
        restarted = journey.invoke("status", cwd=workspace)
        assert restarted["current"] == index + 1
    completed = journey.invoke("resume", cwd=workspace)
    assert completed["exercise_complete"] and "url" not in completed
    retest = journey.invoke("test", "--stage", "s01", cwd=workspace)
    assert retest["status"] == "pass" and journey.progress(workspace)["current"] == len(
        manifest["stages"]
    )
    assert journey.invoke("status", cwd=workspace)["reviews"]


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--profile", choices=["python", "rust", "all"], default="all")
    args = parser.parse_args()
    output = args.output or Path(tempfile.mkdtemp(prefix="temper-smoke-"))
    journey = Journey(args.binary, output)
    started = time.monotonic()
    try:
        doctor = journey.invoke("doctor")
        assert doctor["supported"] and doctor["healthy"]
        catalog = journey.invoke("catalog", "list")
        assert {item["id"] for item in catalog["exercises"]} >= {
            "git-loose-objects",
            "binary-cli",
            "redis-server",
        }
        assert all(
            item["qualification"]["status"] == "qualified"
            for item in catalog["exercises"]
        )
        for profile in ["python", "rust"] if args.profile == "all" else [args.profile]:
            for pack in sorted(item["id"] for item in catalog["exercises"]):
                exercise(journey, pack, profile)
    finally:
        journey.close()
    receipt = {
        "schema_version": 1,
        "gate": "release-smoke",
        "status": "pass",
        "binary_sha256": hashlib.sha256(args.binary.read_bytes()).hexdigest(),
        "profile": args.profile,
        "duration_seconds": round(time.monotonic() - started, 3),
        "journeys": [path.name for path in journey.workspaces],
        "evidence": str(output),
    }
    (output / "smoke.json").write_text(json.dumps(receipt, indent=2) + "\n")
    print(json.dumps(receipt))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
