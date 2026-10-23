"""Candidate identity, bounded process logs and guarded owned infrastructure."""

from __future__ import annotations

import contextlib
import fcntl
import hashlib
import json
import os
import selectors
import shutil
import signal
import subprocess
import sys
import threading
import time
from pathlib import Path
from typing import Iterator

ROOT = Path(__file__).resolve().parent.parent
STATE = ROOT / ".temper"
TARGET = "x86_64-unknown-linux-musl"
TOOLCHAIN = "1.98.0"
EXCLUDED = {
    ".git",
    ".temper",
    "target",
    "dist",
    "evidence",
    "__pycache__",
    ".ruff_cache",
    ".pytest_cache",
    ".venv",
    ".idea",
    ".vscode",
    ".ssh",
    ".aws",
    ".tlacache",
}
LOG_LIMIT = 16 * 1024 * 1024
CANCELLED = threading.Event()


def artifact_dir() -> Path:
    return Path(
        os.environ.get("TEMPER_ARTIFACT_DIR", ROOT / "dist/candidate")
    ).resolve()


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def files(root: Path = ROOT) -> Iterator[Path]:
    artifact = artifact_dir()
    for directory, directories, names in os.walk(root, followlinks=False):
        parent = Path(directory)
        directories[:] = sorted(
            name
            for name in directories
            if name not in EXCLUDED
            and parent / name != artifact
            and not (
                parent == artifact.parent and name.startswith(f".{artifact.name}-")
            )
        )
        for name in directories + sorted(names):
            path = parent / name
            if path.is_symlink():
                raise ValueError(f"source symlink rejected: {path}")
        for name in sorted(names):
            if parent == artifact.parent and name == f".{artifact.name}.build.lock":
                continue
            if (
                name in EXCLUDED
                or name.endswith((".pyc", ".log", ".swp", ".pem", ".key"))
                or name in (".env", ".netrc", ".npmrc")
                or name.startswith(".env.")
            ):
                continue
            path = parent / name
            if not path.is_file():
                raise ValueError(f"nonregular source input: {path}")
            yield path


def source_digest(root: Path = ROOT) -> str:
    digest = hashlib.sha256()
    for path in sorted(files(root)):
        relative = path.relative_to(root).as_posix().encode()
        digest.update(len(relative).to_bytes(8, "big"))
        digest.update(relative)
        digest.update(bytes([bool(path.stat().st_mode & 0o111)]))
        digest.update(path.stat().st_size.to_bytes(8, "big"))
        digest.update(bytes.fromhex(sha256(path)))
    return digest.hexdigest()


def snapshot(destination: Path) -> str:
    before = source_digest()
    for source in files():
        target = destination / source.relative_to(ROOT)
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(source, target)
    if source_digest() != before or source_digest(destination) != before:
        raise ValueError("source changed while freezing build context")
    return before


def atomic_json(path: Path, value: object) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_name(f".{path.name}.{os.getpid()}.tmp")
    with temporary.open("w") as stream:
        json.dump(value, stream, sort_keys=True, indent=2)
        stream.write("\n")
        stream.flush()
        os.fsync(stream.fileno())
    temporary.replace(path)
    descriptor = os.open(path.parent, os.O_DIRECTORY)
    try:
        os.fsync(descriptor)
    finally:
        os.close(descriptor)


@contextlib.contextmanager
def lock(path: Path) -> Iterator[None]:
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("a") as stream:
        fcntl.flock(stream, fcntl.LOCK_EX)
        yield


def capture(
    argv: list[str], cwd: Path = ROOT, env: dict[str, str] | None = None
) -> str:
    result = subprocess.run(
        argv,
        cwd=cwd,
        env=env,
        check=False,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        timeout=120,
    )
    if result.returncode:
        detail = (result.stderr or result.stdout)[-8192:].strip()
        raise RuntimeError(f"{argv!r} exited {result.returncode}: {detail}")
    return result.stdout.strip()


def run(
    argv: list[str],
    log: Path,
    *,
    cwd: Path = ROOT,
    env: dict[str, str] | None = None,
    timeout: int = 7200,
    cancellable: bool = True,
) -> dict[str, object]:
    """Drain bounded output; terminate the whole process group on timeout/cancel."""
    log.parent.mkdir(parents=True, exist_ok=True)
    started = time.monotonic()
    stored = 0
    truncated = False
    with log.open("wb") as output, selectors.DefaultSelector() as selector:
        process = subprocess.Popen(
            argv,
            cwd=cwd,
            env=env,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            start_new_session=True,
        )
        try:
            if process.stdout is None:
                raise RuntimeError("missing child stdout")
            selector.register(process.stdout, selectors.EVENT_READ)
            while selector.get_map():
                if cancellable and CANCELLED.is_set():
                    raise KeyboardInterrupt
                if time.monotonic() - started > timeout:
                    raise TimeoutError(f"command deadline exceeded: {argv[0]}")
                for key, _ in selector.select(timeout=0.25):
                    block = os.read(key.fd, 65536)
                    if not block:
                        selector.unregister(key.fileobj)
                        continue
                    remaining = max(0, LOG_LIMIT - stored)
                    output.write(block[:remaining])
                    stored += min(remaining, len(block))
                    truncated |= len(block) > remaining
            status = process.wait(timeout=10)
        except BaseException:
            try:
                os.killpg(process.pid, signal.SIGTERM)
                process.wait(timeout=3)
            except subprocess.TimeoutExpired:
                os.killpg(process.pid, signal.SIGKILL)
                process.wait()
            except ProcessLookupError:
                pass
            raise
        finally:
            if process.stdout is not None:
                process.stdout.close()
    result = {
        "argv": argv,
        "exit_code": status,
        "duration_seconds": round(time.monotonic() - started, 3),
        "log": str(log),
        "log_sha256": sha256(log),
        "log_truncated": truncated,
    }
    if status != 0:
        # Failed BuildKit RUN layers cannot export /evidence; mirror the bounded
        # capture so the host build receipt retains the actual causal output.
        with log.open("rb") as failed:
            shutil.copyfileobj(failed, sys.stderr.buffer)
        sys.stderr.buffer.flush()
        raise RuntimeError(f"command exited {status}; evidence: {log}")
    return result


def admission() -> dict[str, object]:
    infra = Path(os.environ.get("TEMPER_CI_INFRA", "/home/tarek/workspace/ci-infra"))
    state = Path(
        os.environ.get("TEMPER_CI_STATE", Path.home() / ".local/share/buildbot-ci")
    )
    environment = {**os.environ, "PYTHONPATH": str(infra), "DOCKER_CONTEXT": "default"}
    observation = json.loads(
        capture(
            ["python3", "-m", "ci_infra", "--state", str(state), "storage-check"],
            cwd=infra,
            env=environment,
        )
    )
    daemon = capture(["docker", "--context", "default", "info", "--format", "{{.ID}}"])
    if observation["storage"]["daemon_id"] != daemon:
        raise ValueError(
            "owned NVMe daemon identity mismatch; no provisioning or migration attempted"
        )
    return observation


def install_signal_handlers() -> None:
    def interrupt(_signum: int, _frame: object) -> None:
        CANCELLED.set()
        raise KeyboardInterrupt

    signal.signal(signal.SIGTERM, interrupt)
    signal.signal(signal.SIGINT, interrupt)


def tool_identity(engine: str | None = None) -> dict[str, str]:
    result = {
        "dockerfile_sha256": sha256(ROOT / "Dockerfile"),
        "toolchain": TOOLCHAIN,
        "target": TARGET,
        "python": capture(["python3", "--version"]),
        "git": capture(["git", "--version"]),
        "docker": capture(
            ["docker", "--context", "default", "version", "--format", "{{json .}}"]
        ),
        "buildx": capture(["docker", "buildx", "version"]),
        "compose": capture(["docker", "compose", "version", "--short"]),
    }
    result["host_rustc"] = capture(["rustc", f"+{TOOLCHAIN}", "--version", "--verbose"])
    result["host_cargo"] = capture(["cargo", f"+{TOOLCHAIN}", "--version"])
    from host_tools import identity as host_tool_identity

    result["host_tools"] = json.dumps(host_tool_identity(), sort_keys=True)
    if (engine or os.environ.get("TEMPER_BUILD_ENGINE", "buildx")) == "buildctl":
        result["buildctl"] = capture(["buildctl", "--version"])
        result["buildkit_host"] = os.environ.get("BUILDKIT_HOST", "")
        worker = os.environ.get("TEMPER_BUILDKIT_CONTAINER")
        if worker:
            result["buildkit_worker_image"] = capture(
                [
                    "docker",
                    "--context",
                    "default",
                    "inspect",
                    worker,
                    "--format",
                    "{{.Image}}",
                ]
            )
    return result
