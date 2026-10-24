import re
import socket
import sys
import threading
import time


def listen():
    args = sys.argv[1:]
    port = args[1].lstrip("0") or "0" if len(args) == 2 else ""
    if (
        len(args) != 2
        or args[0] != "--port"
        or not args[1]
        or any(char not in "0123456789" for char in args[1])
        or len(port) > 5
        or int(port) > 65535
    ):
        print("usage: main.py --port PORT (0..65535)", file=sys.stderr)
        raise SystemExit(2)
    server = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    server.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    server.bind(("127.0.0.1", int(port)))
    server.listen(128)
    print(f"LISTENING 127.0.0.1:{server.getsockname()[1]}", flush=True)
    return server


PROTOCOL_ERROR = b"-ERR protocol error\r\n"
ARITY_ERROR = b"-ERR wrong number of arguments\r\n"
UNKNOWN_ERROR = b"-ERR unknown command\r\n"


class ProtocolError(Exception):
    pass


class Reader:
    def __init__(self, client):
        self.client = client
        self.buffer = bytearray()

    def receive(self):
        chunk = self.client.recv(4096)
        if not chunk:
            raise EOFError
        self.buffer.extend(chunk)

    def line(self):
        while True:
            end = self.buffer.find(b"\r\n")
            if end >= 0:
                if end > 16:
                    raise ProtocolError
                result = bytes(self.buffer[:end])
                del self.buffer[: end + 2]
                return result
            if (
                len(self.buffer) > 17
                or b"\n" in self.buffer
                or b"\r" in self.buffer[:-1]
            ):
                raise ProtocolError
            self.receive()

    def exact(self, count):
        while len(self.buffer) < count:
            self.receive()
        result = bytes(self.buffer[:count])
        del self.buffer[:count]
        return result

    def length(self, prefix, maximum):
        line = self.line()
        if not line.startswith(prefix):
            raise ProtocolError
        digits = line[1:]
        if not digits or not digits.isdigit() or (len(digits) > 1 and digits[0] == 48):
            raise ProtocolError
        value = int(digits)
        if value > maximum:
            raise ProtocolError
        return value

    def frame(self):
        count = self.length(b"*", 16)
        if count == 0:
            raise ProtocolError
        args = []
        for _ in range(count):
            size = self.length(b"$", 65536)
            body = self.exact(size + 2)
            if not body.endswith(b"\r\n"):
                raise ProtocolError
            args.append(body[:-2])
        return args


def bulk(value):
    if value is None:
        return b"$-1\r\n"
    return b"$" + str(len(value)).encode("ascii") + b"\r\n" + value + b"\r\n"


def integer(value):
    return b":" + str(value).encode("ascii") + b"\r\n"


INTEGER_ERROR = b"-ERR value is not an integer or out of range\r\n"
INTEGER_PATTERN = re.compile(rb"(?:0|-?[1-9][0-9]*)")
MIN_INTEGER = -(1 << 63)
MAX_INTEGER = (1 << 63) - 1


def increment(value):
    if len(value) > 20 or INTEGER_PATTERN.fullmatch(value) is None:
        return None
    number = int(value)
    if number < MIN_INTEGER or number >= MAX_INTEGER:
        return None
    return number + 1


EXPIRY_ERROR = b"-ERR invalid expire time\r\n"


def lookup(store, key, now):
    entry = store.get(key)
    if entry is not None and entry[1] is not None and now >= entry[1]:
        del store[key]
        return None
    return entry


def execute(args, store):
    command = args[0].upper()
    if command == b"PING":
        return b"+PONG\r\n" if len(args) == 1 else ARITY_ERROR
    if command == b"ECHO":
        return bulk(args[1]) if len(args) == 2 else ARITY_ERROR
    now = time.monotonic_ns()
    if command == b"SET":
        if len(args) not in (3, 5):
            return ARITY_ERROR
        deadline = None
        if len(args) == 5:
            if args[3].upper() != b"PX":
                return ARITY_ERROR
            duration = args[4]
            if (
                not duration
                or len(duration) > 8
                or not duration.isdigit()
                or duration[0] == 48
                or int(duration) > 86400000
            ):
                return EXPIRY_ERROR
            deadline = now + int(duration) * 1000000
        store[args[1]] = (args[2], deadline)
        return b"+OK\r\n"
    if command == b"GET":
        if len(args) != 2:
            return ARITY_ERROR
        entry = lookup(store, args[1], now)
        return bulk(None if entry is None else entry[0])
    if command == b"DEL":
        if len(args) < 2:
            return ARITY_ERROR
        removed = 0
        for key in args[1:]:
            if lookup(store, key, now) is not None:
                del store[key]
                removed += 1
        return integer(removed)
    if command == b"EXISTS":
        if len(args) < 2:
            return ARITY_ERROR
        return integer(sum(lookup(store, key, now) is not None for key in args[1:]))
    if command == b"INCR":
        if len(args) != 2:
            return ARITY_ERROR
        entry = lookup(store, args[1], now)
        value, deadline = (b"0", None) if entry is None else entry
        number = increment(value)
        if number is None:
            return INTEGER_ERROR
        store[args[1]] = (str(number).encode("ascii"), deadline)
        return integer(number)
    if command == b"PTTL":
        if len(args) != 2:
            return ARITY_ERROR
        entry = lookup(store, args[1], now)
        if entry is None:
            return integer(-2)
        if entry[1] is None:
            return integer(-1)
        return integer((entry[1] - now) // 1000000)
    return UNKNOWN_ERROR


def handle(client, store, lock):
    with client:
        reader = Reader(client)
        try:
            while True:
                try:
                    args = reader.frame()
                except ProtocolError:
                    client.sendall(PROTOCOL_ERROR)
                    return
                with lock:
                    reply = execute(args, store)
                client.sendall(reply)
        except (EOFError, OSError):
            return


def main():
    store = {}
    lock = threading.Lock()
    with listen() as server:
        while True:
            client, _ = server.accept()
            threading.Thread(
                target=handle, args=(client, store, lock), daemon=True
            ).start()


if __name__ == "__main__":
    try:
        main()
    except OSError as error:
        print(str(error), file=sys.stderr)
        raise SystemExit(1)
