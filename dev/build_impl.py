"""Build only on admitted, existing infrastructure; export immutable candidates."""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import tempfile
import uuid
from pathlib import Path

from artifact import validate
from common import (
    ROOT,
    STATE,
    TARGET,
    admission,
    artifact_dir,
    atomic_json,
    capture,
    lock,
    run,
    sha256,
    snapshot,
    source_digest,
    tool_identity,
)

TARGETS = (
    "release-export",
    "toolchain",
    "checks-export",
    "formal-toolchain",
    "formal-export",
)


def arguments() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", choices=TARGETS, default="release-export")
    parser.add_argument("--output", type=Path, default=artifact_dir())
    parser.add_argument(
        "--cache-namespace",
        default=os.environ.get("TEMPER_CACHE_NAMESPACE", "temper-v2"),
    )
    parser.add_argument(
        "--engine",
        choices=("buildx", "buildctl"),
        default=os.environ.get("TEMPER_BUILD_ENGINE", "buildx"),
    )
    parser.add_argument("--gate")
    parser.add_argument("--no-cache", action="store_true")
    parser.add_argument(
        "--no-cache-filter", choices=("release-build", "checks", "formal-checks")
    )
    parser.add_argument(
        "--image", help="load a tooling target into the existing Docker daemon"
    )
    return parser


def builder_command(
    args: argparse.Namespace, context: Path, output: Path, source: str
) -> list[str]:
    settings = {
        "SOURCE_DIGEST": source,
        "LOCK_DIGEST": sha256(context / "Cargo.lock"),
        "RUST_TARGET": TARGET,
        "CACHE_NAMESPACE": args.cache_namespace,
        "SOURCE_EPOCH": "0",
    }
    if args.gate:
        settings.update(GATE=args.gate, GATE_NONCE=uuid.uuid4().hex)
    if args.engine == "buildx":
        # Explicit default builder prevents a user's selected remote builder from
        # silently bypassing storage admission on the owned daemon.
        description = capture(
            ["docker", "--context", "default", "buildx", "inspect", "default"]
        )
        drivers = re.findall(r"(?m)^Driver:\s*(\S+)\s*$", description)
        endpoints = re.findall(r"(?m)^Endpoint:\s*(\S+)\s*$", description)
        if drivers != ["docker"] or endpoints != ["default"]:
            raise ValueError(
                f"default Buildx builder is not the admitted Docker driver/endpoint: {description}"
            )
        command = [
            "docker",
            "--context",
            "default",
            "buildx",
            "build",
            "--builder",
            "default",
            "--platform",
            "linux/amd64",
            "--progress",
            "plain",
            "--target",
            args.target,
        ]
        if args.image:
            command += ["--load", "--tag", args.image]
        else:
            command += ["--output", f"type=local,dest={output}"]
        if args.no_cache:
            command.append("--no-cache")
        elif args.no_cache_filter:
            command += ["--no-cache-filter", args.no_cache_filter]
        for name, value in settings.items():
            command += ["--build-arg", f"{name}={value}"]
        return command + [str(context)]
    if args.image:
        raise ValueError(
            "--image requires Buildx; buildctl release export remains supported"
        )
    host = os.environ.get("BUILDKIT_HOST", "")
    container = os.environ.get("TEMPER_BUILDKIT_CONTAINER", "")
    if not container or host != f"docker-container://{container}":
        raise ValueError(
            "buildctl requires BUILDKIT_HOST=docker-container://NAME and TEMPER_BUILDKIT_CONTAINER=NAME for an existing owned worker"
        )
    inspection = json.loads(
        capture(["docker", "--context", "default", "inspect", container])
    )[0]
    if not inspection["State"]["Running"]:
        raise ValueError(
            "existing BuildKit worker is not running; provisioning is forbidden"
        )
    command = [
        "buildctl",
        "--addr",
        host,
        "build",
        "--frontend",
        "dockerfile.v0",
        "--local",
        f"context={context}",
        "--local",
        f"dockerfile={context}",
        "--opt",
        f"target={args.target}",
        "--opt",
        "platform=linux/amd64",
        "--output",
        f"type=local,dest={output}",
        "--progress",
        "plain",
    ]
    if args.no_cache:
        command += ["--no-cache"]
    elif args.no_cache_filter:
        command += ["--opt", f"no-cache={args.no_cache_filter}"]
    for name, value in settings.items():
        command += ["--opt", f"build-arg:{name}={value}"]
    return command


def tooling_inputs(root: Path) -> dict[str, str]:
    starter = root / "catalog/packs/git-loose-objects/0.2.0/starters/rust"
    paths = [
        root / "Dockerfile",
        root / ".dockerignore",
        *[
            path
            for path in starter.rglob("*")
            if path.is_file() and "target" not in path.parts
        ],
    ]
    return {path.relative_to(root).as_posix(): sha256(path) for path in paths}


def build(args: argparse.Namespace) -> dict[str, object]:
    if not re.fullmatch(r"[a-zA-Z0-9_.-]{1,120}", args.cache_namespace):
        raise ValueError("cache namespace must be a short alphanumeric identifier")
    if args.target in ("checks-export", "formal-export") and not args.gate:
        raise ValueError("check targets require --gate")
    if args.target in ("toolchain", "formal-toolchain") and not args.image:
        raise ValueError(
            "toolchain targets require --image TAG; exporting a toolchain rootfs is not a release"
        )
    if args.image and args.target not in ("toolchain", "formal-toolchain"):
        raise ValueError(
            "--image is reserved for tooling; release/check targets must export evidence"
        )
    if not (ROOT / "Cargo.lock").is_file():
        raise ValueError(
            "Cargo.lock is required; generate/review the lockfile before building"
        )
    storage = admission()
    tools = tool_identity(args.engine)
    output = args.output.resolve()
    if output == ROOT or ROOT.is_relative_to(output):
        raise ValueError("export destination must not contain the source tree")
    if (
        output.is_relative_to(ROOT)
        and output.relative_to(ROOT).parts[0] not in (".temper", "dist")
        and output != artifact_dir()
    ):
        raise ValueError(
            "in-tree exports outside dist/.temper must be configured with TEMPER_ARTIFACT_DIR"
        )
    output.parent.mkdir(parents=True, exist_ok=True)
    STATE.mkdir(exist_ok=True)
    identifier = uuid.uuid4().hex
    evidence = STATE / "builds" / identifier
    evidence.mkdir(parents=True)
    with (
        lock(output.parent / f".{output.name}.build.lock"),
        tempfile.TemporaryDirectory(prefix="snapshot-", dir=STATE) as directory,
    ):
        context = Path(directory)
        source = snapshot(context)
        temporary = Path(tempfile.mkdtemp(prefix=f".{output.name}-", dir=output.parent))
        try:
            command = builder_command(args, context, temporary, source)
            environment = {**os.environ, "DOCKER_CONTEXT": "default"}
            execution = run(command, evidence / "build.log", env=environment)
            if args.image:
                if tooling_inputs(ROOT) != tooling_inputs(context):
                    raise ValueError("toolchain inputs changed during bootstrap")
            elif source_digest() != source:
                raise ValueError(
                    "source changed during build; frozen output is not promoted"
                )
            record = None
            if args.target == "release-export":
                record = validate(temporary, source, sha256(context / "Cargo.lock"))
            if not args.image:
                for path in temporary.rglob("*"):
                    if path.stat().st_uid != os.getuid():
                        raise ValueError(
                            f"export is not owned by invoking user: {path}"
                        )
                if output.exists():
                    # Never replace an arbitrary user directory. Our own exports
                    # have an independently checked manifest or gate marker.
                    if args.target == "release-export":
                        validate(output)
                    elif not (output / "execution.json").is_file() and not any(
                        output.glob("*.json")
                    ):
                        raise ValueError(
                            "refusing to replace unrecognized gate output directory"
                        )
                    backup = output.with_name(f".{output.name}-old-{identifier}")
                    output.rename(backup)
                    try:
                        temporary.rename(output)
                    except BaseException:
                        backup.rename(output)
                        raise
                    shutil.rmtree(backup)
                else:
                    temporary.rename(output)
            result = {
                "schema_version": 1,
                "source_sha256": source,
                "tools": tools,
                "storage": storage,
                "target": args.target,
                "cache_namespace": args.cache_namespace,
                "execution": execution,
                "artifact": record,
                "output": str(output),
                "image": args.image,
            }
            atomic_json(evidence / "build.json", result)
            return result
        except BaseException as error:
            atomic_json(
                evidence / "failure.json",
                {
                    "schema_version": 1,
                    "status": "failed",
                    "error": str(error),
                    "source_sha256": source,
                },
            )
            raise
        finally:
            if temporary.exists():
                shutil.rmtree(temporary)


def main() -> None:
    print(json.dumps(build(arguments().parse_args()), sort_keys=True))
