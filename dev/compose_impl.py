"""Optional nonroot tooling; no daemons, shared volumes or public ports."""

from __future__ import annotations

import hashlib
import json
import os
import subprocess
import sys
from pathlib import Path

from common import ROOT, STATE, admission, atomic_json, sha256, source_digest


def environment(root: Path = ROOT) -> dict[str, str]:
    root = root.resolve()
    suffix = hashlib.sha256(f"{root}:{os.getuid()}".encode()).hexdigest()[:12]
    home = root / ".temper/compose/home"
    home.mkdir(parents=True, exist_ok=True)
    return {
        **os.environ,
        "DOCKER_CONTEXT": "default",
        "TEMPER_UID": str(os.getuid()),
        "TEMPER_GID": str(os.getgid()),
        "TEMPER_COMPOSE_HOME": str(home),
        "COMPOSE_PROJECT_NAME": f"temper-{suffix}",
        "TEMPER_TOOLING_IMAGE": f"temper-tooling:{sha256(root / 'Dockerfile')[:16]}",
    }


def command(
    arguments: list[str], *, env: dict[str, str] | None = None, root: Path = ROOT
) -> list[str]:
    environment_values = env or environment(root)
    return [
        "docker",
        "--context",
        "default",
        "compose",
        "--file",
        str(root / "compose.yaml"),
        "--project-name",
        environment_values["COMPOSE_PROJECT_NAME"],
        "--profile",
        "dev",
        *arguments,
    ]


def main() -> None:
    if len(sys.argv) < 2:
        raise ValueError("usage: ./dev/compose config|build|run|logs|down [arguments]")
    if sys.argv[1] not in ("config", "build", "run", "logs", "down", "ps"):
        raise ValueError(
            "unsupported Compose operation; no infrastructure provisioning is exposed"
        )
    environment_values = environment()
    admission()
    subprocess.run(
        command(["config", "--quiet"], env=environment_values),
        cwd=ROOT,
        env=environment_values,
        check=True,
    )
    result = subprocess.run(
        command(sys.argv[1:], env=environment_values), cwd=ROOT, env=environment_values
    )
    receipt = {
        "schema_version": 1,
        "source_sha256": source_digest(),
        "project": environment_values["COMPOSE_PROJECT_NAME"],
        "operation": sys.argv[1:],
        "exit_code": result.returncode,
    }
    atomic_json(STATE / "compose/last-command.json", receipt)
    print(json.dumps(receipt), file=sys.stderr)
    raise SystemExit(result.returncode)
