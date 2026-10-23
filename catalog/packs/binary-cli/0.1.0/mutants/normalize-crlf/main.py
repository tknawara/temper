import sys


def main():
    if sys.argv[1:] != ["copy"]:
        sys.stderr.buffer.write(b"bytepipe: usage\n")
        return 2
    payload = sys.stdin.buffer.read()
    sys.stdout.buffer.write(payload.replace(b"\r\n", b"\n"))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
