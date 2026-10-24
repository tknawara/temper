#!/usr/bin/env python3
"""Real process, protocol, journal, PTY and observability acceptance scenarios."""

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

from smoke import Journey, ROOT, check_publication


def fixture(
    journey: Journey,
    name: str,
    *,
    build: str | None = None,
    tester: str | None = None,
    timeout: int = 5,
) -> str:
    source = ROOT / "catalog/packs/binary-cli/0.2.0"
    catalog = journey.output / f"catalog-{name}"
    pack = catalog / "pack"
    shutil.copytree(
        source, pack, ignore=shutil.ignore_patterns("target", "__pycache__")
    )
    manifest = json.loads((pack / "pack.json").read_text())
    manifest["id"] = name
    if build is not None:
        (pack / "tools/scenario-build.py").write_text(build)
        manifest["profiles"]["python"]["build"] = [
            "python3",
            "{pack}/tools/scenario-build.py",
            "{workspace}",
            "{artifact}",
        ]
    if tester is not None:
        (pack / "tests/scenario.py").write_text(tester)
        manifest["tester"]["argv"] = [
            "python3",
            "{pack}/tests/scenario.py",
            "--request",
            "{run}/request.json",
            "--result",
            "{run}/result.json",
        ]
    manifest["tester"]["timeout_seconds"] = timeout
    (pack / "pack.json").write_text(json.dumps(manifest, indent=2) + "\n")
    (catalog / "catalog.json").write_text(
        json.dumps({"schema_version": 1, "packs": [{"path": "pack"}]})
    )
    journey.invoke("catalog", "add", str(catalog))
    return name


def protocol(journey: Journey) -> list[str]:
    mutations = {
        "identity": "result['candidate_digest']='sha256:'+'0'*64",
        "empty": "result['tests']=[]",
        "missing": "result['tests'].pop()",
        "duplicate": "result['tests'][-1]=result['tests'][0]",
        "unexpected": "result['tests'][0]['id']='unexpected-case'",
        "stage": "result['tests'][0]['stage_id']='s02'",
        "envelope": "result['schema_version']=99",
        "summary": "result['status']='fail'",
        "unknown-field": "result['unexpected']=True",
        "invalid-span": "result['status']='fail';result['tests'][0]['status']='fail';result['tests'][0]['diagnostics']=[bad]",
        "duplicate-key": "raw=raw.replace('{', '{\"schema_version\":99,', 1)",
    }
    prefix = """import argparse, hashlib, json, pathlib, subprocess, sys
p=argparse.ArgumentParser();p.add_argument('--request');p.add_argument('--result');a=p.parse_args()
subprocess.run([sys.executable,str(pathlib.Path(__file__).with_name('run.py')),'--request',a.request,'--result',a.result],check=True)
result=json.loads(pathlib.Path(a.result).read_text())
bad={"code":"temper::test::invalid-range","severity":"error","title":"Invalid range","explanation":"Deliberately invalid evidence","sources":[{"id":"actual","name":"actual","encoding":"utf8","content":"é","sha256":hashlib.sha256("é".encode()).hexdigest()}],"labels":[{"source_id":"actual","start":1,"end":2,"role":"primary","message":"splits a codepoint"}],"help":["Review bytes"],"lesson":{"stage_id":"s01","anchor":"contract"}}
"""
    for name, mutation in mutations.items():
        code = prefix
        if name == "duplicate-key":
            code += (
                "raw=json.dumps(result)\n"
                + mutation
                + "\npathlib.Path(a.result).write_text(raw)\n"
            )
        else:
            code += (
                mutation + "\npathlib.Path(a.result).write_text(json.dumps(result))\n"
            )
        pack = fixture(journey, f"protocol-{name}", tester=code)
        workspace = journey.start(pack)
        journey.solution(workspace, "s01", "python")
        before = journey.git(workspace, "rev-parse", "HEAD")
        result = journey.invoke("submit", cwd=workspace, expect=2)
        assert result["status"] == "error" and not result["submitted"], result
        assert journey.progress(workspace)["current"] == 0
        assert journey.git(workspace, "rev-parse", "HEAD") == before
        report = result["run"]
        assert "protocol" in report["error_code"], report
    return list(mutations)


def recovery(journey: Journey) -> list[str]:
    covered = []
    for phase in ["prepared", "commit-created", "ref-updated", "state-finalized"]:
        workspace = journey.start("binary-cli", name=f"recovery-{phase}")
        journey.solution(workspace, "s01", "python")
        staged = workspace / "unrelated-staged.txt"
        unstaged = workspace / "unrelated-untracked.txt"
        staged.write_text("preserve staged bytes\n")
        unstaged.write_text("preserve untracked bytes\n")
        journey.git(workspace, "add", "--", staged.name)
        index = journey.git(workspace, "ls-files", "--stage", "--", staged.name)
        initial_count = int(journey.git(workspace, "rev-list", "--count", "HEAD"))
        result = journey.invoke(
            "submit", cwd=workspace, expect=2, extra_env={"TEMPER_FAILPOINT": phase}
        )
        assert result["error"]["code"] == "temper::interrupted", result
        source = workspace / "main.py"
        source.write_bytes(source.read_bytes() + b"\n# edit made after interruption\n")
        status = journey.invoke("status", cwd=workspace)
        expected = 1 if phase in {"ref-updated", "state-finalized"} else 0
        assert status["current"] == expected, (phase, status)
        assert journey.git(workspace, "ls-files", "--stage", "--", staged.name) == index
        assert (
            staged.read_text() == "preserve staged bytes\n"
            and unstaged.read_text() == "preserve untracked bytes\n"
        )
        assert source.read_bytes().endswith(b"# edit made after interruption\n")
        assert (
            int(journey.git(workspace, "rev-list", "--count", "HEAD"))
            == initial_count + expected
        )
        for _ in range(2):
            again = journey.invoke("status", cwd=workspace)
            assert again["current"] == expected
            assert (
                int(journey.git(workspace, "rev-list", "--count", "HEAD"))
                == initial_count + expected
            )
        if expected == 0:
            submitted = journey.invoke("submit", cwd=workspace)
            assert submitted["current"] == 1 and submitted["submitted"]
        else:
            failed = journey.invoke("submit", cwd=workspace, expect=1)
            assert failed["current"] == 1 and not failed["submitted"]
        covered.append(phase)
    return covered


def abrupt_recovery(journey: Journey) -> list[str]:
    covered = []
    for phase in ["prepared", "commit-created", "ref-updated", "state-finalized"]:
        workspace = journey.start("binary-cli", name=f"sigkill-{phase}")
        journey.solution(workspace, "s01", "python")
        before = int(journey.git(workspace, "rev-list", "--count", "HEAD"))
        result = subprocess.run(
            [str(journey.binary), "--json", "submit"],
            cwd=workspace,
            env=journey.env
            | {"TEMPER_FAILPOINT": phase, "TEMPER_FAILPOINT_ACTION": "kill"},
            capture_output=True,
            timeout=30,
        )
        assert result.returncode == -9, (phase, result.stdout, result.stderr)
        expected = 1 if phase in {"ref-updated", "state-finalized"} else 0
        status = journey.invoke("status", cwd=workspace)
        assert status["current"] == expected, (phase, status)
        assert (
            int(journey.git(workspace, "rev-list", "--count", "HEAD"))
            == before + expected
        )
        assert not (workspace / ".git/index.lock").exists()
        assert not (workspace / ".git/HEAD.lock").exists()
        again = journey.invoke("status", cwd=workspace)
        assert again["current"] == expected
        covered.append(f"sigkill-{phase}")
    return covered


BARRIER_BUILD = """import pathlib, shutil, sys, time
source,artifact=map(pathlib.Path,sys.argv[1:]);artifact.mkdir(exist_ok=True)
(artifact/'ready').write_text('ready')
deadline=time.monotonic()+30
while not (artifact/'release').exists():
    if time.monotonic()>deadline: raise SystemExit('barrier timed out')
    time.sleep(.01)
shutil.copy2(source/'main.py',artifact/'main.py')
"""


def stale_inputs(journey: Journey) -> list[str]:
    pack = fixture(journey, "external-edit", build=BARRIER_BUILD)
    for actor in ["source", "head", "index"]:
        workspace = journey.start(pack, name=f"stale-{actor}")
        journey.solution(workspace, "s01", "python")
        command = [str(journey.binary), "--json", "submit"]
        process = subprocess.Popen(
            command,
            cwd=workspace,
            env=journey.env,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        )
        try:
            deadline = time.monotonic() + 20
            marker = None
            while time.monotonic() < deadline:
                matches = list(
                    (workspace / ".temper/local/runs").glob("*/artifact/ready")
                )
                if matches:
                    marker = matches[0]
                    break
                if process.poll() is not None:
                    raise AssertionError(process.communicate())
                time.sleep(0.01)
            assert marker is not None, "build barrier not reached"
            if actor == "source":
                (workspace / "main.py").write_bytes(
                    (workspace / "main.py").read_bytes()
                    + b"\n# concurrent source edit\n"
                )
            elif actor == "head":
                journey.git(
                    workspace, "commit", "--allow-empty", "-m", "external actor"
                )
            else:
                (workspace / "external-index.txt").write_text("external staged bytes\n")
                journey.git(workspace, "add", "external-index.txt")
            expected_head = journey.git(workspace, "rev-parse", "HEAD")
            expected_index = journey.git(workspace, "ls-files", "--stage")
            (marker.parent / "release").write_text("continue")
            stdout, stderr = process.communicate(timeout=30)
            assert process.returncode == 2, (actor, stdout, stderr)
            result = json.loads(stdout)
            assert not result["ok"], result
            assert journey.git(workspace, "rev-parse", "HEAD") == expected_head
            assert journey.git(workspace, "ls-files", "--stage") == expected_index
            assert journey.progress(workspace)["current"] == 0
        finally:
            if process.poll() is None:
                process.kill()
                process.communicate()
    return ["source", "head", "index"]


def integration(journey: Journey) -> list[str]:
    from cli_scenarios.native import native_paths
    from cli_scenarios.supervision import supervision

    covered = (
        native_paths(journey)
        + recovery(journey)
        + abrupt_recovery(journey)
        + stale_inputs(journey)
        + supervision(journey)
    )
    workspace = journey.start("binary-cli", name="server-concurrency")
    command = [str(journey.binary), "--json", "--no-open", "resume"]
    processes = [
        subprocess.Popen(
            command,
            cwd=workspace,
            env=journey.env,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        )
        for _ in range(4)
    ]
    values = []
    for process in processes:
        stdout, stderr = process.communicate(timeout=20)
        assert process.returncode == 0, (stdout, stderr)
        values.append(json.loads(stdout)["data"])
    assert len({value["url"] for value in values}) == 1, values
    check_publication(values[0]["url"])
    return covered + ["concurrent-lesson-start", "private-publication"]


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--binary",
        type=Path,
        default=Path(os.environ.get("TEMPER_BIN", ROOT / "dist/candidate/temper")),
    )
    parser.add_argument("--output", type=Path)
    parser.add_argument(
        "--gate",
        required=True,
        choices=["integration", "correspondence", "protocol", "pty", "observability"],
    )
    args = parser.parse_args()
    output = args.output or Path(tempfile.mkdtemp(prefix=f"temper-{args.gate}-"))
    journey = Journey(args.binary, output)
    started = time.monotonic()
    try:
        journey.invoke("catalog", "list")
        if args.gate == "integration":
            covered = integration(journey)
        elif args.gate == "correspondence":
            covered = (
                recovery(journey) + abrupt_recovery(journey) + stale_inputs(journey)
            )
        elif args.gate == "protocol":
            covered = protocol(journey)
        elif args.gate == "pty":
            from cli_scenarios.terminal import terminal

            covered = terminal(journey)
        else:
            from cli_scenarios.events import events

            covered = events(journey)
    finally:
        journey.close()
    receipt = {
        "schema_version": 1,
        "gate": args.gate,
        "status": "pass",
        "scenarios": covered,
        "binary_sha256": hashlib.sha256(args.binary.read_bytes()).hexdigest(),
        "duration_seconds": round(time.monotonic() - started, 3),
        "evidence": str(output),
    }
    (output / f"{args.gate}.json").write_text(json.dumps(receipt, indent=2) + "\n")
    print(json.dumps(receipt))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
