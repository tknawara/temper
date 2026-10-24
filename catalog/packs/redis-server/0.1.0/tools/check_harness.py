"""Exercise real hostile processes, result categories, evidence and cleanup."""

import base64
import hashlib
import importlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
from check_lessons import Page
import oracle_check as oracle

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tests"))
harness = importlib.import_module("run")

# These are independent protocol peers, not learner imports or source-text checks.
PEER = r"""
import os, signal, socket, struct, sys, time
mode, pidfile = sys.argv[1:3]
if mode == 'exit':
    print('candidate refused startup', file=sys.stderr)
    sys.exit(2)
if mode == 'quiet':
    time.sleep(30)
if mode == 'flood':
    while True:
        os.write(1, b'x' * 8192)
server = socket.socket()
server.bind(('127.0.0.1', 0))
server.listen()
if mode in ('child', 'exit-child'):
    child = os.fork()
    if not child:
        while True:
            time.sleep(30)
    with open(pidfile, 'w') as output:
        output.write(str(child))
    if mode == 'exit-child':
        os._exit(0)
print('LISTENING 127.0.0.1:' + str(server.getsockname()[1]), flush=True)
while True:
    conn, _ = server.accept()
    if mode == 'reset':
        conn.recv(1)
        conn.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, struct.pack('ii', 1, 0))
        conn.close()
        continue
    if mode == 'slow':
        while True:
            data = b''
            while len(data) < 14:
                chunk = conn.recv(14-len(data))
                if not chunk:
                    break
                data += chunk
            if len(data) != 14:
                break
            time.sleep(0.06)
            conn.sendall(b'+PONG\r\n')
        conn.close()
        continue
    data = b''
    while not data.endswith(b'PING\r\n'):
        chunk = conn.recv(4096)
        if not chunk:
            break
        data += chunk
    if mode in ('hang', 'child'):
        time.sleep(30)
    elif mode == 'eof':
        conn.close()
        continue
    elif mode == 'wrong':
        conn.sendall(b'+NOPE\r\n')
    elif mode == 'malformed':
        conn.sendall(b'$01\r\nx\r\n')
    elif mode == 'huge':
        conn.sendall(b'$999999999\r\n')
    elif mode == 'long-header':
        conn.sendall(b'?' + b'\xff' * 20000 + b'\r\n')
    elif mode == 'noise':
        print('debug output', flush=True)
        conn.sendall(b'+PONG\r\n')
    else:
        conn.sendall(b'+PONG\r\n')
    conn.close()
"""


def evidence(result):
    for test in result["tests"]:
        for diagnostic in test["diagnostics"]:
            assert diagnostic["code"].startswith("temper::redis::"), diagnostic
            lesson = diagnostic["lesson"]
            assert lesson["stage_id"] == test["stage_id"]
            page_path = ROOT / "pages" / (lesson["stage_id"] + ".html")
            page = Page(page_path)
            page.feed(page_path.read_text())
            assert lesson["anchor"] in page.ids
            sources = {}
            for source in diagnostic["sources"]:
                raw = (
                    source["content"].encode()
                    if source["encoding"] == "utf8"
                    else base64.b64decode(source["content"], validate=True)
                )
                assert len(raw) <= 65536
                assert hashlib.sha256(raw).hexdigest() == source["sha256"]
                sources[source["id"]] = raw
            assert sources and diagnostic["labels"]
            for label in diagnostic["labels"]:
                assert (
                    0
                    <= label["start"]
                    <= label["end"]
                    <= len(sources[label["source_id"]])
                )


def native(value):
    return {"unix_bytes": list(os.fsencode(value))}


def dead(pid):
    deadline = time.monotonic() + 2
    while True:
        try:
            state = (
                (Path("/proc") / str(pid) / "stat")
                .read_text()
                .rsplit(")", 1)[1]
                .split()[0]
            )
        except FileNotFoundError:
            return
        if state == "Z":
            return
        assert time.monotonic() < deadline, "owned descendant survived cleanup"
        time.sleep(0.01)


def main():
    with tempfile.TemporaryDirectory(prefix="redis-harness-") as temporary:
        directory = Path(temporary)
        # Exercise opaque OS bytes through JSON and the actual tester process.
        opaque = directory / os.fsdecode(b"native-\xff")
        opaque.mkdir()
        peer = opaque / "peer.py"
        peer.write_text(PEER)
        pidfile = directory / "child.pid"
        request_path, result_path = (
            directory / "request.json",
            directory / "result.json",
        )
        for mode, expected in [
            ("pass", "pass"),
            ("wrong", "fail"),
            ("malformed", "fail"),
            ("huge", "fail"),
            ("long-header", "fail"),
            ("noise", "fail"),
            ("eof", "fail"),
            ("hang", "fail"),
            ("quiet", "fail"),
            ("exit", "fail"),
            ("flood", "fail"),
            ("child", "fail"),
            ("exit-child", "fail"),
            ("missing", "error"),
        ]:
            argv = (
                [sys.executable, str(peer), mode, str(pidfile)]
                if mode != "missing"
                else [str(directory / "absent-executable")]
            )
            request = dict(
                schema_version=1,
                run_id="harness-" + mode,
                pack_digest="author-pack",
                candidate_digest="author-peer",
                stage_ids=["s01"],
                test_ids=["ping"],
                candidate_argv=[native(arg) for arg in argv],
                run_dir=native(opaque),
            )
            request_path.write_text(json.dumps(request))
            result_path.unlink(missing_ok=True)
            started = time.monotonic()
            completed = subprocess.run(
                [
                    sys.executable,
                    str(ROOT / "tests/run.py"),
                    "--request",
                    str(request_path),
                    "--result",
                    str(result_path),
                ],
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                timeout=12,
            )
            assert completed.returncode == 0, (mode, completed.stderr)
            result = json.loads(result_path.read_text())
            assert result["status"] == expected, (mode, result)
            assert time.monotonic() - started < 10
            evidence(result)
            if mode in ("child", "exit-child"):
                dead(int(pidfile.read_text()))
        # A sequence of individually prompt replies still has a total case budget.
        started = time.monotonic()
        try:
            with harness.Candidate(
                [sys.executable, str(peer), "slow", str(pidfile)],
                str(directory),
                case_seconds=0.2,
            ) as candidate:
                connection = candidate.connect()
                for _ in range(20):
                    connection.command(b"PING", expected=harness.PONG)
        except harness.Failure as error:
            assert error.diagnostic["code"] == "temper::redis::case-timeout"
        else:
            raise AssertionError("slow cumulative case escaped its budget")
        assert time.monotonic() - started < 1.5

        def reset_half_close(candidate):
            connection = candidate.connect()
            connection.send(b"*")
            deadline = time.monotonic() + 1
            while True:
                try:
                    if connection.sock.recv(1) == b"":
                        break
                except ConnectionResetError:
                    break
                except TimeoutError:
                    assert time.monotonic() < deadline
            connection.half_close()

        harness.CASES["reset-half-close"] = ("s02", reset_half_close)
        reset_result = harness.observe(
            "reset-half-close",
            [sys.executable, str(peer), "reset", str(pidfile)],
            str(directory),
        )
        assert reset_result["status"] == "fail", reset_result
        assert (
            reset_result["diagnostics"][0]["code"]
            == "temper::redis::connection-shutdown"
        )
        evidence({"tests": [reset_result]})
        del harness.CASES["reset-half-close"]

        # The independent oracle also owns descendants of an exited leader.
        pidfile.unlink(missing_ok=True)
        with oracle.process(
            [sys.executable, str(peer), "exit-child", str(pidfile)], directory
        ) as child:
            deadline = time.monotonic() + 2
            while oracle.exit_status(child) is None:
                assert time.monotonic() < deadline
                time.sleep(0.01)
            assert oracle.exit_status(child) == 0
            child_pid = int(pidfile.read_text())
        dead(child_pid)

        # A tester bug is an infrastructure error, not a learner failure.
        def broken(_):
            raise RuntimeError("injected internal observation failure")

        harness.CASES["internal-error"] = ("s01", broken)
        result = harness.observe(
            "internal-error",
            [sys.executable, str(peer), "pass", str(pidfile)],
            str(directory),
        )
        assert result["status"] == "error", result
        evidence({"tests": [result]})
        del harness.CASES["internal-error"]
    print(
        "redis harness: lifecycle, native paths, failure categories, deadlines and bounded diagnostic evidence passed"
    )


if __name__ == "__main__":
    main()
