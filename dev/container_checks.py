"""Exercise cold/warm/export/concurrency/invalidation on the owned builder."""

from __future__ import annotations

import os
import shutil
import subprocess
import uuid
from pathlib import Path

from artifact import validate
from build_impl import arguments, build
from common import ROOT, admission, atomic_json, run, sha256
from isolation_checks import concurrent_releases, compose_isolation, frozen_workspace


def tooling(evidence: Path) -> str:
    tag = f"temper-tooling:{sha256(ROOT / 'Dockerfile')[:16]}"
    result = build(
        arguments().parse_args(
            [
                "--target",
                "toolchain",
                "--image",
                tag,
                "--output",
                str(evidence / "toolchain"),
            ]
        )
    )
    atomic_json(evidence / "toolchain.json", result)
    return tag


def offline_smoke(
    binary_directory: Path, evidence: Path, image: str
) -> dict[str, object]:
    evidence.mkdir(parents=True, exist_ok=True)
    name = f"temper-smoke-{uuid.uuid4().hex}"
    command_line = [
        "docker",
        "--context",
        "default",
        "run",
        "--rm",
        "--name",
        name,
        "--network",
        "none",
        "--read-only",
        "--cap-drop",
        "ALL",
        "--security-opt",
        "no-new-privileges",
        "--user",
        f"{os.getuid()}:{os.getgid()}",
        "--tmpfs",
        "/tmp:rw,exec,nosuid,nodev,mode=1777",
        "--env",
        "HOME=/tmp/temper-home",
        "--env",
        "PYTHONDONTWRITEBYTECODE=1",
        "--mount",
        f"type=bind,src={ROOT},dst=/work,readonly",
        "--mount",
        f"type=bind,src={binary_directory},dst=/release,readonly",
        "--mount",
        f"type=bind,src={evidence},dst=/evidence",
        "--workdir",
        "/work",
        image,
        "python3",
        "dev/offline_smoke.py",
    ]
    try:
        return run(command_line, evidence / "network-none.log", timeout=1800)
    finally:
        # The unique name is ours; no shared containers, volumes or networks
        # are ever removed. Docker run cancellation can otherwise leave a task.
        cleanup = subprocess.run(
            ["docker", "--context", "default", "rm", "--force", name],
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            timeout=30,
            check=False,
        )
        if cleanup.returncode and "No such container" not in cleanup.stderr:
            raise RuntimeError(
                f"owned smoke container cleanup failed: {cleanup.stderr}"
            )


def release(
    evidence: Path, name: str, namespace: str, cold: bool = False
) -> dict[str, object]:
    argv = ["--output", str(evidence / name), "--cache-namespace", namespace]
    if cold:
        argv += ["--no-cache-filter", "release-build"]
    result = build(arguments().parse_args(argv))
    validate(evidence / name)
    return result


def changed_inputs(
    evidence: Path, namespace: str, baseline: dict[str, object]
) -> dict[str, object]:
    results = {}
    with frozen_workspace(evidence / "invalidation-builds") as worktree:
        # The CLI embeds pack bytes. Changing a lesson is a real production
        # source change that must alter the shipped artifact, not a comment in
        # an optimized-away Rust function.
        lesson = next(iter(sorted((worktree / "catalog").rglob("*.md"))), None)
        if lesson is None:
            raise ValueError("matrix needs an embedded catalogue lesson")
        original = lesson.read_bytes()
        lesson.write_bytes(
            original + b"\nContainer cache qualification source variant.\n"
        )
        output = evidence / "source-edit"
        results["source_edit"] = run(
            [
                "python3",
                str(worktree / "dev/build"),
                "--output",
                str(output),
                "--cache-namespace",
                namespace,
            ],
            evidence / "source-edit.log",
            cwd=worktree,
        )
        changed = validate(output)
        if (
            changed["source_sha256"] == baseline["source_sha256"]
            or changed["artifact_sha256"] == baseline["artifact_sha256"]
        ):
            raise ValueError("source mutation reused the old candidate/artifact")
        lesson.write_bytes(original)
        for name, path, mutation in (
            ("lockfile", worktree / "Cargo.lock", b"invalid lockfile syntax\n"),
            (
                "toolchain",
                worktree / "rust-toolchain.toml",
                b'[toolchain]\nchannel = "1.0.0"\n',
            ),
        ):
            before = path.read_bytes()
            path.write_bytes(mutation)
            destination = evidence / f"invalid-{name}"
            previous_logs = set((worktree / ".temper/builds").glob("*/build.log"))
            try:
                try:
                    run(
                        [
                            "python3",
                            str(worktree / "dev/build"),
                            "--output",
                            str(destination),
                            "--cache-namespace",
                            namespace,
                        ],
                        evidence / f"invalid-{name}.log",
                        cwd=worktree,
                    )
                except RuntimeError as error:
                    if destination.exists():
                        raise ValueError(
                            f"failed {name} build promoted an export"
                        ) from error
                    build_logs = (
                        set((worktree / ".temper/builds").glob("*/build.log"))
                        - previous_logs
                    )
                    output_text = "\n".join(
                        log.read_text(errors="replace") for log in sorted(build_logs)
                    )
                    expected = (
                        "failed to parse lock file"
                        if name == "lockfile"
                        else "toolchain pin mismatch"
                    )
                    if expected not in output_text:
                        raise ValueError(
                            f"{name} probe failed for the wrong reason; not invalidation evidence"
                        ) from error
                    for index, log in enumerate(sorted(build_logs)):
                        shutil.copyfile(
                            log, evidence / f"invalid-{name}-build-{index}.log"
                        )
                    results[name] = {
                        "expected_failure": str(error),
                        "export_absent": True,
                    }
                else:
                    raise ValueError(f"invalid {name} candidate unexpectedly built")
            finally:
                path.write_bytes(before)
        # The release intentionally supports one target. An unsupported target
        # must fail, never label a stale musl artifact as another platform.
        dockerfile = worktree / "Dockerfile"
        with dockerfile.open("a") as stream:
            stream.write("\nFROM toolchain AS cancellation-probe\nRUN sleep 120\n")
        invalid_command = [
            "docker",
            "--context",
            "default",
            "buildx",
            "build",
            "--builder",
            "default",
            "--target",
            "release-build",
            "--build-arg",
            "RUST_TARGET=x86_64-unknown-linux-gnu",
            "--build-arg",
            f"SOURCE_DIGEST={baseline['source_sha256']}",
            "--build-arg",
            f"LOCK_DIGEST={sha256(worktree / 'Cargo.lock')}",
            "--progress",
            "plain",
            str(worktree),
        ]
        try:
            run(invalid_command, evidence / "invalid-target.log")
        except RuntimeError as error:
            if "unsupported release target:" not in (
                evidence / "invalid-target.log"
            ).read_text(errors="replace"):
                raise ValueError(
                    "target probe failed before target validation"
                ) from error
            results["target"] = {"expected_failure": str(error)}
        else:
            raise ValueError("unsupported target unexpectedly accepted")
        cancel = [
            "docker",
            "--context",
            "default",
            "buildx",
            "build",
            "--builder",
            "default",
            "--target",
            "cancellation-probe",
            "--no-cache-filter",
            "cancellation-probe",
            "--progress",
            "plain",
            str(worktree),
        ]
        try:
            run(cancel, evidence / "cancelled.log", timeout=30)
        except TimeoutError as error:
            if "RUN sleep 120" not in (evidence / "cancelled.log").read_text(
                errors="replace"
            ):
                raise ValueError(
                    "cancelled before the controlled gate started; not gate-cancellation evidence"
                ) from error
            results["cancelled"] = {
                "expected_timeout": str(error),
                "successful_receipt": False,
            }
        else:
            raise ValueError("cancellation probe did not reach its deadline")
    return results


def matrix(evidence: Path) -> dict[str, object]:
    admission()
    evidence.mkdir(parents=True, exist_ok=True)
    namespace = f"temper-cold-{uuid.uuid4().hex}"
    cold = release(evidence, "cold", namespace, cold=True)
    warm = release(evidence, "warm", namespace)
    warm_log = Path(warm["execution"]["log"]).read_text(errors="replace")
    if "CACHED" not in warm_log:
        raise ValueError("warm build has no observed BuildKit layer reuse")
    image = tooling(evidence)
    smokes = {
        name: offline_smoke(evidence / name, evidence / f"{name}-smoke", image)
        for name in ("cold", "warm")
    }
    concurrent_builds = concurrent_releases(evidence / "concurrent", namespace)
    compose = compose_isolation(evidence / "compose", image)
    invalidation = changed_inputs(evidence, namespace, cold["artifact"])
    result = {
        "schema_version": 1,
        "cold": cold,
        "warm": warm,
        "warm_cache_observed": True,
        "bit_identical_cold_warm": cold["artifact"]["artifact_sha256"]
        == warm["artifact"]["artifact_sha256"],
        "reproducibility_claim": "only the observed builds, not universal reproducibility",
        "offline_smoke": smokes,
        "concurrent": concurrent_builds,
        "compose_isolation": compose,
        "invalidation": invalidation,
    }
    atomic_json(evidence / "matrix.json", result)
    return result
