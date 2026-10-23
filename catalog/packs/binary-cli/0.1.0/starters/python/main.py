"""Bytepipe starter. Implement the current stage in this file."""

import sys


def main():
    # Stage 1: recognize copy, preserve stdin bytes, and honor the CLI contract.
    # Stage 2: add unframe without regressing copy.
    sys.stderr.buffer.write(b"bytepipe: not implemented\n")
    return 2


if __name__ == "__main__":
    raise SystemExit(main())
