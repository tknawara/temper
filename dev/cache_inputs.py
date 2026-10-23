"""Invalidate only workspace artifacts when content, not mtime, changes.

BuildKit serializes these target-cache mounts. This marker is acceleration state,
never a successful build or qualification receipt. Dependencies remain cached.
"""

from __future__ import annotations

import argparse
import json
import os
import subprocess
from pathlib import Path

from common import ROOT, atomic_json, capture, source_digest

CACHE_SIGNATURE = b"Signature: 8a477f597d28d172789f06886806bc55"
CACHE_TAG = CACHE_SIGNATURE + b"\n# Cargo build cache; managed by Temper.\n"


def initialize_target(directory: Path) -> bool:
    """Initialize only a genuinely empty cache; preserve Cargo's deletion guard."""
    if directory.is_symlink():
        raise ValueError(f"refusing symlink Cargo target directory: {directory}")
    directory.mkdir(parents=True, exist_ok=True)
    tag = directory / "CACHEDIR.TAG"
    if tag.is_symlink():
        raise ValueError(f"refusing symlink Cargo cache tag: {tag}")
    if tag.exists():
        if not tag.is_file():
            raise ValueError(f"invalid Cargo cache tag: {tag}")
        with tag.open("rb") as stream:
            if stream.read(len(CACHE_SIGNATURE)) != CACHE_SIGNATURE:
                raise ValueError(f"invalid Cargo cache tag: {tag}")
        return False
    if any(directory.iterdir()):
        raise ValueError(
            f"refusing nonempty Cargo cache without CACHEDIR.TAG: {directory}"
        )
    # BuildKit callers hold sharing=locked mounts. Exclusive creation also
    # refuses to overwrite a tag introduced between the check and this write.
    with tag.open("xb") as stream:
        stream.write(CACHE_TAG)
    return True


def prepare(
    root: Path = ROOT,
    target_dir: Path | None = None,
    target: str | None = None,
    release: bool = False,
) -> dict[str, object]:
    root = root.resolve()
    directory = target_dir or Path(os.environ.get("CARGO_TARGET_DIR", root / "target"))
    initialized = initialize_target(directory)
    directory = directory.resolve()
    profile = "release" if release else "checks"
    marker = directory / f".temper-inputs-{target or 'host'}-{profile}.json"
    identity = {
        "schema_version": 1,
        "source_sha256": source_digest(root),
        "rustc": capture(["rustc", "--version", "--verbose"], cwd=root),
        "target": target,
        "profile": profile,
    }
    try:
        previous = json.loads(marker.read_text())
    except (FileNotFoundError, json.JSONDecodeError):
        previous = None
    changed = previous != identity
    if changed and not initialized:
        command = [
            "cargo",
            "clean",
            "--workspace",
            "--locked",
            "--manifest-path",
            str(root / "Cargo.toml"),
            "--target-dir",
            str(directory),
        ]
        if target:
            command += ["--target", target]
        if release:
            command.append("--release")
        subprocess.run(command, cwd=root, check=True, timeout=120)
    if changed:
        atomic_json(marker, identity)
    return {
        "inputs": identity,
        "cache_initialized": initialized,
        "workspace_invalidated": changed and not initialized,
        "marker": str(marker),
    }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target")
    parser.add_argument("--release", action="store_true")
    args = parser.parse_args()
    print(json.dumps(prepare(target=args.target, release=args.release), sort_keys=True))


if __name__ == "__main__":
    main()
