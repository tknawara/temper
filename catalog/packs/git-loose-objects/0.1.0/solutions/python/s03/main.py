from pathlib import Path
import hashlib
import sys
import zlib


def init_repo():
    root = Path(".git")
    (root / "objects").mkdir(parents=True, exist_ok=True)
    (root / "refs" / "heads").mkdir(parents=True, exist_ok=True)
    head = root / "HEAD"
    if not head.exists():
        head.write_bytes(b"ref: refs/heads/main\n")
    return 0


def object_data(payload):
    return b"blob " + str(len(payload)).encode("ascii") + b"\0" + payload


def hash_object(write=False):
    payload = sys.stdin.buffer.read()
    raw = object_data(payload)
    oid = hashlib.sha1(raw).hexdigest()
    if write:
        write_object(oid, raw)
    print(oid)
    return 0


def write_object(oid, raw):
    root = Path(".git") / "objects"
    if not root.is_dir():
        raise ValueError("repository not initialized")
    target = root / oid[:2] / oid[2:]
    target.parent.mkdir(parents=True, exist_ok=True)
    if not target.exists():
        target.write_bytes(zlib.compress(raw))


def main():
    args = sys.argv[1:]
    if args == ["init"]:
        return init_repo()
    if args == ["hash-object", "--stdin"]:
        return hash_object()
    if args == ["hash-object", "-w", "--stdin"]:
        return hash_object(write=True)
    print("unsupported command", file=sys.stderr)
    return 2


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (OSError, ValueError, zlib.error) as error:
        print(str(error), file=sys.stderr)
        raise SystemExit(1)
