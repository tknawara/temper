"""Exercise real child groups, cancellation and bounded captured output."""

from __future__ import annotations

import json
from pathlib import Path
import signal
import subprocess
import time

from smoke import Journey, native_path


HANG_TESTER = """import argparse, os, pathlib, subprocess, time
p=argparse.ArgumentParser();p.add_argument('--request');p.add_argument('--result');a=p.parse_args()
child=subprocess.Popen(['sleep','120'])
pathlib.Path(a.result).with_name('scratch.path').write_text(os.environ['TEMPER_BUILD_SCRATCH'])
pathlib.Path(a.result).with_name('child.pid').write_text(str(child.pid))
time.sleep(120)
"""


def running(pid: int) -> bool:
    path = Path(f"/proc/{pid}/stat")
    if not path.exists():
        return False
    try:
        return path.read_text().rsplit(")", 1)[1].split()[0] not in {"Z", "X"}
    except FileNotFoundError:
        return False


def assert_dead(pid: int) -> None:
    deadline = time.monotonic() + 5
    while running(pid) and time.monotonic() < deadline:
        time.sleep(0.01)
    assert not running(pid), f"owned descendant {pid} survived supervisor cleanup"


def author_cancellation(journey: Journey) -> None:
    from cli_checks import fixture

    name = fixture(journey, "author-cancel", tester=HANG_TESTER, timeout=120)
    pack = journey.output / f"catalog-{name}" / "pack"
    evidence = journey.output / "author-cancellation"
    process = subprocess.Popen(
        [
            str(journey.binary),
            "--json",
            "pack",
            "verify",
            str(pack),
            "--out",
            str(evidence),
        ],
        cwd=journey.output,
        env=journey.env,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )
    pid = None
    try:
        deadline = time.monotonic() + 60
        while time.monotonic() < deadline:
            paths = list(evidence.rglob("child.pid"))
            if paths:
                pid = int(paths[0].read_text())
                break
            if process.poll() is not None:
                raise AssertionError(process.communicate())
            time.sleep(0.01)
        assert pid is not None, "author verification did not reach its tester"
        process.send_signal(signal.SIGINT)
        stdout, stderr = process.communicate(timeout=15)
        (journey.output / "author-cancellation.json").write_text(
            json.dumps(
                {
                    "exit": process.returncode,
                    "stdout": stdout.decode(),
                    "stderr": stderr.decode(errors="replace"),
                },
                indent=2,
            )
            + "\n"
        )
        assert process.returncode == 130, (stdout, stderr)
        assert json.loads(stdout)["error"]["code"] == "temper::cancellation"
        assert_dead(pid)
        assert not Path(paths[0].with_name("scratch.path").read_text()).exists()
        assert not (evidence / "qualification.json").exists()
    finally:
        if process.poll() is None:
            process.kill()
            process.communicate()


def supervision(journey: Journey) -> list[str]:
    from cli_checks import fixture

    timeout_pack = fixture(journey, "tester-timeout", tester=HANG_TESTER, timeout=1)
    workspace = journey.start(timeout_pack)
    result = journey.invoke("test", cwd=workspace, expect=2)
    assert result["status"] == "error" and "timeout" in result["error_code"], result
    pid = int((native_path(result["run_dir"]) / "child.pid").read_text())
    assert_dead(pid)
    scratch = native_path(result["run_dir"]) / "scratch.path"
    assert not Path(scratch.read_text()).exists()
    assert journey.progress(workspace)["current"] == 0
    cancel_pack = fixture(journey, "tester-cancel", tester=HANG_TESTER, timeout=120)
    workspace = journey.start(cancel_pack)
    process = subprocess.Popen(
        [str(journey.binary), "--json", "submit"],
        cwd=workspace,
        env=journey.env,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )
    pid = None
    try:
        deadline = time.monotonic() + 20
        while time.monotonic() < deadline:
            paths = list((workspace / ".temper/local/runs").glob("*/child.pid"))
            if paths:
                pid = int(paths[0].read_text())
                break
            if process.poll() is not None:
                raise AssertionError(process.communicate())
            time.sleep(0.01)
        assert pid is not None, "candidate never reached tester readiness"
        process.send_signal(signal.SIGINT)
        stdout, stderr = process.communicate(timeout=15)
        assert process.returncode == 130, (stdout, stderr)
        value = json.loads(stdout)
        assert not value["ok"] and value["data"]["current"] == 0, value
        assert "cancel" in value["data"]["run"]["error_code"], value
        assert_dead(pid)
        assert not Path(paths[0].with_name("scratch.path").read_text()).exists()
        assert journey.progress(workspace)["current"] == 0
    finally:
        if process.poll() is None:
            process.kill()
            process.communicate()
    noisy = """import argparse, pathlib, subprocess, sys
p=argparse.ArgumentParser();p.add_argument('--request');p.add_argument('--result');a=p.parse_args()
sys.stdout.buffer.write(b'x'*(3*1024*1024));sys.stdout.flush()
sys.stderr.buffer.write(b'y'*(3*1024*1024));sys.stderr.flush()
subprocess.run([sys.executable,str(pathlib.Path(__file__).with_name('run.py')),'--request',a.request,'--result',a.result],check=True)
"""
    workspace = journey.start(
        fixture(journey, "bounded-output", tester=noisy, timeout=30)
    )
    result = journey.invoke("test", cwd=workspace, expect=1)
    logs = list(native_path(result["run_dir"]).glob("*.log"))
    assert logs and all(path.stat().st_size <= 1024 * 1024 + 4096 for path in logs)
    events = (native_path(result["run_dir"]) / "events.jsonl").read_text()
    assert "truncat" in events
    author_cancellation(journey)
    return [
        "tester-timeout",
        "owned-descendant-cleanup",
        "ctrl-c-submit",
        "ctrl-c-author-verification",
        "bounded-child-output",
    ]
