"""Run host-only CLI gates with isolated, pinned Python validation tools."""

from __future__ import annotations

import json
import os
import shutil
import sys
from pathlib import Path

UV_VERSION = "0.9.27"
PACKAGES = {
    "jsonschema": "4.25.1",
    "attrs": "25.4.0",
    "jsonschema-specifications": "2025.9.1",
    "referencing": "0.37.0",
    "rpds-py": "0.28.0",
    "typing-extensions": "4.15.0",
}


def executable() -> Path:
    available = shutil.which("uv")
    path = Path(available) if available else Path.home() / ".local/bin/uv"
    if not path.is_file():
        raise ValueError(
            f"host CLI gates require user-installed uv {UV_VERSION}; no global Python changes are made"
        )
    return path.resolve()


def environment() -> dict[str, str]:
    return {
        key: value
        for key, value in os.environ.items()
        if key not in ("PYTHONPATH", "PYTHONHOME")
    }


def identity() -> dict[str, object]:
    from common import capture, sha256

    binary = executable()
    version = capture([str(binary), "--version"])
    if version.split()[:2] != ["uv", UV_VERSION]:
        raise ValueError(
            f"host environment manager must be uv {UV_VERSION}, observed {version}"
        )
    return {
        "uv": version,
        "uv_path": str(binary),
        "uv_sha256": sha256(binary),
        "python": sys.version,
        "python_path": str(Path(sys.executable).resolve()),
        "packages": PACKAGES,
    }


def command(arguments: list[str]) -> list[str]:
    result = [
        str(executable()),
        "--no-config",
        "run",
        "--no-project",
        "--isolated",
        "--no-python-downloads",
        "--python",
        sys.executable,
    ]
    for name, version in PACKAGES.items():
        result += ["--with", f"{name}=={version}"]
    return result + ["--", "python", *arguments]


def provisioned_identity() -> dict[str, object]:
    from common import capture

    facts = identity()
    script = (
        "import importlib.metadata as m,json,sys; print(json.dumps({'python':sys.version,'packages':{name:m.version(name) for name in "
        + repr(list(PACKAGES))
        + "}}))"
    )
    actual = json.loads(capture(command(["-c", script]), env=environment()))
    if actual["packages"] != PACKAGES or actual["python"] != sys.version:
        raise ValueError(
            "isolated host tool environment differs from its pinned policy"
        )
    return {**facts, "observed": actual}
