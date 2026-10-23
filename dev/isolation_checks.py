"""Real copied-workspace release and project-scoped Compose isolation probes."""

from __future__ import annotations

import concurrent.futures
import contextlib
import json
import os
import re
import shutil
import tempfile
import time
import uuid
from pathlib import Path

from artifact import validate
from common import LOG_LIMIT, STATE, atomic_json, run, sha256, snapshot, source_digest
from compose_impl import command, environment


def preserve_build_evidence(workspace: Path, evidence: Path) -> None:
    """Keep bounded child receipts/logs even when a frozen workspace is removed."""
    for path in sorted((workspace / ".temper/builds").glob("*/*")):
        if path.name not in ("build.log", "build.json", "failure.json"):
            continue
        destination = evidence / "builds" / path.parent.name / path.name
        destination.parent.mkdir(parents=True, exist_ok=True)
        with path.open("rb") as source, destination.open("wb") as output:
            output.write(source.read(LOG_LIMIT))


@contextlib.contextmanager
def frozen_workspace(evidence: Path):
    with tempfile.TemporaryDirectory(prefix="matrix-source-", dir=STATE) as directory:
        workspace = Path(directory)
        snapshot(workspace)
        try:
            yield workspace
        finally:
            preserve_build_evidence(workspace, evidence)


def copied_release(
    workspace: Path,
    evidence: Path,
    namespace: str,
    expected: str,
    marker: str,
    other_marker: str,
) -> dict[str, object]:
    evidence.mkdir(parents=True, exist_ok=True)
    output = evidence / "artifact"
    started = time.monotonic_ns()
    try:
        execution = run(
            [
                "python3",
                str(workspace / "dev/build"),
                "--output",
                str(output),
                "--cache-namespace",
                namespace,
                "--no-cache-filter",
                "release-build",
            ],
            evidence / "release.log",
            cwd=workspace,
        )
        finished = time.monotonic_ns()
        artifact = validate(output, expected, sha256(workspace / "Cargo.lock"))
        if source_digest(workspace) != expected:
            raise ValueError("copied workspace changed during its release build")
        binary = (output / "temper").read_bytes()
        if marker.encode() not in binary or other_marker.encode() in binary:
            raise ValueError("release does not embed only its own workspace marker")
        result = {
            "workspace": str(workspace),
            "source_sha256": expected,
            "cache_namespace": namespace,
            "artifact": artifact,
            "marker": marker,
            "other_marker_absent": True,
            "execution": execution,
            "started_monotonic_ns": started,
            "finished_monotonic_ns": finished,
        }
        atomic_json(evidence / "identity.json", result)
        return result
    finally:
        preserve_build_evidence(workspace, evidence)


def concurrent_releases(evidence: Path, namespace: str) -> list[dict[str, object]]:
    evidence.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="matrix-releases-", dir=STATE) as directory:
        workspaces = [Path(directory) / str(index) for index in range(2)]
        markers = [f"Temper isolated lesson {uuid.uuid4().hex}" for _ in workspaces]
        sources = []
        for index, workspace in enumerate(workspaces):
            snapshot(workspace)
            lesson = next(iter(sorted((workspace / "catalog").rglob("*.md"))), None)
            if lesson is None:
                raise ValueError("isolation probe needs an embedded catalogue lesson")
            with lesson.open("ab") as stream:
                stream.write(f"\n{markers[index]}\n".encode())
            # Cargo's mtime heuristic must not defeat the source-content guard.
            os.utime(lesson, ns=(1, 1))
            sources.append(source_digest(workspace))
            destination = evidence / str(index)
            destination.mkdir()
            shutil.copyfile(lesson, destination / "mutated-lesson.md")
            atomic_json(
                destination / "source.json",
                {
                    "workspace": str(workspace),
                    "source_sha256": sources[-1],
                    "lesson": str(lesson.relative_to(workspace)),
                    "lesson_sha256": sha256(lesson),
                    "marker": markers[index],
                    "cache_namespace": namespace,
                },
            )
        with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
            pending = [
                pool.submit(
                    copied_release,
                    workspace,
                    evidence / str(index),
                    namespace,
                    sources[index],
                    markers[index],
                    markers[1 - index],
                )
                for index, workspace in enumerate(workspaces)
            ]
            results = [future.result() for future in pending]
        if max(result["started_monotonic_ns"] for result in results) >= min(
            result["finished_monotonic_ns"] for result in results
        ):
            raise ValueError("copied-workspace release executions did not overlap")
        if sources[0] == sources[1] or (
            results[0]["artifact"]["artifact_sha256"]
            == results[1]["artifact"]["artifact_sha256"]
        ):
            raise ValueError("independent source variants returned the same identity")
        atomic_json(evidence / "concurrent.json", results)
        return results


# Requests and responses travel through each workspace's own bind mount. Each
# response requires fresh writes to both the workspace and its project volume.
COMPOSE_PROBE = """import json, os, time
from pathlib import Path
root = Path('/work/.temper/isolation')
root.mkdir(parents=True, exist_ok=True)
uid = os.getuid()
assert uid != 0, 'tooling must run nonroot'
previous = None
count = 0
deadline = time.monotonic() + 600
while time.monotonic() < deadline:
    request = root / 'request.json'
    if request.exists():
        data = json.loads(request.read_text())
        if data['challenge'] != previous:
            for directory in (root, Path('/cache/target'), Path('/cache/cargo')):
                directory.mkdir(parents=True, exist_ok=True)
                path = directory / ('temper-isolation-' + data['owner'])
                path.write_text(data['challenge'])
                assert path.stat().st_uid == uid
                assert path.read_text() == data['challenge']
                path.unlink()
            count += 1
            response = dict(data, uid=uid, count=count, pid=os.getpid())
            temporary = root / 'response.tmp'
            temporary.write_text(json.dumps(response))
            temporary.replace(root / 'response.json')
            print(json.dumps(response), flush=True)
            previous = data['challenge']
    time.sleep(0.05)
raise RuntimeError('isolation probe exceeded lifetime')
"""


def compose_operation(
    project: dict[str, object],
    arguments: list[str],
    name: str,
    *,
    cleanup: bool = False,
) -> dict[str, object]:
    return run(
        command(
            ["--file", str(project["override"]), *arguments],
            env=project["env"],
            root=project["root"],
        ),
        project["evidence"] / f"{name}.log",
        cwd=project["root"],
        env=project["env"],
        timeout=120,
        cancellable=not cleanup,
    )


def challenge(project: dict[str, object], phase: str) -> dict[str, object]:
    directory = project["root"] / ".temper/isolation"
    request = {"owner": project["name"], "challenge": uuid.uuid4().hex}
    atomic_json(project["evidence"] / f"{phase}-request.json", request)
    atomic_json(directory / "request.json", request)
    deadline = time.monotonic() + 60
    while time.monotonic() < deadline:
        try:
            response = json.loads((directory / "response.json").read_text())
        except FileNotFoundError:
            response = None
        if response is not None and response.get("challenge") == request["challenge"]:
            if (
                response.get("owner") != project["name"]
                or response.get("uid") != os.getuid()
            ):
                raise ValueError("Compose response crossed workspace/user boundaries")
            if response["uid"] == 0:
                raise ValueError("Compose tooling ran as root")
            atomic_json(project["evidence"] / f"{phase}.json", response)
            return response
        time.sleep(0.05)
    raise TimeoutError(f"Compose readiness/work response missing for {project['name']}")


def compose_project(workspace: Path, evidence: Path, image: str) -> dict[str, object]:
    snapshot(workspace)
    evidence.mkdir(parents=True, exist_ok=True)
    values = environment(root=workspace)
    values["TEMPER_TOOLING_IMAGE"] = image
    override = workspace / ".temper/isolation-compose.json"
    atomic_json(
        override,
        {
            "services": {
                "tooling": {
                    "command": ["python3", "-u", "-c", COMPOSE_PROBE],
                }
            }
        },
    )
    project = {
        "root": workspace,
        "env": values,
        "override": override,
        "name": values["COMPOSE_PROJECT_NAME"],
        "evidence": evidence,
    }
    compose_operation(project, ["config", "--format", "json"], "config")
    configuration = json.loads((evidence / "config.log").read_text())
    project["volumes"] = [
        volume["name"] for volume in configuration.get("volumes", {}).values()
    ]
    atomic_json(
        evidence / "project.json",
        {
            "workspace": str(workspace),
            "project": project["name"],
            "source_sha256": source_digest(workspace),
            "uid": os.getuid(),
            "volumes": project["volumes"],
        },
    )
    return project


def cleanup_projects(projects: list[dict[str, object]]) -> None:
    failures = []
    for project in projects:
        try:
            compose_operation(
                project,
                ["logs", "--no-color", "--tail", "200"],
                "compose",
                cleanup=True,
            )
        except Exception as error:
            failures.append(str(error))
        try:
            compose_operation(project, ["down", "--volumes"], "down", cleanup=True)
        except Exception as error:
            failures.append(str(error))
    if failures:
        raise RuntimeError("owned Compose cleanup failed: " + "; ".join(failures))


def require_unused_project(project: dict[str, object]) -> None:
    # Check all resource kinds before declaring ownership; even an unused
    # preexisting volume must never be adopted and removed by this probe.
    for resource in ("container", "volume", "network"):
        log = project["evidence"] / f"before-{resource}.log"
        arguments = ["docker", "--context", "default", resource, "ls", "--quiet"]
        if resource == "container":
            arguments.append("--all")
        arguments += ["--filter", f"label=com.docker.compose.project={project['name']}"]
        run(arguments, log, timeout=30)
        if log.read_text().strip():
            raise ValueError(f"refusing to adopt existing Compose {resource} resources")
    # Unlabelled volumes with actual configured names must not be adopted either.
    for index, name in enumerate(project["volumes"]):
        log = project["evidence"] / f"before-volume-name-{index}.log"
        run(
            [
                "docker",
                "--context",
                "default",
                "volume",
                "ls",
                "--quiet",
                "--filter",
                f"name=^{re.escape(name)}$",
            ],
            log,
            timeout=30,
        )
        if log.read_text().strip():
            raise ValueError("refusing to adopt an existing named Compose volume")


def compose_isolation(evidence: Path, image: str) -> dict[str, object]:
    evidence.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="matrix-compose-", dir=STATE) as directory:
        projects = [
            compose_project(Path(directory) / str(index), evidence / str(index), image)
            for index in range(2)
        ]
        if projects[0]["name"] == projects[1]["name"]:
            raise ValueError("independent workspaces derived the same Compose project")
        owned = []
        try:
            for project in projects:
                require_unused_project(project)
                owned.append(project)
            with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
                pending = [
                    pool.submit(
                        compose_operation,
                        project,
                        ["up", "--detach", "--no-build", "tooling"],
                        "up",
                    )
                    for project in projects
                ]
                for future in pending:
                    future.result()
            ready = [challenge(project, "ready") for project in projects]
            both_live = challenge(projects[0], "both-live")
            if (
                both_live["pid"] != ready[0]["pid"]
                or both_live["count"] <= ready[0]["count"]
            ):
                raise ValueError(
                    "first Compose process did not remain ready alongside its peer"
                )
            compose_operation(
                projects[0], ["logs", "--no-color", "--tail", "200"], "before-stop"
            )
            compose_operation(projects[0], ["down", "--volumes"], "stop-first")
            compose_operation(projects[0], ["ps", "--all", "--quiet"], "stopped")
            if (projects[0]["evidence"] / "stopped.log").read_text().strip():
                raise ValueError("first Compose project did not stop")
            after = challenge(projects[1], "after-peer-stop")
            if after["count"] <= ready[1]["count"] or after["pid"] != ready[1]["pid"]:
                raise ValueError("surviving Compose process did not continue its work")
            compose_operation(
                projects[1], ["ps", "--status", "running", "--quiet"], "survivor"
            )
            if not (projects[1]["evidence"] / "survivor.log").read_text().strip():
                raise ValueError("second Compose project is no longer running")
            result = {
                "projects": [project["name"] for project in projects],
                "ready": ready,
                "both_live": both_live,
                "after_peer_stop": after,
                "nonroot_cache_writable": True,
                "peer_stop_isolated": True,
            }
            atomic_json(evidence / "isolation.json", result)
            return result
        finally:
            cleanup_projects(owned)
