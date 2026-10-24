"""Build captured sources outside the snapshot, with a UTF-8 compiler boundary."""

import hashlib
import json
import os
from pathlib import Path
import py_compile
import shutil
import subprocess
import sys
import tempfile


def native(path):
    raw = os.fsencode(path)
    try:
        return raw.decode("utf-8")
    except UnicodeDecodeError:
        return {"unix_bytes": list(raw)}


def compiler_environment(root):
    # Cargo/rustc require Unicode environment values even when the OS does not.
    # Deliberately inherit compiler configuration, not application/user session
    # state. Never repair an unsupported tool path with replacement characters.
    names = {
        "PATH",
        "LD_LIBRARY_PATH",
        "LIBRARY_PATH",
        "CC",
        "CXX",
        "AR",
        "LD",
        "CFLAGS",
        "CXXFLAGS",
        "CPPFLAGS",
        "LDFLAGS",
        "SOURCE_DATE_EPOCH",
        "NUM_JOBS",
        "MAKEFLAGS",
        "TEMPER_PROCESS_OWNER",
    }
    prefixes = (
        "CARGO_",
        "RUST",
        "CC_",
        "CXX_",
        "AR_",
        "LD_",
        "PKG_CONFIG",
        "LLVM_",
        "LIBCLANG_",
        "OPENSSL_",
    )
    environment = {
        key: value
        for key, value in os.environ.items()
        if key in names or key.startswith(prefixes)
    }
    original_home = Path.home()
    environment.setdefault("CARGO_HOME", str(original_home / ".cargo"))
    environment.setdefault("RUSTUP_HOME", str(original_home / ".rustup"))
    for key, value in environment.items():
        try:
            key.encode("utf-8")
            value.encode("utf-8")
        except UnicodeEncodeError:
            raise SystemExit(
                f"Rust compiler configuration {key!r} is not UTF-8; configure a UTF-8 toolchain/cache path. "
                "Pack and workspace paths may contain arbitrary native bytes."
            )
    for key, name in {
        "HOME": "home",
        "TMPDIR": "tmp",
        "XDG_CONFIG_HOME": "config",
        "XDG_CACHE_HOME": "cache",
        "XDG_DATA_HOME": "data",
        "XDG_STATE_HOME": "state",
    }.items():
        directory = root / name
        directory.mkdir()
        environment[key] = str(directory)
    environment.update(LC_ALL="C.UTF-8", LANG="C.UTF-8", TERM="dumb", NO_COLOR="1")
    return environment


def source_hashes(root):
    return {
        path.relative_to(root).as_posix(): hashlib.sha256(path.read_bytes()).hexdigest()
        for path in sorted(root.rglob("*"))
        if path.is_file()
    }


def build_rust(source, output):
    # This is a real copied build input, not a procfs alias or lossy spelling of
    # the original path. Cargo itself rejects opaque paths, so both source and
    # target must live under a known UTF-8 compiler-owned temporary directory.
    # Managed runs inherit supervisor-owned scratch, so SIGKILL of this adapter
    # cannot abandon its source copy. Direct author execution owns its tempdir.
    scratch = os.environ.get("TEMPER_BUILD_SCRATCH", "/tmp")
    with tempfile.TemporaryDirectory(
        prefix="temper-rust-build-", dir=scratch
    ) as directory:
        root = Path(directory).resolve()
        try:
            str(root).encode("utf-8")
        except UnicodeEncodeError:
            raise SystemExit(
                "Rust build scratch directory must resolve to a UTF-8 path"
            )
        workspace, target = root / "workspace", root / "target"
        hashes = source_hashes(source)
        shutil.copytree(source, workspace)
        if source_hashes(workspace) != hashes:
            raise SystemExit("Rust build copy does not match captured sources")
        environment = compiler_environment(root)
        provenance = {
            "schema_version": 1,
            "source_root": native(source),
            "compiled_source_root": str(workspace),
            "target_root": str(target),
            "diagnostic_prefix": ".",
            "source_sha256": hashes,
            "environment_policy": "UTF-8 compiler configuration only; isolated HOME/XDG/TMPDIR; no application/session environment",
            "compiler_environment_names": sorted(environment),
        }
        (output / "build-inputs.json").write_text(
            json.dumps(provenance, indent=2) + "\n"
        )
        completed = subprocess.run(
            [
                "cargo",
                "rustc",
                "--locked",
                "--offline",
                "--release",
                "--message-format=json",
                "--bin",
                "tinyredis",
                "--manifest-path",
                "Cargo.toml",
                "--target-dir",
                str(target),
                "--",
                f"--remap-path-prefix={workspace}=.",
            ],
            cwd=workspace,
            env=environment,
        )
        if source_hashes(workspace) != hashes:
            raise SystemExit("Rust build changed its copied immutable sources")
        completed.check_returncode()
        shutil.copyfile(target / "release/tinyredis", output / "tinyredis")
        (output / "tinyredis").chmod(0o755)


language, source, output = sys.argv[1:]
source, output = Path(source).resolve(), Path(output).resolve()
if output == source or output.is_relative_to(source):
    raise SystemExit("Build output must be outside the source snapshot")
output.mkdir(parents=True, exist_ok=True)
if language == "python":
    shutil.copyfile(source / "main.py", output / "main.py")
    py_compile.compile(
        str(output / "main.py"), cfile=str(output / "main.pyc"), doraise=True
    )
elif language == "rust":
    build_rust(source, output)
else:
    raise SystemExit("Unknown profile")
