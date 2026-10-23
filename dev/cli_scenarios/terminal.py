"""Actual terminal output at narrow widths and real terminal cancellation."""

from __future__ import annotations

import errno
import fcntl
import os
from pathlib import Path
import pty
import select
import signal
import struct
import termios
import time

from smoke import Journey


def capture(
    journey: Journey,
    workspace: Path,
    args: list[str],
    *,
    width: int = 80,
    color: bool = False,
    interrupt: bool = False,
) -> tuple[int, bytes]:
    pid, descriptor = pty.fork()
    if pid == 0:
        os.chdir(workspace)
        env = journey.env | {"TERM": "xterm-256color", "COLUMNS": str(width)}
        if color:
            env.pop("NO_COLOR", None)
        os.execve(journey.binary, [str(journey.binary), *args], env)
    fcntl.ioctl(descriptor, termios.TIOCSWINSZ, struct.pack("HHHH", 32, width, 0, 0))
    chunks = []
    interrupted = False
    deadline = time.monotonic() + 45
    status = None
    try:
        while time.monotonic() < deadline:
            ready, _, _ = select.select([descriptor], [], [], 0.05)
            if ready:
                try:
                    chunk = os.read(descriptor, 8192)
                except OSError as error:
                    if error.errno == errno.EIO:
                        break
                    raise
                if not chunk:
                    break
                chunks.append(chunk)
            if (
                interrupt
                and not interrupted
                and list((workspace / ".temper/local/runs").glob("*/child.pid"))
            ):
                os.write(descriptor, b"\x03")
                interrupted = True
            ended, result = os.waitpid(pid, os.WNOHANG)
            if ended:
                status = result
                # The PTY may still contain the final diagnostic after exit.
                while select.select([descriptor], [], [], 0)[0]:
                    try:
                        chunk = os.read(descriptor, 8192)
                    except OSError as error:
                        if error.errno == errno.EIO:
                            break
                        raise
                    if not chunk:
                        break
                    chunks.append(chunk)
                break
        else:
            raise AssertionError("PTY command timed out")
        if status is None:
            _, status = os.waitpid(pid, 0)
        if interrupt:
            assert interrupted, "Ctrl-C never sent through the terminal"
        return os.waitstatus_to_exitcode(status), b"".join(chunks)
    finally:
        os.close(descriptor)
        if status is None:
            try:
                os.kill(pid, signal.SIGKILL)
                os.waitpid(pid, 0)
            except ProcessLookupError:
                pass


def terminal(journey: Journey) -> list[str]:
    workspace = journey.start("binary-cli", name="terminal")
    machine = journey.invoke("test", cwd=workspace, expect=1)
    expected = machine["result"]["tests"][0]["diagnostics"][0]["code"].encode()
    for width in [24, 40, 80]:
        code, output = capture(
            journey,
            workspace,
            ["--color", "never", "--progress", "never", "test"],
            width=width,
        )
        assert code == 1 and b"\x1b" not in output and b"Testing:" in output, output
        # Wrapping may split the code but cannot remove diagnostic meaning.
        assert expected in output.replace(b"\r", b"").replace(b"\n", b""), output
        (journey.output / f"terminal-{width}.txt").write_bytes(output)
    journey.invoke(
        "note", "Unicode café λ; control \x1b[31m must stay literal", cwd=workspace
    )
    code, output = capture(
        journey,
        workspace,
        ["--no-open", "--color", "never", "--progress", "never", "resume"],
        width=80,
    )
    assert code == 0 and "café λ".encode() in output and b"\x1b" not in output, output
    journey.solution(workspace, "s01", "python")
    code, output = capture(
        journey,
        workspace,
        ["--color", "always", "--progress", "always", "test"],
        color=True,
    )
    assert code == 0 and b"\x1b[32m" in output and b"6/6" in output, output
    (journey.output / "terminal-color.txt").write_bytes(output)
    from cli_checks import fixture
    from cli_scenarios.supervision import HANG_TESTER, assert_dead

    workspace = journey.start(
        fixture(journey, "pty-interrupt", tester=HANG_TESTER, timeout=120)
    )
    code, output = capture(
        journey, workspace, ["--progress", "always", "submit"], interrupt=True
    )
    assert code in {2, 130} and b"\x1b[2K" in output, output
    for path in (workspace / ".temper/local/runs").glob("*/child.pid"):
        assert_dead(int(path.read_text()))
    assert journey.progress(workspace)["current"] == 0
    (journey.output / "terminal-cancel.txt").write_bytes(output)
    return [
        "pty-width-24",
        "pty-width-40",
        "pty-width-80",
        "no-color",
        "unicode-controls",
        "pretty-success",
        "terminal-ctrl-c",
    ]
