"""Independent fixtures and process oracles for both reference profiles."""

from pathlib import Path
import os
import shutil
import struct
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
assert shutil.which("cat"), "The independent copy oracle requires POSIX cat."
env = dict(os.environ, PYTHONDONTWRITEBYTECODE="1")
payloads = [
    b"",
    b"hello",
    b"\x00\xff\r\n",
    bytes(range(256)),
    b"X" * 258,
    bytes(range(256)) * 255 + bytes(range(255)),
]
with tempfile.TemporaryDirectory(prefix="temper-bytepipe-oracle-") as directory:
    work = Path(directory)
    candidates = {}
    for stage in ("s01", "s02"):
        artifact = work / stage
        subprocess.run(
            [
                sys.executable,
                str(ROOT / "tools/build.py"),
                "rust",
                str(ROOT / "solutions/rust" / stage),
                str(artifact),
            ],
            check=True,
        )
        candidates[stage] = [
            [sys.executable, str(ROOT / "solutions/python" / stage / "main.py")],
            [str(artifact / "bytepipe")],
        ]
    cwd = work / "cases"
    cwd.mkdir()

    def call(argv, command, raw):
        result = subprocess.run(
            argv + [command],
            input=raw,
            capture_output=True,
            timeout=3,
            cwd=cwd,
            env=env,
        )
        return result.returncode, result.stdout, result.stderr

    for payload in payloads:
        expected = subprocess.run(
            ["cat"], input=payload, capture_output=True, timeout=3, cwd=cwd, env=env
        )
        assert expected.returncode == 0 and expected.stderr == b""
        for commands in candidates.values():
            for argv in commands:
                assert call(argv, "copy", payload) == (0, expected.stdout, b"")
    fixtures = [
        (bytes.fromhex("0000"), b""),
        (bytes.fromhex("00034100ff"), bytes.fromhex("4100ff")),
        (bytes.fromhex("0102") + b"Q" * 258, b"Q" * 258),
        (bytes.fromhex("ffff") + payloads[-1], payloads[-1]),
    ]
    for raw, expected in fixtures:
        assert struct.unpack(">H", raw[:2])[0] == len(expected) == len(raw) - 2
        for argv in candidates["s02"]:
            assert call(argv, "unframe", raw) == (0, expected, b"")
    for raw in (b"", b"\0", bytes.fromhex("00034100"), bytes.fromhex("000041")):
        for argv in candidates["s02"]:
            assert call(argv, "unframe", raw) == (1, b"", b"bytepipe: invalid frame\n")
# Exhaustive arithmetic is an oracle check, not exhaustive candidate execution.
for value in range(65536):
    raw = bytes((value // 256, value % 256))
    assert struct.unpack(">H", raw)[0] == value
print(
    "Both profiles: 24 copy comparisons with POSIX cat, 8 valid and 8 malformed frame comparisons; all 65,536 header values checked arithmetically."
)
