import socket
import sys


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


def handle(client):
    with client:
        try:
            request = bytearray()
            while len(request) < 14:
                chunk = client.recv(14 - len(request))
                if not chunk:
                    return
                request.extend(chunk)
            if request.upper() == b"*1\r\n$4\r\nPING\r\n":
                # Replace this response with the PING reply described in stage 1.
                client.sendall(b"-ERR not implemented\r\n")
            else:
                client.sendall(b"-ERR unknown command\r\n")
        except OSError:
            return


def main():
    with listen() as server:
        while True:
            client, _ = server.accept()
            handle(client)


if __name__ == "__main__":
    try:
        main()
    except OSError as error:
        print(str(error), file=sys.stderr)
        raise SystemExit(1)
