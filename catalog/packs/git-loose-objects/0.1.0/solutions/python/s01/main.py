from pathlib import Path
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


def main():
    args = sys.argv[1:]
    if args == ["init"]:
        return init_repo()
    print("unsupported command", file=sys.stderr)
    return 2


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (OSError, ValueError, zlib.error) as error:
        print(str(error), file=sys.stderr)
        raise SystemExit(1)
