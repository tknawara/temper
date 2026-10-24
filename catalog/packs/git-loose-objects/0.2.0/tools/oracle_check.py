"""Cross-check both reference profiles with the real Git executable."""

from pathlib import Path
import hashlib
import os
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
payloads = [b"", b"hello\n", b"\0\xff\r\n\x80binary", bytes(range(256)) * 8]
with tempfile.TemporaryDirectory(prefix="temper-git-oracle-") as directory:
    work = Path(directory)
    artifact = work / "artifact"
    subprocess.run(
        [
            sys.executable,
            str(ROOT / "tools/build.py"),
            "rust",
            str(ROOT / "solutions/rust/s05"),
            str(artifact),
        ],
        check=True,
    )
    env = {
        "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
        "HOME": directory,
        "GIT_CONFIG_NOSYSTEM": "1",
        "GIT_CONFIG_GLOBAL": "/dev/null",
        "GIT_DEFAULT_HASH": "sha1",
        "LC_ALL": "C",
        "TZ": "UTC",
        "PYTHONDONTWRITEBYTECODE": "1",
    }
    candidates = {
        "python": [sys.executable, str(ROOT / "solutions/python/s05/main.py")],
        "rust": [str(artifact / "tinygit")],
    }
    for profile, argv in candidates.items():
        repo = work / profile
        repo.mkdir()

        def call(command, data=b""):
            result = subprocess.run(
                command, input=data, cwd=repo, env=env, capture_output=True, timeout=5
            )
            assert result.returncode == 0, (command, result.stderr)
            return result.stdout

        call(argv + ["init"])
        for payload in payloads:
            expected = (
                hashlib.sha1(b"blob " + str(len(payload)).encode() + b"\0" + payload)
                .hexdigest()
                .encode()
                + b"\n"
            )
            assert call(["git", "hash-object", "--stdin"], payload) == expected
            assert call(argv + ["hash-object", "--stdin"], payload) == expected
            assert call(argv + ["hash-object", "-w", "--stdin"], payload) == expected
            oid = expected.strip().decode("ascii")
            assert call(["git", "cat-file", "-p", oid]) == payload
            assert call(argv + ["cat-file", "-p", oid]) == payload
            # Git writes a different object, then the reference reads it.
            other = payload + b"git-written"
            other_oid = (
                call(["git", "hash-object", "-w", "--stdin"], other)
                .strip()
                .decode("ascii")
            )
            assert call(argv + ["cat-file", "-p", other_oid]) == other
print(
    "Both profiles matched Git hashing, Git read reference-written objects, and references read Git-written objects for four binary fixtures."
)
