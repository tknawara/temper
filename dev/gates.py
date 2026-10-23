"""Reusable qualification bound to frozen inputs, tools and exact exported bytes."""

from __future__ import annotations

import argparse
import datetime
import hashlib
import json
import os
import platform
import sys
import uuid
from pathlib import Path

from artifact import validate
from build_impl import arguments, build
from common import (
    ROOT,
    STATE,
    TARGET,
    artifact_dir,
    atomic_json,
    lock,
    run,
    sha256,
    source_digest,
    tool_identity,
)

COMPILED = {"fmt", "lint", "types", "structure", "test", "protocol", "dependencies"}
FORMAL = {"model", "proof", "verify", "correspondence"}
CLI = {"protocol", "integration", "pty", "observability"}
REQUIRED = (
    "release-build",
    "fmt",
    "lint",
    "types",
    "structure",
    "test",
    "protocol",
    "integration",
    "pty",
    "observability",
    "dependencies",
    "container",
    "model",
    "proof",
    "verify",
    "correspondence",
    "release-smoke",
    "review",
)
REVIEW_CHECKS = (
    "types",
    "structure",
    "dependencies",
    "wsl-browser",
    "diagnostic-gallery",
)


def review_file() -> Path:
    return Path(os.environ.get("TEMPER_REVIEW_FILE", STATE / "review.json")).resolve()


def review(source: str, artifact: str) -> dict[str, object]:
    path = review_file()
    if not path.is_file():
        raise ValueError(
            f"mandatory qualitative/platform review missing: {path}; ./dev/gate review-template describes the schema"
        )
    value = json.loads(path.read_text())
    if value.get("source_sha256") != source or value.get("artifact_sha256") != artifact:
        raise ValueError("qualitative review belongs to another source/artifact")
    if not isinstance(value.get("reviewer"), str) or not value["reviewer"].strip():
        raise ValueError("qualitative review must identify its reviewer")
    if value.get("reviewer_kind") not in ("human", "assistant"):
        raise ValueError("review must distinguish human and assistant reviewers")
    now = datetime.datetime.now(datetime.timezone.utc)
    for field in ("reviewed_at", "expires_at"):
        instant = datetime.datetime.fromisoformat(value[field].replace("Z", "+00:00"))
        if instant.tzinfo is None:
            raise ValueError("review timestamps require UTC offsets")
        if (field == "expires_at" and instant <= now) or (
            field == "reviewed_at" and instant > now
        ):
            raise ValueError("qualitative review expired or was recorded in the future")
    evidence = {}
    for name in REVIEW_CHECKS:
        check = value.get("checks", {}).get(name, {})
        if (
            check.get("passed") is not True
            or not str(check.get("notes", "")).strip()
            or not check.get("evidence")
        ):
            raise ValueError(f"review lacks actual passing evidence for {name}")
        for item in check["evidence"]:
            evidence_path = Path(item)
            if not evidence_path.is_absolute():
                evidence_path = ROOT / evidence_path
            if evidence_path.is_symlink() or not evidence_path.is_file():
                raise ValueError(f"review evidence unavailable: {evidence_path}")
            evidence[str(evidence_path)] = sha256(evidence_path)
    return {"record": value, "review_sha256": sha256(path), "evidence": evidence}


def inputs(
    gate: str, source: str, manifest: dict[str, object], tools: dict[str, str]
) -> dict[str, object]:
    value = {
        "schema_version": 1,
        "gate": gate,
        "gate_runner_sha256": sha256(Path(__file__)),
        "source_sha256": source,
        "lock_sha256": sha256(ROOT / "Cargo.lock"),
        "artifact_sha256": manifest["artifact_sha256"],
        "manifest_sha256": sha256(artifact_dir() / "manifest.json"),
        "target": TARGET,
        "tools": tools,
        "host": {
            "system": platform.system(),
            "release": platform.release(),
            "machine": platform.machine(),
        },
        "environment": {
            key: os.environ.get(key, "")
            for key in (
                "TEMPER_BROWSER",
                "TEMPER_BUILD_ENGINE",
                "TEMPER_CACHE_NAMESPACE",
                "BUILDKIT_HOST",
            )
        },
    }
    if gate == "review":
        value["review"] = review(source, str(manifest["artifact_sha256"]))
    return value


def reusable(path: Path, identity: dict[str, object]) -> bool:
    if not path.is_file():
        return False
    try:
        value = json.loads(path.read_text())
        if (
            not isinstance(value, dict)
            or type(value.get("schema_version")) is not int
            or value["schema_version"] != 1
        ):
            return False
        if value.get("status") != "passed" or value.get("inputs") != identity:
            return False
        if not isinstance(value.get("evidence"), dict):
            return False
        expiry = datetime.datetime.fromisoformat(value["expires_at"])
        if expiry <= datetime.datetime.now(datetime.timezone.utc):
            return False
        for name, digest in value["evidence"].items():
            evidence = Path(name)
            if (
                evidence.is_symlink()
                or not evidence.is_file()
                or sha256(evidence) != digest
            ):
                return False
        return bool(value["evidence"])
    except (ValueError, KeyError, OSError, TypeError):
        return False


def execute(gate: str, evidence: Path, manifest: dict[str, object]) -> object:
    if gate == "release-build":
        return {
            "export": str(artifact_dir()),
            "manifest": validate(
                artifact_dir(), source_digest(), sha256(ROOT / "Cargo.lock")
            ),
        }
    results: dict[str, object] = {}
    if gate in COMPILED or gate in FORMAL:
        target = "formal-export" if gate in FORMAL else "checks-export"
        results["buildkit"] = build(
            arguments().parse_args(
                [
                    "--target",
                    target,
                    "--gate",
                    gate,
                    "--output",
                    str(evidence / "checks"),
                ]
            )
        )
        if gate in FORMAL:
            formal_receipt = json.loads(
                (evidence / "checks" / f"{gate}.json").read_text()
            )
            if formal_receipt.get("artifact_sha256") != manifest["artifact_sha256"]:
                raise ValueError(
                    "formal proof ran against a different release artifact"
                )
    if gate in CLI:
        import host_tools

        results["host_tools"] = host_tools.provisioned_identity()
        results["cli"] = run(
            host_tools.command(
                [
                    "dev/cli_checks.py",
                    "--binary",
                    str(artifact_dir() / "temper"),
                    "--gate",
                    gate,
                    "--output",
                    str(evidence / "cli"),
                ]
            ),
            evidence / "cli.log",
            env=host_tools.environment(),
            timeout=3600,
        )
    if gate == "release-smoke":
        from container_checks import offline_smoke, tooling

        results["offline"] = offline_smoke(
            artifact_dir(), evidence / "network-none", tooling(evidence)
        )
        from artifact import install

        prefix = evidence / "installation"
        install(artifact_dir(), prefix)
        install(artifact_dir(), prefix)
        results["host"] = run(
            [
                "python3",
                "dev/smoke.py",
                "--binary",
                str(prefix / "bin/temper"),
                "--profile",
                "all",
                "--output",
                str(evidence / "host"),
            ],
            evidence / "host.log",
            timeout=3600,
        )
    elif gate == "container":
        from container_checks import matrix

        results["matrix"] = matrix(evidence / "matrix")
    elif gate == "review":
        results["review"] = review(source_digest(), str(manifest["artifact_sha256"]))
    if not results:
        raise ValueError(f"no gate implementation for {gate}")
    return results


def execution_logs(value: object) -> dict[str, str]:
    inventory: dict[str, str] = {}
    if isinstance(value, dict):
        for key, child in value.items():
            if key == "log" and isinstance(child, str) and Path(child).is_absolute():
                inventory[child] = sha256(Path(child))
            else:
                inventory.update(execution_logs(child))
    elif isinstance(value, list):
        for child in value:
            inventory.update(execution_logs(child))
    return inventory


def gate_once(
    gate: str,
    source: str,
    manifest: dict[str, object],
    tools: dict[str, str],
    force: bool,
) -> Path:
    identity = inputs(gate, source, manifest, tools)
    key = hashlib.sha256(
        json.dumps(identity, sort_keys=True, separators=(",", ":")).encode()
    ).hexdigest()
    directory = STATE / "receipts" / source / str(manifest["artifact_sha256"])
    receipt = directory / f"{gate}-{key}.json"
    with lock(directory / f"{gate}.lock"):
        if not force and reusable(receipt, identity):
            print(
                json.dumps({"gate": gate, "status": "reused", "receipt": str(receipt)}),
                flush=True,
            )
            return receipt
        receipt.unlink(missing_ok=True)
        evidence = STATE / "evidence" / source / f"{gate}-{uuid.uuid4().hex}"
        evidence.mkdir(parents=True)
        started = datetime.datetime.now(datetime.timezone.utc)
        try:
            result = execute(gate, evidence, manifest)
            if source_digest() != source:
                raise ValueError(
                    "source changed while gate ran; no pass receipt issued"
                )
            validate(artifact_dir(), source, str(manifest["lock_sha256"]))
            if sha256(artifact_dir() / "temper") != manifest["artifact_sha256"]:
                raise ValueError("export changed during gate")
            if tool_identity() != tools:
                raise ValueError("qualification tooling changed during the gate")
            atomic_json(evidence / "result.json", result)
            inventory = {
                str(path): sha256(path)
                for path in sorted(evidence.rglob("*"))
                if path.is_file()
            }
            inventory.update(execution_logs(result))
            expires = started + datetime.timedelta(
                days=1 if gate == "dependencies" else 30
            )
            if gate == "review":
                expires = min(
                    expires,
                    datetime.datetime.fromisoformat(
                        identity["review"]["record"]["expires_at"].replace(
                            "Z", "+00:00"
                        )
                    ),
                )
            atomic_json(
                receipt,
                {
                    "schema_version": 1,
                    "status": "passed",
                    "inputs": identity,
                    "started_at": started.isoformat(),
                    "completed_at": datetime.datetime.now(
                        datetime.timezone.utc
                    ).isoformat(),
                    "expires_at": expires.isoformat(),
                    "evidence": inventory,
                },
            )
            print(
                json.dumps({"gate": gate, "status": "passed", "receipt": str(receipt)}),
                flush=True,
            )
            return receipt
        except BaseException as error:
            atomic_json(
                evidence / "failure.json",
                {
                    "schema_version": 1,
                    "status": "interrupted"
                    if isinstance(error, KeyboardInterrupt)
                    else "failed",
                    "inputs": identity,
                    "error": str(error),
                },
            )
            raise


def ensure_artifact(source: str) -> dict[str, object]:
    try:
        record = validate(artifact_dir(), source, sha256(ROOT / "Cargo.lock"))
        if record["dockerfile_sha256"] == sha256(ROOT / "Dockerfile"):
            return record
    except (FileNotFoundError, ValueError, KeyError, json.JSONDecodeError):
        pass
    build(arguments().parse_args([]))
    return validate(artifact_dir(), source, sha256(ROOT / "Cargo.lock"))


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "gate", choices=(*REQUIRED, "qualify", "identity", "review-template")
    )
    parser.add_argument(
        "--force",
        action="store_true",
        help="execute even if an identical valid receipt exists",
    )
    args = parser.parse_args()
    source = source_digest()
    if args.gate in ("identity", "review-template"):
        record = (
            validate(artifact_dir(), source)
            if (artifact_dir() / "manifest.json").exists()
            else {}
        )
        value: dict[str, object] = {
            "source_sha256": source,
            "artifact_sha256": record.get("artifact_sha256"),
            "artifact_directory": str(artifact_dir()),
        }
        if args.gate == "review-template":
            value.update(
                reviewer="",
                reviewer_kind="",
                reviewed_at="",
                expires_at="",
                checks={
                    name: {"passed": False, "notes": "", "evidence": []}
                    for name in REVIEW_CHECKS
                },
            )
        print(json.dumps(value, indent=2, sort_keys=True))
        return
    if os.environ.get("TEMPER_IN_CONTAINER") == "1":
        if args.gate not in COMPILED:
            raise ValueError(
                "tooling containers support build-compatible gates only; qualify runs on the owner host"
            )
        from checks import main as check_main

        sys.argv = ["dev/checks.py", args.gate]
        check_main()
        print(
            json.dumps(
                {
                    "gate": args.gate,
                    "source_sha256": source,
                    "artifact_sha256": None,
                    "scope": "development check, not release qualification",
                }
            )
        )
        return
    with lock(STATE / "qualification.lock"):
        if args.gate == "qualify":
            (STATE / "qualification.json").unlink(missing_ok=True)
        manifest = ensure_artifact(source)
        tools = tool_identity()
        selected = REQUIRED if args.gate == "qualify" else (args.gate,)
        receipts = {
            gate: gate_once(gate, source, manifest, tools, args.force)
            for gate in selected
        }
        if args.gate == "qualify":
            # Recheck every receipt at the aggregation boundary; mandatory
            # omissions, changed evidence and interrupted gates cannot qualify.
            if tool_identity() != tools or source_digest() != source:
                raise ValueError("candidate or tooling changed before qualification")
            for gate, receipt in receipts.items():
                if not reusable(receipt, inputs(gate, source, manifest, tools)):
                    raise ValueError(
                        f"required receipt invalid at qualification: {gate}"
                    )
            destination = STATE / "qualification.json"
            atomic_json(
                destination,
                {
                    "schema_version": 1,
                    "status": "qualified",
                    "source_sha256": source,
                    "artifact_sha256": manifest["artifact_sha256"],
                    "artifact_directory": str(artifact_dir()),
                    "required_gates": list(REQUIRED),
                    "receipts": {
                        gate: {"path": str(path), "sha256": sha256(path)}
                        for gate, path in receipts.items()
                    },
                    "publication": "none",
                },
            )
            print(
                json.dumps(
                    {
                        "status": "qualified",
                        "qualification": str(destination),
                        "artifact": str(artifact_dir() / "temper"),
                    }
                )
            )
