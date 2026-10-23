"""Container entrypoint: repeat-install exact bytes, then test with no network."""

from pathlib import Path
import subprocess

from artifact import install, validate
from common import atomic_json, sha256


def main() -> None:
    export = Path("/release")
    prefix = Path("/tmp/temper-install")
    manifest = validate(export)
    install(export, prefix)
    install(export, prefix)
    binary = prefix / "bin/temper"
    if sha256(binary) != manifest["artifact_sha256"]:
        raise ValueError("offline installation differs from exported artifact")
    subprocess.run(
        [
            "python3",
            "dev/smoke.py",
            "--binary",
            str(binary),
            "--profile",
            "python",
            "--output",
            "/evidence/private-home",
        ],
        check=True,
    )
    atomic_json(
        Path("/evidence/installation.json"),
        {
            "schema_version": 1,
            "artifact_sha256": sha256(binary),
            "repeat_install": True,
            "network": "none (Docker run configuration)",
            "private_home": "/evidence/private-home/home",
        },
    )


if __name__ == "__main__":
    main()
