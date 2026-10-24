"""Black-box argv/stream/exit/filesystem tests; no learner imports."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import selectors
import signal
import subprocess
import tempfile
import time
from diagnostics import Failure, InfrastructureError, equal_bytes, fact, require, source

CASES = {}


def native(value):
    """Decode native JSON without changing the bytes passed to the child."""
    if isinstance(value, str):
        return value
    if (
        not isinstance(value, dict)
        or set(value) != {"unix_bytes"}
        or not isinstance(value["unix_bytes"], list)
        or any(
            type(byte) is not int or not 0 <= byte <= 255
            for byte in value["unix_bytes"]
        )
    ):
        raise ValueError("Invalid native JSON value")
    return os.fsdecode(bytes(value["unix_bytes"]))


def case(stage, identifier):
    def register(fn):
        CASES[identifier] = (stage, fn)
        return fn

    return register


class Candidate:
    def __init__(self, argv, directory):
        self.argv = argv
        self.directory = Path(directory)

    def snapshot(self):
        return {
            p.relative_to(self.directory).as_posix(): (
                "dir" if p.is_dir() else hashlib.sha256(p.read_bytes()).hexdigest()
            )
            for p in self.directory.rglob("*")
        }

    def call(self, args, data=b"", code=0, stdout=b"", stderr=b""):
        before = self.snapshot()
        env = {
            "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
            "HOME": str(self.directory),
            "TMPDIR": str(self.directory),
            "LC_ALL": "C",
            "TZ": "UTC",
            "PYTHONDONTWRITEBYTECODE": "1",
        }
        observed = {"stdout": bytearray(), "stderr": bytearray()}
        deadline = time.monotonic() + 3
        with tempfile.TemporaryFile() as input_file:
            input_file.write(data)
            input_file.seek(0)
            try:
                p = subprocess.Popen(
                    self.argv + args,
                    cwd=self.directory,
                    env=env,
                    stdin=input_file,
                    stdout=subprocess.PIPE,
                    stderr=subprocess.PIPE,
                    start_new_session=True,
                )
            except OSError as e:
                raise InfrastructureError(
                    fact(
                        "launch-error",
                        "The candidate could not be launched",
                        str(e),
                        "runnable artifact",
                        type(e).__name__,
                        "Check the build artifact and executable path; this is an execution error.",
                    )
                )
            try:
                with selectors.DefaultSelector() as sel:
                    sel.register(p.stdout, selectors.EVENT_READ, "stdout")
                    sel.register(p.stderr, selectors.EVENT_READ, "stderr")
                    while sel.get_map():
                        remaining = deadline - time.monotonic()
                        if remaining <= 0:
                            raise InfrastructureError(
                                fact(
                                    "timeout",
                                    "The candidate exceeded its time budget",
                                    "The process or a child kept output streams open past three seconds.",
                                    "finish within 3 seconds",
                                    "deadline exceeded",
                                    "Check EOF handling and loops. The timed-out run cannot establish correctness.",
                                )
                            )
                        for key, _ in sel.select(remaining):
                            chunk = os.read(key.fileobj.fileno(), 8192)
                            if not chunk:
                                sel.unregister(key.fileobj)
                                continue
                            observed[key.data].extend(chunk)
                            if len(observed[key.data]) > 131072:
                                raise InfrastructureError(
                                    fact(
                                        "output-limit",
                                        "The candidate exceeded the output budget",
                                        "Capture was stopped to bound resource use.",
                                        "at most 131072 captured bytes per stream",
                                        f"{key.data} exceeded 131072 bytes",
                                        "Check repeated writes or debug output. The bounded run cannot establish correctness.",
                                    )
                                )
                try:
                    p.wait(timeout=max(0.001, deadline - time.monotonic()))
                except subprocess.TimeoutExpired:
                    raise InfrastructureError(
                        fact(
                            "timeout",
                            "The candidate did not exit",
                            "Output closed but the process kept running.",
                            "finish within 3 seconds",
                            "still running",
                            "Check termination after the command completes.",
                        )
                    )
            finally:
                try:
                    os.killpg(p.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
                p.wait()
                p.stdout.close()
                p.stderr.close()
        actual_out = bytes(observed["stdout"])
        actual_err = bytes(observed["stderr"])
        if p.returncode != code:
            d = fact(
                "exit-status",
                "Unexpected exit status",
                f"Arguments: {args!r}. Captured stderr excerpt: {actual_err[:160]!r}.",
                code,
                p.returncode,
                "Use status 0 for success, 2 for usage errors, and the current stage's specified status for malformed data.",
            )
            d["sources"].append(
                source("stderr", "Captured stderr excerpt", actual_err[:160])
            )
            raise Failure(d)
        equal_bytes(
            actual_out,
            stdout,
            "stdout differs from the byte contract",
            "Use binary output and emit only the complete valid result. Preserve NULs, CRLF, and the final byte.",
        )
        equal_bytes(
            actual_err,
            stderr,
            "stderr differs from the byte contract",
            "Keep success silent on stderr and use the exact specified error message on rejection.",
        )
        after = self.snapshot()
        require(
            before == after,
            "filesystem-effects",
            "The command changed the working directory",
            before,
            after,
            "Use inherited streams; this command has no filesystem output.",
        )


@case("s01", "copy-basic")
def copy_basic(c):
    for payload in (b"hello", b"hello\n", b"  x\t\n"):
        c.call(["copy"], payload, stdout=payload)


@case("s01", "copy-binary")
def copy_binary(c):
    payload = b"\0\xff\x80\r\n" + bytes(range(256)) + b"Z"
    c.call(["copy"], payload, stdout=payload)


@case("s01", "copy-empty")
def copy_empty(c):
    c.call(["copy"])


@case("s01", "copy-boundary")
def copy_boundary(c):
    payload = bytes(range(256)) * 256 + b"X"
    c.call(["copy"], payload, stdout=payload)


@case("s01", "copy-usage")
def copy_usage(c):
    for args in ([], ["unknown"], ["copy", "extra"], [b"\xff"], ["copy", b"\xff"]):
        c.call(args, b"ignored\0", 2, stderr=b"bytepipe: usage\n")


@case("s01", "copy-effects")
def copy_effects(c):
    (c.directory / "keep.bin").write_bytes(b"keep\0\xff")
    c.call(["copy"], b"bytes", stdout=b"bytes")
    c.call(["unknown"], b"", 2, stderr=b"bytepipe: usage\n")


@case("s02", "frame-basic")
def frame_basic(c):
    c.call(["unframe"], b"\x00\x03ABC", stdout=b"ABC")


@case("s02", "frame-empty")
def frame_empty(c):
    c.call(["unframe"], b"\x00\x00")


@case("s02", "frame-binary")
def frame_binary(c):
    c.call(["unframe"], b"\x00\x05A\x00\xff\r\n", stdout=b"A\x00\xff\r\n")
    c.call(["unframe"], b"\x00\x02\xc3\xa9", stdout=b"\xc3\xa9")


@case("s02", "frame-max")
def frame_max(c):
    payload = bytes(range(256)) * 255 + bytes(range(255))
    c.call(["unframe"], b"\xff\xff" + payload, stdout=payload)


@case("s02", "frame-short-header")
def frame_short_header(c):
    for payload in (b"", b"\x00", b"\xff"):
        c.call(["unframe"], payload, 1, stderr=b"bytepipe: invalid frame\n")


@case("s02", "frame-truncated")
def frame_truncated(c):
    for raw in (b"\x00\x03AB", b"\x00\x01", b"\xff\xffx"):
        c.call(["unframe"], raw, 1, stderr=b"bytepipe: invalid frame\n")


@case("s02", "frame-trailing")
def frame_trailing(c):
    for raw in (b"\x00\x01AB", b"\x00\x00x", b"\x00\x01A\x00\x00"):
        c.call(["unframe"], raw, 1, stderr=b"bytepipe: invalid frame\n")


@case("s02", "frame-big-endian")
def frame_big_endian(c):
    for raw, payload in (
        (b"\x00\x01Z", b"Z"),
        (b"\x01\x00" + b"X" * 256, b"X" * 256),
        (b"\x01\x02" + b"Y" * 258, b"Y" * 258),
    ):
        c.call(["unframe"], raw, stdout=payload)


@case("s02", "frame-usage")
def frame_usage(c):
    (c.directory / "keep.bin").write_bytes(b"unchanged")
    c.call(["unframe", "extra"], b"\x00\x00", 2, stderr=b"bytepipe: usage\n")
    c.call(["unframe"], b"\x00", 1, stderr=b"bytepipe: invalid frame\n")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--request", required=True)
    parser.add_argument("--result", required=True)
    args = parser.parse_args()
    request = json.loads(Path(args.request).read_text())
    request["run_dir"] = native(request["run_dir"])
    request["candidate_argv"] = [
        native(argument) for argument in request["candidate_argv"]
    ]
    started = time.monotonic()
    selected = request["test_ids"]
    if (
        not selected
        or len(set(selected)) != len(selected)
        or any(t not in CASES for t in selected)
    ):
        raise SystemExit("Invalid test selection")
    results = []
    for identifier in selected:
        stage, fn = CASES[identifier]
        if stage not in request["stage_ids"]:
            raise SystemExit("Stage identity mismatch")
        with tempfile.TemporaryDirectory(
            prefix="case-", dir=request["run_dir"]
        ) as directory:
            try:
                fn(Candidate(request["candidate_argv"], directory))
                status, message, diagnostics = "pass", "", []
            except Failure as error:
                error.diagnostic["lesson"]["stage_id"] = stage
                status = "error" if isinstance(error, InfrastructureError) else "fail"
                message, diagnostics = str(error), [error.diagnostic]
            except Exception as error:
                diagnostic = fact(
                    "tester-error",
                    "The tester could not complete an observation",
                    f"{type(error).__name__}: {error}",
                    "valid observation",
                    "tester exception",
                    "Repair or report the harness; this is not a learner-code assertion.",
                )
                diagnostic["lesson"]["stage_id"] = stage
                status, message, diagnostics = (
                    "error",
                    diagnostic["title"],
                    [diagnostic],
                )
        results.append(
            dict(
                id=identifier,
                stage_id=stage,
                status=status,
                message=message,
                diagnostics=diagnostics,
            )
        )
    overall = (
        "error"
        if any(t["status"] == "error" for t in results)
        else "fail"
        if any(t["status"] == "fail" for t in results)
        else "pass"
    )
    result = dict(
        schema_version=1,
        run_id=request["run_id"],
        pack_digest=request["pack_digest"],
        candidate_digest=request["candidate_digest"],
        stage_ids=request["stage_ids"],
        status=overall,
        tests=results,
        duration_ms=round((time.monotonic() - started) * 1000),
    )
    Path(args.result).write_text(json.dumps(result, indent=2) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
