"""Compare both final references with an isolated, real Redis RESP2 server."""

from contextlib import contextmanager
from concurrent.futures import ThreadPoolExecutor
import os
from pathlib import Path
import selectors
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]


def request(arguments):
    parts = [b"*" + str(len(arguments)).encode() + b"\r\n"]
    for argument in arguments:
        parts.extend((b"$" + str(len(argument)).encode() + b"\r\n", argument, b"\r\n"))
    return b"".join(parts)


def exact(stream, count):
    result = bytearray()
    while len(result) < count:
        chunk = stream.read(count - len(result))
        if not chunk:
            raise AssertionError("Server closed during a RESP response")
        result.extend(chunk)
    return bytes(result)


def response(stream):
    line = stream.readline(65540)
    if not line.endswith(b"\r\n"):
        raise AssertionError(f"Invalid bounded RESP response header: {line[:120]!r}")
    kind, value = line[:1], line[1:-2]
    if kind == b"$":
        count = int(value)
        if count == -1:
            return (kind, None)
        if not 0 <= count <= 65536:
            raise AssertionError(
                f"Response exceeds the oracle's declared byte budget: {count}"
            )
        payload = exact(stream, count)
        assert exact(stream, 2) == b"\r\n"
        return (kind, payload)
    if kind == b":":
        return (kind, int(value))
    if kind in (b"+", b"-"):
        return (kind, value)
    raise AssertionError(f"Unsupported response type: {kind!r}")


class Connection:
    def __init__(self, endpoint):
        family, address = endpoint
        self.socket = socket.socket(family, socket.SOCK_STREAM)
        try:
            self.socket.settimeout(3)
            self.socket.connect(address)
            self.stream = self.socket.makefile("rb")
        except BaseException:
            self.socket.close()
            raise

    def call(self, *arguments):
        self.socket.sendall(request(arguments))
        return response(self.stream)

    def close(self):
        self.stream.close()
        self.socket.close()

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.close()


def exit_status(child):
    status = os.waitid(os.P_PID, child.pid, os.WEXITED | os.WNOHANG | os.WNOWAIT)
    if status is None:
        return None
    return status.si_status if status.si_code == os.CLD_EXITED else -status.si_status


@contextmanager
def process(arguments, directory, readiness=False):
    child = subprocess.Popen(
        arguments,
        cwd=directory,
        stdout=subprocess.PIPE if readiness else subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        stdin=subprocess.DEVNULL,
        start_new_session=True,
        env=dict(os.environ, PYTHONDONTWRITEBYTECODE="1"),
    )
    try:
        yield child
    finally:
        try:
            os.killpg(child.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        child.wait(timeout=3)
        if child.stdout is not None:
            child.stdout.close()


def candidate_endpoint(child):
    line = bytearray()
    deadline = time.monotonic() + 3
    with selectors.DefaultSelector() as selector:
        selector.register(child.stdout, selectors.EVENT_READ)
        while not line.endswith(b"\n"):
            remaining = deadline - time.monotonic()
            if remaining <= 0 or not selector.select(remaining):
                raise AssertionError("Candidate did not announce a listening socket")
            byte = os.read(child.stdout.fileno(), 1)
            if not byte or len(line) >= 256:
                raise AssertionError(f"Invalid candidate readiness: {bytes(line)!r}")
            line.extend(byte)
    prefix = b"LISTENING 127.0.0.1:"
    assert line.startswith(prefix), line
    port = int(line[len(prefix) : -1])
    assert 1 <= port <= 65535
    return (socket.AF_INET, ("127.0.0.1", port))


def redis_ready(child, address):
    endpoint = (socket.AF_UNIX, str(address))
    deadline = time.monotonic() + 3
    while time.monotonic() < deadline:
        observed_exit = exit_status(child)
        if observed_exit is not None:
            raise AssertionError(f"Redis oracle exited with {observed_exit}")
        try:
            with Connection(endpoint) as connection:
                assert connection.call(b"PING") == (b"+", b"PONG")
            return endpoint
        except (FileNotFoundError, ConnectionRefusedError):
            time.sleep(0.01)
    raise AssertionError("Redis oracle did not become ready")


def transcript(endpoint):
    operations = [
        (b"PING",),
        (b"ECHO", b"\0\xff\r\n"),
        (b"GET", b"missing"),
        (b"SET", b"", b""),
        (b"GET", b""),
        (b"SET", b"binary\0key", b"\xff\0\r\n"),
        (b"GET", b"binary\0key"),
        (b"EXISTS", b"", b"", b"missing"),
        (b"DEL", b"", b"", b"missing"),
        (b"GET", b""),
        (b"INCR", b"counter"),
        (b"INCR", b"counter"),
        (b"GET", b"counter"),
        (b"SET", b"counter", b"-2"),
        (b"INCR", b"counter"),
        (b"SET", b"maximum", b"9223372036854775807"),
        (b"INCR", b"maximum"),
        (b"GET", b"maximum"),
        (b"SET", b"invalid", b"01"),
        (b"INCR", b"invalid"),
        (b"GET", b"invalid"),
    ]
    observed = []
    with Connection(endpoint) as connection:
        for operation in operations:
            reply = connection.call(*operation)
            # This subset deliberately uses simplified error messages, not Redis's prose.
            observed.append((reply[0], b"ERR") if reply[0] == b"-" else reply)
    return observed


def expiry_and_atomicity(endpoint):
    with Connection(endpoint) as connection:
        assert connection.call(b"PTTL", b"absent") == (b":", -2)
        assert connection.call(b"SET", b"persistent", b"data") == (b"+", b"OK")
        assert connection.call(b"PTTL", b"persistent") == (b":", -1)
        assert connection.call(b"SET", b"expires", b"data", b"PX", b"100") == (
            b"+",
            b"OK",
        )
        deadline = time.monotonic() + 3
        while connection.call(b"GET", b"expires") != (b"$", None):
            assert time.monotonic() < deadline, "Expired key remained readable"
            time.sleep(0.01)
        assert connection.call(b"PTTL", b"expires") == (b":", -2)
        assert connection.call(b"SET", b"ttl-counter", b"3", b"PX", b"10000") == (
            b"+",
            b"OK",
        )
        assert connection.call(b"INCR", b"ttl-counter") == (b":", 4)
        remaining = connection.call(b"PTTL", b"ttl-counter")
        assert remaining[0] == b":" and 0 <= remaining[1] <= 10000
        assert connection.call(b"SET", b"ttl-counter", b"5") == (b"+", b"OK")
        assert connection.call(b"PTTL", b"ttl-counter") == (b":", -1)

    def increment(_):
        with Connection(endpoint) as connection:
            return [connection.call(b"INCR", b"parallel")[1] for _ in range(16)]

    with ThreadPoolExecutor(max_workers=4) as executor:
        values = [
            value
            for sequence in executor.map(increment, range(4))
            for value in sequence
        ]
    assert sorted(values) == list(range(1, 65)), values
    with Connection(endpoint) as connection:
        assert connection.call(b"GET", b"parallel") == (b"$", b"64")


def main():
    redis = shutil.which("redis-server")
    if redis is None:
        raise SystemExit(
            "Author qualification requires redis-server; use the pinned Temper tooling container."
        )
    version = subprocess.check_output([redis, "--version"], text=True).strip()
    with tempfile.TemporaryDirectory(prefix="temper-redis-oracle-") as directory:
        work = Path(directory)
        socket_path = work / "redis.sock"
        redis_argv = [
            redis,
            "--bind",
            "127.0.0.1",
            "--port",
            "0",
            "--unixsocket",
            str(socket_path),
            "--save",
            "",
            "--appendonly",
            "no",
            "--loglevel",
            "warning",
        ]
        with process(redis_argv, work) as oracle:
            oracle_endpoint = redis_ready(oracle, socket_path)
            expected = transcript(oracle_endpoint)
            expiry_and_atomicity(oracle_endpoint)
        for profile in ("python", "rust"):
            artifact = work / profile
            subprocess.run(
                [
                    sys.executable,
                    str(ROOT / "tools/build.py"),
                    profile,
                    str(ROOT / "solutions" / profile / "s05"),
                    str(artifact),
                ],
                check=True,
            )
            argv = (
                [sys.executable, str(artifact / "main.py")]
                if profile == "python"
                else [str(artifact / "tinyredis")]
            )
            with process([*argv, "--port", "0"], work, readiness=True) as candidate:
                endpoint = candidate_endpoint(candidate)
                assert transcript(endpoint) == expected, profile
                expiry_and_atomicity(endpoint)
    print(
        f"Both profiles matched {version}: RESP/state transcript, expiry transitions and atomic increments."
    )


if __name__ == "__main__":
    main()
