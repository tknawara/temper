import socket
import sys
import re
import threading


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
    if number < MIN_INTEGER or number > MAX_INTEGER:
        return None
    return MIN_INTEGER if number == MAX_INTEGER else number + 1


def execute(args, store):
    command = args[0].upper()
    if command == b"PING":
        return b"+PONG\r\n" if len(args) == 1 else ARITY_ERROR
    if command == b"ECHO":
        return bulk(args[1]) if len(args) == 2 else ARITY_ERROR
    if command == b"SET":
        if len(args) != 3:
            return ARITY_ERROR
        store[args[1]] = args[2]
        return b"+OK\r\n"
    if command == b"GET":
        if len(args) != 2:
            return ARITY_ERROR
        return bulk(store.get(args[1]))
    if command == b"DEL":
        if len(args) < 2:
            return ARITY_ERROR
        removed = 0
        for key in args[1:]:
            if key in store:
                del store[key]
                removed += 1
        return integer(removed)
    if command == b"EXISTS":
        if len(args) < 2:
            return ARITY_ERROR
        return integer(sum(key in store for key in args[1:]))
    if command == b"INCR":
        if len(args) != 2:
            return ARITY_ERROR
        number = increment(store.get(args[1], b"0"))
        if number is None:
            return INTEGER_ERROR
        store[args[1]] = str(number).encode("ascii")
        return integer(number)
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
