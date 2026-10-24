"""Bounded black-box RESP observations; candidate code is never imported."""

import argparse
from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path
import select
import re
import selectors
import signal
import socket
import subprocess
import tempfile
import threading
import time

from diagnostics import Failure, InfrastructureError, equal_bytes, fact, require, source

CASES = {}
PONG = b"+PONG\r\n"
OK = b"+OK\r\n"
NIL = b"$-1\r\n"
PROTOCOL = b"-ERR protocol error\r\n"
ARITY = b"-ERR wrong number of arguments\r\n"
INTEGER_ERROR = b"-ERR value is not an integer or out of range\r\n"
EXPIRE_ERROR = b"-ERR invalid expire time\r\n"
CASE_SECONDS = 5.0


def exit_status(child):
    """Observe exit without releasing the PID before owned-group cleanup."""
    status = os.waitid(os.P_PID, child.pid, os.WEXITED | os.WNOHANG | os.WNOWAIT)
    if status is None:
        return None
    return status.si_status if status.si_code == os.CLD_EXITED else -status.si_status


def native(value):
    if isinstance(value, str):
        return value
    if (
        not isinstance(value, dict)
        or set(value) != {"unix_bytes"}
        or not isinstance(value["unix_bytes"], list)
        or any(type(b) is not int or not 0 <= b <= 255 for b in value["unix_bytes"])
    ):
        raise ValueError("Invalid native JSON value")
    return os.fsdecode(bytes(value["unix_bytes"]))


def case(stage, identifier):
    def register(fn):
        CASES[identifier] = (stage, fn)
        return fn

    return register


def fail(code, expected, actual, help_text):
    raise Failure(
        fact(
            code,
            "Server contract violation: " + code,
            "Observed while exercising the candidate over TCP.",
            expected,
            actual,
            help_text,
        )
    )


def frame(*args):
    return b"*" + str(len(args)).encode() + b"\r\n" + b"".join(bulk(a) for a in args)


def bulk(value):
    return b"$" + str(len(value)).encode() + b"\r\n" + value + b"\r\n"


def integer(value):
    return b":" + str(value).encode() + b"\r\n"


class Connection:
    def __init__(self, server, sock):
        self.server, self.sock, self.buffer = server, sock, bytearray()
        sock.settimeout(0.05)

    def send(self, data):
        deadline = self.server.operation_deadline()
        view = memoryview(data)
        while view:
            self.server.pump()
            if time.monotonic() >= deadline:
                fail(
                    "send-timeout",
                    "consume request within 2 seconds",
                    len(view),
                    "Read incoming bytes without waiting for a second client.",
                )
            try:
                n = self.sock.send(view)
                if not n:
                    fail(
                        "connection-closed",
                        "open request stream",
                        "zero-byte send",
                        "Keep valid connections usable.",
                    )
                view = view[n:]
            except socket.timeout:
                continue
            except OSError as error:
                fail(
                    "connection-write",
                    "accept request bytes",
                    str(error),
                    "Do not close a valid client prematurely.",
                )

    def receive(self, deadline):
        while True:
            self.server.pump()
            if time.monotonic() >= deadline:
                fail(
                    "response-timeout",
                    "reply within 2 seconds",
                    bytes(self.buffer[:128]),
                    "Parse complete frames and avoid blocking other clients.",
                )
            try:
                chunk = self.sock.recv(8192)
                if not chunk:
                    fail(
                        "response-eof",
                        "complete RESP reply",
                        bytes(self.buffer[:128]),
                        "Write one complete response before closing.",
                    )
                self.buffer.extend(chunk)
                if len(self.buffer) > 131072:
                    fail(
                        "response-limit",
                        "bounded RESP reply",
                        len(self.buffer),
                        "Emit exactly one reply per command.",
                    )
                return
            except socket.timeout:
                continue
            except OSError as error:
                fail(
                    "connection-read",
                    "complete RESP reply",
                    str(error),
                    "Preserve the client connection until its replies are written.",
                )

    def reply(self):
        deadline = self.server.operation_deadline()
        while b"\r\n" not in self.buffer:
            self.receive(deadline)
        end = self.buffer.index(b"\r\n") + 2
        header = bytes(self.buffer[:end])
        if header[:1] == b"$":
            if len(header) > 10:
                fail(
                    "reply-length",
                    "bulk length <= 65536",
                    header[:128],
                    "Bound reply lengths before reading payload bytes.",
                )
            if not re.fullmatch(rb"\$(?:-1|0|[1-9][0-9]*)\r\n", header):
                fail(
                    "reply-framing",
                    "canonical bulk header",
                    header,
                    "Use RESP2 lengths in bytes.",
                )
            size = int(header[1:-2])
            if size > 65536:
                fail(
                    "reply-length",
                    "bulk length <= 65536",
                    size,
                    "Do not invent a larger payload length.",
                )
            if size >= 0:
                end += size + 2
                while len(self.buffer) < end:
                    self.receive(deadline)
                equal_bytes(
                    bytes(self.buffer[end - 2 : end]),
                    b"\r\n",
                    "Bulk terminator differs",
                    "Terminate bulk bytes with CRLF.",
                )
        elif header[:1] == b":":
            if not re.fullmatch(rb":(?:0|-?[1-9][0-9]*)\r\n", header):
                fail(
                    "reply-framing",
                    "canonical integer",
                    header,
                    "Encode integer replies as signed decimal RESP integers.",
                )
            if len(header) > 23 or not -(2**63) <= int(header[1:-2]) < 2**63:
                fail(
                    "reply-integer",
                    "signed 64-bit integer",
                    header[:128],
                    "Return integers within the documented signed range.",
                )
        elif header[:1] not in (b"+", b"-"):
            fail(
                "reply-framing",
                "RESP simple, error, bulk, or integer reply",
                header,
                "Use RESP2 reply framing, not inline text.",
            )
        result = bytes(self.buffer[:end])
        del self.buffer[:end]
        return result

    def expect(self, expected):
        equal_bytes(
            self.reply(),
            expected,
            "RESP reply differs from the command contract",
            "Preserve opaque bytes, reply type, and exact error framing.",
        )

    def command(self, *args, expected):
        self.send(frame(*args))
        self.expect(expected)

    def half_close(self):
        try:
            self.sock.shutdown(socket.SHUT_WR)
        except OSError as error:
            fail(
                "connection-shutdown",
                "accept EOF after the incomplete frame",
                str(error),
                "Keep the client open until its input has ended.",
            )

    def closed(self):
        require(
            not self.buffer,
            "extra-reply",
            "Unexpected bytes after reply",
            b"",
            bytes(self.buffer),
            "Emit only the required protocol error before closing.",
        )
        deadline = self.server.operation_deadline()
        while time.monotonic() < deadline:
            self.server.pump()
            try:
                data = self.sock.recv(8192)
                equal_bytes(
                    data,
                    b"",
                    "Protocol rejection did not close cleanly",
                    "Close only this malformed client without additional output.",
                )
                return
            except socket.timeout:
                continue
            except ConnectionResetError:
                return
        fail(
            "close-timeout",
            "close malformed client",
            "connection remains open",
            "Close the client after a protocol error or incomplete EOF.",
        )


class Candidate:
    """One process group and OS-assigned listening port for each case."""

    def __init__(self, argv, directory, case_seconds=CASE_SECONDS):
        self.argv, self.directory = argv, directory
        self.process = None
        self.selector = selectors.DefaultSelector()
        self.lock = threading.Lock()
        self.output = {"stdout": bytearray(), "stderr": bytearray()}
        self.connections = []
        self.deadline = time.monotonic() + case_seconds

    def operation_deadline(self, seconds=2):
        now = time.monotonic()
        if now >= self.deadline:
            fail(
                "case-timeout",
                "finish the bounded case",
                "case deadline exceeded",
                "Respond promptly to each request; slow responses accumulate across a case.",
            )
        return min(self.deadline, now + seconds)

    def __enter__(self):
        try:
            try:
                self.process = subprocess.Popen(
                    self.argv + ["--port", "0"],
                    cwd=self.directory,
                    stdin=subprocess.DEVNULL,
                    stdout=subprocess.PIPE,
                    stderr=subprocess.PIPE,
                    start_new_session=True,
                    env={**os.environ, "PYTHONDONTWRITEBYTECODE": "1"},
                )
            except OSError as error:
                raise InfrastructureError(
                    fact(
                        "launch-error",
                        "Candidate could not be launched",
                        str(error),
                        "runnable artifact",
                        type(error).__name__,
                        "Check executable and artifact paths.",
                    )
                )
            for name in self.output:
                stream = getattr(self.process, name)
                os.set_blocking(stream.fileno(), False)
                self.selector.register(stream, selectors.EVENT_READ, name)
            deadline = self.operation_deadline(3)
            while b"\n" not in self.output["stdout"]:
                self.pump()
                observed_exit = exit_status(self.process)
                if observed_exit is not None or time.monotonic() >= deadline:
                    diagnostic = fact(
                        "readiness",
                        "Server did not announce readiness",
                        "A launched candidate must bind loopback port zero and flush its actual port.",
                        "LISTENING 127.0.0.1:<port> within 3 seconds",
                        {
                            "exit": observed_exit,
                            "stdout": repr(bytes(self.output["stdout"][:256])),
                        },
                        "Bind before announcing readiness, flush stdout, and keep serving.",
                    )
                    diagnostic["sources"].append(
                        source(
                            "stderr",
                            "Captured server stderr",
                            bytes(self.output["stderr"][:1024]),
                        )
                    )
                    raise Failure(diagnostic)
                time.sleep(0.005)
            line = bytes(self.output["stdout"])
            match = re.fullmatch(rb"LISTENING 127\.0\.0\.1:([1-9][0-9]{0,4})\n", line)
            require(
                match is not None,
                "readiness-format",
                "Invalid readiness handshake",
                "one loopback LISTENING line",
                repr(line),
                "Flush exactly the documented readiness line.",
            )
            self.port = int(match[1])
            require(
                self.port <= 65535,
                "readiness-port",
                "Invalid listening port",
                "1..65535",
                self.port,
                "Report the actual OS-assigned port.",
            )
            self.readiness = line
            return self
        except BaseException:
            self.close()
            raise

    def pump(self):
        self.operation_deadline()
        with self.lock:
            # A fixed number of reads prevents a noisy writer starving the deadline.
            for key, _ in self.selector.select(0):
                try:
                    data = os.read(key.fileobj.fileno(), 8192)
                except BlockingIOError:
                    continue
                if not data:
                    self.selector.unregister(key.fileobj)
                    continue
                self.output[key.data].extend(data)
                if len(self.output[key.data]) > 65536:
                    fail(
                        "output-limit",
                        "at most 65536 captured bytes per stream",
                        key.data,
                        "Do not flood stdout or stderr; only stdout readiness is part of the protocol.",
                    )
            if hasattr(self, "readiness"):
                equal_bytes(
                    bytes(self.output["stdout"]),
                    self.readiness,
                    "Unexpected server stdout",
                    "After readiness, send replies over client sockets only.",
                )

    def connect(self):
        self.pump()
        try:
            remaining = self.operation_deadline() - time.monotonic()
            sock = socket.create_connection(
                ("127.0.0.1", self.port), timeout=max(0.001, remaining)
            )
        except OSError as error:
            fail(
                "connect",
                "accept loopback connection",
                str(error),
                "Keep listening on the announced port.",
            )
        connection = Connection(self, sock)
        self.connections.append(connection)
        return connection

    def close(self):
        for connection in self.connections:
            connection.sock.close()
        if self.process is not None:
            try:
                os.killpg(self.process.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            self.process.wait(timeout=1)
            self.process.stdout.close()
            self.process.stderr.close()
            self.process = None
        self.selector.close()

    def __exit__(self, kind, value, traceback):
        try:
            if kind is None:
                self.pump()
                sockets = []
                for connection in self.connections:
                    equal_bytes(
                        bytes(connection.buffer),
                        b"",
                        "Unsolicited response bytes remain",
                        "Emit exactly one reply per request.",
                    )
                    if connection.sock.fileno() >= 0:
                        sockets.append(connection.sock)
                if sockets:
                    readable, _, _ = select.select(sockets, [], [], 0.02)
                    for sock in readable:
                        try:
                            extra = sock.recv(8192)
                        except (ConnectionResetError, socket.timeout):
                            continue
                        equal_bytes(
                            extra,
                            b"",
                            "Unsolicited response bytes arrived",
                            "Emit exactly one reply per request.",
                        )
                self.pump()
        finally:
            self.close()


@case("s01", "ping")
def ping(c):
    c.connect().command(b"PING", expected=PONG)


@case("s01", "ping-case")
def ping_case(c):
    for name in (b"ping", b"PiNg"):
        conn = c.connect()
        conn.command(name, expected=PONG)
        conn.sock.close()


@case("s01", "reconnect")
def reconnect(c):
    for _ in range(5):
        conn = c.connect()
        conn.command(b"PING", expected=PONG)
        conn.sock.close()


@case("s02", "echo-binary")
def echo_binary(c):
    conn = c.connect()
    for value in (b"", b"\x00\xff\x80\r\nhello", bytes(range(256)) * 256):
        conn.command(b"eChO", value, expected=bulk(value))


@case("s02", "fragmented")
def fragmented(c):
    conn = c.connect()
    request = frame(b"ECHO", b"a\x00\r\n\xffz")
    for byte in request:
        conn.send(bytes([byte]))
        time.sleep(0.001)
    conn.expect(bulk(b"a\x00\r\n\xffz"))
    conn.command(b"PING", expected=PONG)


@case("s02", "pipeline")
def pipeline(c):
    conn = c.connect()
    conn.send(
        frame(b"PING") + frame(b"ECHO", b"") + frame(b"ECHO", b"next") + frame(b"PING")
    )
    for expected in (PONG, bulk(b""), bulk(b"next"), PONG):
        conn.expect(expected)
    conn.command(b"ECHO", b"last", expected=bulk(b"last"))


@case("s02", "protocol-errors")
def protocol_errors(c):
    bad = [
        b"PING\r\n",
        b"*0\r\n",
        b"*-1\r\n",
        b"*17\r\n",
        b"*01\r\n",
        b"*+1\r\n",
        b"*1\r\n$-1\r\n",
        b"*1\r\n$65537\r\n",
        b"*1\r\n$04\r\nPING\r\n",
        b"*1\r\n*1\r\n",
        b"*1\r\n+PING\r\n",
        b"*1\r\n$4\r\nPINGxx",
        b"*1\n",
    ]
    for request in bad:
        conn = c.connect()
        conn.send(request)
        conn.expect(PROTOCOL)
        conn.closed()
    for request in (b"*1\r\n$4\r\nPI", b"*2\r\n$4\r\nECHO\r\n$3\r\nx"):
        conn = c.connect()
        conn.send(request)
        conn.half_close()
        conn.closed()
    c.connect().command(b"PING", expected=PONG)


@case("s02", "command-errors")
def command_errors(c):
    conn = c.connect()
    for args, expected in [
        ((b"unknown",), b"-ERR unknown command\r\n"),
        ((b"",), b"-ERR unknown command\r\n"),
        ((b"PING", b"x"), ARITY),
        ((b"ECHO",), ARITY),
        ((b"ECHO", b"a", b"b"), ARITY),
    ]:
        conn.command(*args, expected=expected)
        conn.command(b"PING", expected=PONG)


@case("s03", "set-get")
def set_get(c):
    conn = c.connect()
    conn.command(b"sEt", b"key", b"value", expected=OK)
    conn.command(b"gEt", b"key", expected=bulk(b"value"))
    for args in [
        (b"SET", b"key"),
        (b"GET",),
        (b"GET", b"key", b"extra"),
        (b"DEL",),
        (b"EXISTS",),
    ]:
        conn.command(*args, expected=ARITY)


@case("s03", "binary-store")
def binary_store(c):
    conn = c.connect()
    for key, value in [
        (b"", b""),
        (b"\xff\x00\r\n", bytes(range(256))),
        (b"Key", b"A"),
        (b"key", b"B"),
    ]:
        conn.command(b"SET", key, value, expected=OK)
        conn.command(b"GET", key, expected=bulk(value))
    conn.command(b"GET", b"Key", expected=bulk(b"A"))


@case("s03", "overwrite")
def overwrite(c):
    conn = c.connect()
    for value in (b"first", b"", b"last"):
        conn.command(b"SET", b"k", value, expected=OK)
        conn.command(b"GET", b"k", expected=bulk(value))


@case("s03", "missing")
def missing(c):
    conn = c.connect()
    conn.command(b"GET", b"absent", expected=NIL)
    conn.command(b"DEL", b"absent", expected=integer(0))
    conn.command(b"EXISTS", b"absent", expected=integer(0))


@case("s03", "delete-count")
def delete_count(c):
    conn = c.connect()
    for key in (b"a", b"b"):
        conn.command(b"SET", key, b"x", expected=OK)
    conn.command(b"DEL", b"a", b"a", b"missing", b"b", expected=integer(2))
    conn.command(b"GET", b"a", expected=NIL)
    conn.command(b"DEL", b"b", expected=integer(0))


@case("s03", "exists-count")
def exists_count(c):
    conn = c.connect()
    conn.command(b"SET", b"a", b"", expected=OK)
    conn.command(b"EXISTS", b"a", b"a", b"missing", expected=integer(2))
    conn.command(b"GET", b"a", expected=bulk(b""))


@case("s03", "shared-state")
def shared_state(c):
    first = c.connect()
    first.command(b"SET", b"shared", b"persist", expected=OK)
    first.sock.close()
    second = c.connect()
    second.command(b"GET", b"shared", expected=bulk(b"persist"))
    second.command(b"DEL", b"shared", expected=integer(1))
    second.sock.close()
    c.connect().command(b"GET", b"shared", expected=NIL)


@case("s04", "idle-client")
def idle_client(c):
    idle = c.connect()
    partial = c.connect()
    partial.send(b"*2\r\n$4\r\nECHO\r\n$10\r\na")
    active = c.connect()
    active.command(b"PING", expected=PONG)
    partial.send(b"bcdefghij\r\n")
    partial.expect(bulk(b"abcdefghij"))
    idle.command(b"PING", expected=PONG)


@case("s04", "parallel-clients")
def parallel_clients(c):
    connections = [c.connect() for _ in range(8)]
    barrier = threading.Barrier(8, timeout=3)

    def work(pair):
        i, conn = pair
        key = str(i).encode()
        barrier.wait()
        for _ in range(8):
            conn.command(b"SET", key, key, expected=OK)
            conn.command(b"GET", key, expected=bulk(key))

    with ThreadPoolExecutor(max_workers=8) as pool:
        list(pool.map(work, enumerate(connections)))


@case("s04", "incr")
def incr(c):
    conn = c.connect()
    conn.command(b"INCR", b"n", expected=integer(1))
    conn.command(b"incr", b"n", expected=integer(2))
    conn.command(b"GET", b"n", expected=bulk(b"2"))
    for value in (b"-2", b"0", b"9223372036854775806", b"-9223372036854775808"):
        conn.command(b"SET", b"n", value, expected=OK)
        conn.command(b"INCR", b"n", expected=integer(int(value) + 1))
        conn.command(b"GET", b"n", expected=bulk(str(int(value) + 1).encode()))
    conn.command(b"INCR", expected=ARITY)
    conn.command(b"INCR", b"n", b"extra", expected=ARITY)


@case("s04", "incr-errors")
def incr_errors(c):
    conn = c.connect()
    for value in (
        b"9223372036854775807",
        b"9223372036854775808",
        b"-9223372036854775809",
        b"",
        b"+1",
        b"01",
        b"-0",
        b" 1",
        b"1\n",
        b"1.0",
        b"\xff",
    ):
        conn.command(b"SET", b"n", value, expected=OK)
        conn.command(b"INCR", b"n", expected=INTEGER_ERROR)
        conn.command(b"GET", b"n", expected=bulk(value))


@case("s04", "incr-atomic")
def incr_atomic(c):
    connections = [c.connect() for _ in range(8)]
    barrier = threading.Barrier(8, timeout=3)

    def work(conn):
        barrier.wait()
        values = []
        for _ in range(40):
            conn.send(frame(b"INCR", b"counter"))
            reply = conn.reply()
            require(
                reply.startswith(b":"),
                "increment-type",
                "INCR must return an integer",
                "integer",
                repr(reply),
                "Increment atomically and return the committed value.",
            )
            values.append(int(reply[1:-2]))
        return values

    with ThreadPoolExecutor(max_workers=8) as pool:
        values = [v for group in pool.map(work, connections) for v in group]
    require(
        sorted(values) == list(range(1, 321)),
        "atomic-increment",
        "Concurrent increments were lost or duplicated",
        list(range(1, 321)),
        sorted(values),
        "Perform read, integer validation, increment and write under one shared lock.",
    )
    connections[0].command(b"GET", b"counter", expected=bulk(b"320"))


def wait_absent(conn, key, timeout=3):
    deadline = time.monotonic() + timeout
    while True:
        conn.send(frame(b"GET", key))
        reply = conn.reply()
        if reply == NIL:
            return
        if time.monotonic() >= deadline:
            equal_bytes(
                reply,
                NIL,
                "Value survived its expiration deadline",
                "Use a monotonic deadline and remove expired entries before reading.",
            )
        time.sleep(0.01)


def ttl(conn, key):
    conn.send(frame(b"PTTL", key))
    reply = conn.reply()
    require(
        reply.startswith(b":"),
        "pttl-type",
        "PTTL must return an integer",
        "integer",
        repr(reply),
        "Return -2, -1, or remaining whole milliseconds.",
    )
    return int(reply[1:-2])


@case("s05", "expiry")
def expiry(c):
    conn = c.connect()
    conn.command(b"SET", b"k", b"value", b"PX", b"300", expected=OK)
    conn.command(b"GET", b"k", expected=bulk(b"value"))
    wait_absent(conn, b"k")
    conn.command(b"GET", b"k", expected=NIL)
    # Observe each command's expiry lookup independently, without GET removing its key first.
    for command, expected in [
        (b"EXISTS", integer(0)),
        (b"DEL", integer(0)),
        (b"INCR", integer(1)),
    ]:
        conn.command(b"SET", b"expiring", b"9", b"PX", b"60", expected=OK)
        deadline = time.monotonic() + 0.12
        while time.monotonic() < deadline:
            time.sleep(min(0.01, max(0, deadline - time.monotonic())))
        conn.command(command, b"expiring", expected=expected)


@case("s05", "pttl")
def pttl(c):
    conn = c.connect()
    conn.command(b"PTTL", b"missing", expected=integer(-2))
    conn.command(b"SET", b"p", b"v", expected=OK)
    conn.command(b"pttl", b"p", expected=integer(-1))
    conn.command(b"SET", b"k", b"v", b"pX", b"600", expected=OK)
    first = ttl(conn, b"k")
    require(
        0 <= first <= 600,
        "ttl-range",
        "TTL is outside the duration",
        "0..600",
        first,
        "Return remaining whole milliseconds, rounded down.",
    )
    deadline = time.monotonic() + 3
    previous = first
    while True:
        current = ttl(conn, b"k")
        if current == -2:
            break
        require(
            0 <= current <= previous,
            "ttl-monotonic",
            "TTL increased or became persistent",
            f"0..{previous}",
            current,
            "Measure one monotonic expiration deadline.",
        )
        if time.monotonic() >= deadline:
            fail(
                "ttl-expiry",
                "-2 after deadline",
                current,
                "Treat now >= deadline as absent.",
            )
        previous = current
        time.sleep(0.01)
    conn.command(b"PTTL", expected=ARITY)
    conn.command(b"PTTL", b"k", b"x", expected=ARITY)


@case("s05", "overwrite-ttl")
def overwrite_ttl(c):
    conn = c.connect()
    conn.command(b"SET", b"k", b"old", b"PX", b"200", expected=OK)
    conn.command(b"SET", b"k", b"new", expected=OK)
    conn.command(b"PTTL", b"k", expected=integer(-1))
    conn.command(b"SET", b"clock", b"wait", b"PX", b"300", expected=OK)
    wait_absent(conn, b"clock")
    conn.command(b"GET", b"k", expected=bulk(b"new"))
    conn.command(b"SET", b"k", b"old", b"PX", b"100", expected=OK)
    conn.command(b"SET", b"k", b"reset", b"PX", b"1200", expected=OK)
    remaining = ttl(conn, b"k")
    require(
        300 < remaining <= 1200,
        "ttl-reset",
        "SET PX did not replace the deadline",
        "301..1200",
        remaining,
        "A successful SET PX establishes a fresh deadline.",
    )
    wait_absent(conn, b"k")


@case("s05", "incr-ttl")
def incr_ttl(c):
    conn = c.connect()
    conn.command(b"SET", b"n", b"4", b"PX", b"500", expected=OK)
    before = ttl(conn, b"n")
    conn.command(b"INCR", b"n", expected=integer(5))
    after = ttl(conn, b"n")
    require(
        0 <= after <= before,
        "incr-preserve-ttl",
        "INCR discarded or reset expiration",
        f"0..{before}",
        after,
        "Keep the existing deadline when updating the integer.",
    )
    wait_absent(conn, b"n")
    conn.command(b"INCR", b"n", expected=integer(1))
    conn.command(b"PTTL", b"n", expected=integer(-1))


@case("s05", "expiry-errors")
def expiry_errors(c):
    conn = c.connect()
    conn.command(b"SET", b"k", b"keep", expected=OK)
    for duration in (
        b"0",
        b"-1",
        b"+1",
        b"01",
        b"",
        b"86400001",
        b"999999999999999999999999",
        b"1.5",
        b"\xff",
    ):
        conn.command(b"SET", b"k", b"bad", b"PX", duration, expected=EXPIRE_ERROR)
        conn.command(b"GET", b"k", expected=bulk(b"keep"))
        conn.command(b"PTTL", b"k", expected=integer(-1))
    for args in [
        (b"SET", b"k", b"bad", b"EX", b"2"),
        (b"SET", b"k", b"bad", b"PX"),
        (b"SET", b"k", b"bad", b"PX", b"1", b"extra"),
    ]:
        conn.command(*args, expected=ARITY)
        conn.command(b"GET", b"k", expected=bulk(b"keep"))
    conn.command(b"SET", b"max", b"v", b"PX", b"86400000", expected=OK)
    conn.command(b"SET", b"min", b"v", b"PX", b"1", expected=OK)
    wait_absent(conn, b"min")


def observe(identifier, argv, directory):
    stage, fn = CASES[identifier]
    try:
        with Candidate(argv, directory) as candidate:
            fn(candidate)
        status, message, diagnostics = "pass", "", []
    except Failure as error:
        error.diagnostic["lesson"]["stage_id"] = stage
        status = "error" if isinstance(error, InfrastructureError) else "fail"
        message, diagnostics = str(error), [error.diagnostic]
    except Exception as error:
        diagnostic = fact(
            "tester-error",
            "Tester could not complete an observation",
            f"{type(error).__name__}: {error}",
            "valid observation",
            "tester exception",
            "Repair or report the harness; this is not a learner assertion.",
        )
        diagnostic["lesson"]["stage_id"] = stage
        status, message, diagnostics = "error", diagnostic["title"], [diagnostic]
    return dict(
        id=identifier,
        stage_id=stage,
        status=status,
        message=message,
        diagnostics=diagnostics,
    )


def main():
    def interrupted(signum, _frame):
        raise SystemExit(128 + signum)

    signal.signal(signal.SIGTERM, interrupted)
    parser = argparse.ArgumentParser()
    parser.add_argument("--request", required=True)
    parser.add_argument("--result", required=True)
    args = parser.parse_args()
    request = json.loads(Path(args.request).read_text())
    argv = [native(value) for value in request["candidate_argv"]]
    directory = native(request["run_dir"])
    selected = request["test_ids"]
    if (
        not selected
        or len(set(selected)) != len(selected)
        or any(t not in CASES for t in selected)
    ):
        raise SystemExit("Invalid test selection")
    for identifier in selected:
        stage = CASES[identifier][0]
        if stage not in request["stage_ids"]:
            raise SystemExit("Stage identity mismatch")
        page = (
            Path(__file__).resolve().parents[1] / "pages" / (stage + ".html")
        ).read_text()
        if not re.search(r"\bid=[\"\']contract[\"\']", page):
            raise SystemExit("Diagnostic lesson anchor is missing")
    started = time.monotonic()
    results = []
    for identifier in selected:
        with tempfile.TemporaryDirectory(prefix="case-", dir=directory) as scratch:
            results.append(observe(identifier, argv, scratch))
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
