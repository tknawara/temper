from pathlib import Path
import hashlib
import re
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


def cat_object(oid):
    if re.fullmatch(r"[0-9a-f]{40}", oid) is None:
        raise ValueError("invalid object identifier")
    encoded = (Path(".git") / "objects" / oid[:2] / oid[2:]).read_bytes()
    decoder = zlib.decompressobj()
    raw = decoder.decompress(encoded) + decoder.flush()
    if not decoder.eof or decoder.unused_data or decoder.unconsumed_tail:
        raise ValueError("invalid compressed object")
    header, payload = raw.split(b"\0", 1)
    if re.fullmatch(rb"blob (0|[1-9][0-9]*)", header) is None:
        raise ValueError("invalid blob header")
    if int(header[5:]) != len(payload):
        raise ValueError("length mismatch")
    if hashlib.sha1(raw).hexdigest() != oid:
        raise ValueError("object hash mismatch")
    sys.stdout.buffer.write(payload + b"\n")
    return 0


def main():
    args = sys.argv[1:]
    if args == ["init"]:
        return init_repo()
    if args == ["hash-object", "--stdin"]:
        return hash_object()
    if args == ["hash-object", "-w", "--stdin"]:
        return hash_object(write=True)
    if len(args) == 3 and args[:2] == ["cat-file", "-p"]:
        return cat_object(args[2])
    print("unsupported command", file=sys.stderr)
    return 2


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (OSError, ValueError, zlib.error) as error:
        print(str(error), file=sys.stderr)
        raise SystemExit(1)
