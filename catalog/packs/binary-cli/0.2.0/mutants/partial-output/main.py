import sys


def main():
    args = sys.argv[1:]
    if args not in (["copy"], ["unframe"]):
        sys.stderr.buffer.write(b"bytepipe: usage\n")
        return 2
    raw = sys.stdin.buffer.read()
    if args == ["copy"]:
        sys.stdout.buffer.write(raw)
        return 0
    if len(raw) < 2:
        sys.stderr.buffer.write(b"bytepipe: invalid frame\n")
        return 1
    size = int.from_bytes(raw[:2], byteorder="big", signed=False)
    payload = raw[2:]
    if len(payload) != size:
        sys.stdout.buffer.write(payload)
        sys.stderr.buffer.write(b"bytepipe: invalid frame\n")
        return 1
    sys.stdout.buffer.write(payload)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
