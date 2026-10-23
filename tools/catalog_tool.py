#!/usr/bin/env python3
"""Authoring/conformance tooling for trusted local Temper packs, not the trainer application."""

import argparse
import base64
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import uuid

IGNORED = {".git", "target", "__pycache__", ".temper"}
ID = re.compile(r"[a-z0-9]+(?:-[a-z0-9]+)*\Z")


def read_json(path):
    def unique_pairs(items):
        result = {}
        for key, value in items:
            if key in result:
                raise ValueError(f"Duplicate JSON key: {key}")
            result[key] = value
        return result

    return json.loads(Path(path).read_text(), object_pairs_hook=unique_pairs)


def inside(root, relative, directory=False):
    if not isinstance(relative, str) or not relative or Path(relative).is_absolute():
        raise ValueError(f"Expected a relative path: {relative!r}")
    path = root / relative
    if ".." in Path(relative).parts or not path.resolve().is_relative_to(
        root.resolve()
    ):
        raise ValueError(f"Path escapes pack: {relative}")
    if not (path.is_dir() if directory else path.is_file()):
        raise ValueError(f"Missing {'directory' if directory else 'file'}: {relative}")
    return path


def digest_tree(root, exclude_generated=False):
    digest = hashlib.sha256()
    for path in sorted(root.rglob("*")):
        relative = path.relative_to(root)
        if exclude_generated and any(part in IGNORED for part in relative.parts):
            continue
        if path.is_symlink():
            raise ValueError(
                f"Symlinks are not supported in v1 packs/snapshots: {relative}"
            )
        if path.is_file():
            data = path.read_bytes()
            name = relative.as_posix().encode()
            executable = b"x" if path.stat().st_mode & 0o111 else b"-"
            digest.update(str(len(name)).encode() + b":" + name + executable)
            digest.update(str(len(data)).encode() + b":" + data)
    return "sha256:" + digest.hexdigest()


def keys(value, expected, context):
    if not isinstance(value, dict) or set(value) != set(expected):
        raise ValueError(f"Wrong keys in {context}; expected {sorted(expected)}")


def argv(value):
    if (
        not isinstance(value, list)
        or not value
        or any(not isinstance(v, str) or not v for v in value)
    ):
        raise ValueError("argv must be a nonempty array of nonempty strings")
    for item in value:
        if any(
            token not in {"pack", "workspace", "artifact", "run"}
            for token in re.findall(r"\{([^{}]+)\}", item)
        ):
            raise ValueError("Unknown argv placeholder")


def load_pack(root):
    root = root.resolve()
    m = read_json(root / "pack.json")
    keys(
        m,
        [
            "schema_version",
            "id",
            "version",
            "title",
            "summary",
            "platform",
            "sources",
            "tester",
            "profiles",
            "stages",
            "mutants",
            "author_checks",
        ],
        "manifest",
    )
    if (
        m["schema_version"] != 1
        or not ID.fullmatch(m["id"])
        or not re.fullmatch(r"\d+\.\d+\.\d+", m["version"])
    ):
        raise ValueError("Unsupported schema, ID or version")
    if m["platform"] != "linux-x86_64":
        raise ValueError("Initial target is linux-x86_64, including WSL2")
    inside(root, m["sources"])
    keys(m["tester"], ["argv", "timeout_seconds"], "tester")
    argv(m["tester"]["argv"])
    if (
        not isinstance(m["tester"]["timeout_seconds"], int)
        or not 1 <= m["tester"]["timeout_seconds"] <= 600
    ):
        raise ValueError("Tester timeout must be 1–600 seconds")
    if not m["profiles"] or not m["stages"]:
        raise ValueError("Profiles and stages must be nonempty")
    required = []
    for name, p in m["profiles"].items():
        if not ID.fullmatch(name):
            raise ValueError("Invalid profile ID")
        keys(p, ["starter", "build", "run", "validation"], "profile")
        inside(root, p["starter"], True)
        argv(p["build"])
        argv(p["run"])
        if p["validation"] not in ("required", "draft"):
            raise ValueError("Invalid profile validation status")
        if p["validation"] == "required":
            required.append(name)
    if not required:
        raise ValueError("At least one executable reference profile is required")
    stage_ids = []
    tests = set()
    for stage in m["stages"]:
        keys(
            stage,
            [
                "id",
                "title",
                "minutes",
                "requires",
                "spec",
                "hints",
                "explanation",
                "page",
                "diagram",
                "tests",
                "solutions",
            ],
            "stage",
        )
        sid = stage["id"]
        if not ID.fullmatch(sid) or sid in stage_ids:
            raise ValueError("Invalid/duplicate stage ID")
        # V1 deliberately uses a linear curriculum; DAG semantics are deferred.
        if stage["requires"] != ([] if not stage_ids else [stage_ids[-1]]):
            raise ValueError("V1 stages must form one ordered predecessor chain")
        stage_ids.append(sid)
        if not isinstance(stage["minutes"], int) or not 1 <= stage["minutes"] <= 240:
            raise ValueError("Invalid stage time budget")
        for field in ("spec", "hints", "explanation", "page", "diagram"):
            inside(root, stage[field])
        hints = read_json(root / stage["hints"])
        if (
            not isinstance(hints, list)
            or len(hints) < 2
            or any(not isinstance(h, str) or not h.strip() for h in hints)
        ):
            raise ValueError("At least two progressive hints are required")
        if not stage["tests"] or len(set(stage["tests"])) != len(stage["tests"]):
            raise ValueError("Empty/duplicate stage tests")
        for test in stage["tests"]:
            if not ID.fullmatch(test) or test in tests:
                raise ValueError("Invalid/reused test ID")
            tests.add(test)
        if not set(required) <= set(stage["solutions"]) <= set(m["profiles"]):
            raise ValueError(
                "Required profiles need stage solutions; unknown profiles are forbidden"
            )
        for path in stage["solutions"].values():
            inside(root, path, True)
    if not m["mutants"]:
        raise ValueError("Negative calibration mutants are required")
    covered = set()
    mutants = set()
    for mutant in m["mutants"]:
        keys(mutant, ["id", "profile", "path", "stage", "kill_tests"], "mutant")
        if not ID.fullmatch(mutant["id"]) or mutant["id"] in mutants:
            raise ValueError("Invalid mutant ID")
        mutants.add(mutant["id"])
        if mutant["profile"] not in m["profiles"] or mutant["stage"] not in stage_ids:
            raise ValueError("Invalid mutant profile/stage")
        inside(root, mutant["path"], True)
        stage = next(s for s in m["stages"] if s["id"] == mutant["stage"])
        if not mutant["kill_tests"] or not set(mutant["kill_tests"]) <= set(
            stage["tests"]
        ):
            raise ValueError("Mutant kill tests must belong to its stage")
        covered.add((mutant["profile"], mutant["stage"]))
    if any(
        (profile, stage) not in covered for profile in required for stage in stage_ids
    ):
        raise ValueError(
            "Each required profile needs a calibrated mutant for every stage"
        )
    for check in m["author_checks"]:
        keys(check, ["id", "argv"], "author check")
        argv(check["argv"])
    digest_tree(root)  # Reject all symlinks, including unreferenced assets.
    return m


def native(value):
    """Encode OS paths/arguments as readable UTF-8 or exact Unix byte arrays."""
    raw = os.fsencode(value)
    try:
        return raw.decode("utf-8")
    except UnicodeDecodeError:
        return {"unix_bytes": list(raw)}


def expand(command, paths):
    # Replace template tokens once; native parent names may themselves contain
    # braces and must never be interpreted as another template.
    return [
        re.sub(
            r"\{(pack|workspace|artifact|run)\}",
            lambda match: os.fspath(paths[match[1]]),
            argument,
        )
        for argument in command
    ]


def execute(command, cwd, log, timeout):
    env = dict(os.environ)
    env["PYTHONDONTWRITEBYTECODE"] = "1"
    with log.open("wb") as stream:
        process = subprocess.Popen(
            command,
            cwd=cwd,
            stdout=stream,
            stderr=subprocess.STDOUT,
            start_new_session=True,
            env=env,
        )
        try:
            return process.wait(timeout=timeout)
        except (subprocess.TimeoutExpired, KeyboardInterrupt):
            try:
                os.killpg(process.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            process.wait()
            raise


def validate_result(result, request, manifest):
    keys(
        result,
        [
            "schema_version",
            "run_id",
            "pack_digest",
            "candidate_digest",
            "stage_ids",
            "status",
            "tests",
            "duration_ms",
        ],
        "tester result",
    )
    for key in (
        "schema_version",
        "run_id",
        "pack_digest",
        "candidate_digest",
        "stage_ids",
    ):
        if result[key] != request[key]:
            raise ValueError(f"Result identity mismatch: {key}")
    expected = request["test_ids"]
    if not isinstance(result["tests"], list) or len(result["tests"]) != len(expected):
        raise ValueError("Missing/extra test results")
    test_stage = {test: s["id"] for s in manifest["stages"] for test in s["tests"]}
    seen = set()
    for test in result["tests"]:
        keys(
            test, ["id", "stage_id", "status", "message", "diagnostics"], "test result"
        )
        if test["id"] not in expected or test["id"] in seen:
            raise ValueError("Unexpected/duplicate test ID")
        seen.add(test["id"])
        if test["stage_id"] != test_stage[test["id"]]:
            raise ValueError("Test stage mismatch")
        if test["status"] not in ("pass", "fail", "error") or not isinstance(
            test["message"], str
        ):
            raise ValueError("Invalid test status/message")
        if not isinstance(test["diagnostics"], list):
            raise ValueError("Diagnostics must be an array")
        if test["status"] != "pass" and not test["diagnostics"]:
            raise ValueError("Every failure/error requires a structured diagnostic")
        for diagnostic in test["diagnostics"]:
            validate_diagnostic(diagnostic, test["stage_id"])
    overall = (
        "error"
        if any(t["status"] == "error" for t in result["tests"])
        else "fail"
        if any(t["status"] == "fail" for t in result["tests"])
        else "pass"
    )
    if not expected or result["status"] != overall:
        raise ValueError("Empty tests or inconsistent overall status")
    if not isinstance(result["duration_ms"], int) or result["duration_ms"] < 0:
        raise ValueError("Invalid duration")


def validate_diagnostic(diagnostic, stage_id):
    keys(
        diagnostic,
        [
            "code",
            "severity",
            "title",
            "explanation",
            "sources",
            "labels",
            "help",
            "lesson",
        ],
        "diagnostic",
    )
    if not isinstance(diagnostic["code"], str) or not re.fullmatch(
        r"[a-z][a-z0-9-]*(?:::[a-z0-9-]+)+", diagnostic["code"]
    ):
        raise ValueError("Invalid diagnostic code")
    if diagnostic["severity"] not in ("error", "warning", "info"):
        raise ValueError("Invalid severity")
    for field in ("title", "explanation"):
        if not isinstance(diagnostic[field], str) or not diagnostic[field].strip():
            raise ValueError("Empty diagnostic text")
    if (
        not isinstance(diagnostic["help"], list)
        or not diagnostic["help"]
        or any(not isinstance(v, str) or not v.strip() for v in diagnostic["help"])
    ):
        raise ValueError("A diagnostic needs actionable help")
    keys(diagnostic["lesson"], ["stage_id", "anchor"], "lesson link")
    if (
        diagnostic["lesson"]["stage_id"] != stage_id
        or not isinstance(diagnostic["lesson"]["anchor"], str)
        or not re.fullmatch(r"[a-zA-Z][a-zA-Z0-9_-]*", diagnostic["lesson"]["anchor"])
    ):
        raise ValueError("Diagnostic must link to its stage concept")
    if (
        not isinstance(diagnostic["sources"], list)
        or not 1 <= len(diagnostic["sources"]) <= 16
    ):
        raise ValueError("Expected 1–16 evidence sources")
    if (
        not isinstance(diagnostic["labels"], list)
        or not 1 <= len(diagnostic["labels"]) <= 64
    ):
        raise ValueError("Expected 1–64 evidence labels")
    sources = {}
    for source in diagnostic["sources"]:
        keys(
            source, ["id", "name", "encoding", "content", "sha256"], "diagnostic source"
        )
        if any(not isinstance(source[k], str) for k in source):
            raise ValueError("Evidence fields must be strings")
        if not source["id"] or source["id"] in sources or not source["name"]:
            raise ValueError("Invalid source identity")
        if source["encoding"] == "utf8":
            data = source["content"].encode("utf-8")
        elif source["encoding"] == "base64":
            data = base64.b64decode(source["content"], validate=True)
        else:
            raise ValueError("Invalid evidence encoding")
        if len(data) > 65536 or hashlib.sha256(data).hexdigest() != source["sha256"]:
            raise ValueError("Evidence limit or digest mismatch")
        sources[source["id"]] = (data, source["encoding"])
    primary = False
    for label in diagnostic["labels"]:
        keys(
            label, ["source_id", "start", "end", "role", "message"], "diagnostic label"
        )
        if not isinstance(label["source_id"], str) or not isinstance(
            label["message"], str
        ):
            raise ValueError("Label identities and messages must be strings")
        if label["source_id"] not in sources:
            raise ValueError("Unknown evidence source")
        data, encoding = sources[label["source_id"]]
        start, end = label["start"], label["end"]
        if (
            type(start) is not int
            or type(end) is not int
            or not 0 <= start <= end <= len(data)
        ):
            raise ValueError("Invalid evidence span")
        if encoding == "utf8":
            try:
                data[:start].decode("utf-8")
                data[:end].decode("utf-8")
            except UnicodeDecodeError:
                raise ValueError("Span splits a UTF-8 codepoint")
        if label["role"] not in ("primary", "secondary") or not label["message"]:
            raise ValueError("Invalid label")
        primary = primary or label["role"] == "primary"
    if not primary:
        raise ValueError("At least one primary evidence label is required")


def run_candidate(root, manifest, profile, source, selected, output):
    output.mkdir(parents=True, exist_ok=False)
    workspace = output / "workspace"
    artifact = output / "artifact"
    shutil.copytree(source, workspace, ignore=shutil.ignore_patterns(*IGNORED))
    artifact.mkdir()
    paths = dict(pack=root, workspace=workspace, artifact=artifact, run=output)
    candidate_digest = digest_tree(workspace, True)
    request = {
        "schema_version": 1,
        "run_id": str(uuid.uuid4()),
        "pack_digest": digest_tree(root),
        "candidate_digest": candidate_digest,
        "stage_ids": [s["id"] for s in selected],
        "test_ids": [test for s in selected for test in s["tests"]],
        "candidate_argv": [
            native(argument)
            for argument in expand(manifest["profiles"][profile]["run"], paths)
        ],
        "run_dir": native(output),
    }
    (output / "request.json").write_text(json.dumps(request, indent=2) + "\n")
    try:
        code = execute(
            expand(manifest["profiles"][profile]["build"], paths),
            workspace,
            output / "build.log",
            120,
        )
        if code:
            raise ValueError(f"Build failed with exit {code}; see build.log")
        if digest_tree(workspace) != candidate_digest:
            raise ValueError("Build mutated the source snapshot")
        code = execute(
            expand(manifest["tester"]["argv"], paths),
            output,
            output / "tester.log",
            manifest["tester"]["timeout_seconds"],
        )
        if code:
            raise ValueError(f"Tester process failed with exit {code}; see tester.log")
        result = read_json(output / "result.json")
        validate_result(result, request, manifest)
        if digest_tree(root) != request["pack_digest"]:
            raise ValueError("Pack changed during the run")
        return result
    except (OSError, ValueError, subprocess.TimeoutExpired) as error:
        failure = {
            "status": "error",
            "message": str(error),
            "run_id": request["run_id"],
            "tests": [],
        }
        (output / "runner-error.json").write_text(json.dumps(failure, indent=2) + "\n")
        return failure


def verify(root, manifest, output, include_draft=False):
    output.mkdir(parents=True, exist_ok=False)
    start_digest = digest_tree(root)
    rows = []
    profiles = {
        name
        for name, p in manifest["profiles"].items()
        if include_draft or p["validation"] == "required"
    }
    for profile in profiles:
        if any(profile not in stage["solutions"] for stage in manifest["stages"]):
            raise ValueError(f"Profile {profile} lacks cumulative stage solutions")
        covered = {m["stage"] for m in manifest["mutants"] if m["profile"] == profile}
        if covered != {s["id"] for s in manifest["stages"]}:
            raise ValueError(f"Profile {profile} lacks stage mutant coverage")

    def record(name, result, expected, kill_tests=()):
        killed = {
            test["id"] for test in result.get("tests", []) if test["status"] == "fail"
        }
        passed = result["status"] == expected and set(kill_tests) <= killed
        rows.append(
            {
                "gate": name,
                "expected": expected,
                "actual": result["status"],
                "passed": passed,
                "run_id": result.get("run_id"),
                "kill_tests": list(kill_tests),
            }
        )
        print(f"{'PASS' if passed else 'FAIL'} {name}", flush=True)

    stages = manifest["stages"]
    for profile, p in manifest["profiles"].items():
        if profile not in profiles:
            continue
        result = run_candidate(
            root,
            manifest,
            profile,
            root / p["starter"],
            stages[:1],
            output / f"{profile}-starter",
        )
        record(f"{profile}: starter fails first stage", result, "fail")
        for index, stage in enumerate(stages):
            source = root / stage["solutions"][profile]
            result = run_candidate(
                root,
                manifest,
                profile,
                source,
                stages[: index + 1],
                output / f"{profile}-{stage['id']}-positive",
            )
            record(f"{profile}:{stage['id']}: cumulative solution", result, "pass")
            if index + 1 < len(stages):
                result = run_candidate(
                    root,
                    manifest,
                    profile,
                    source,
                    [stages[index + 1]],
                    output / f"{profile}-{stage['id']}-next",
                )
                record(
                    f"{profile}:{stage['id']}: next stage is new work", result, "fail"
                )
    for mutant in manifest["mutants"]:
        if mutant["profile"] not in profiles:
            continue
        index = next(i for i, s in enumerate(stages) if s["id"] == mutant["stage"])
        result = run_candidate(
            root,
            manifest,
            mutant["profile"],
            root / mutant["path"],
            stages[: index + 1],
            output / f"mutant-{mutant['id']}",
        )
        record(f"mutant:{mutant['id']}", result, "fail", mutant["kill_tests"])
    for check in manifest["author_checks"]:
        with tempfile.TemporaryDirectory(prefix="temper-author-check-") as directory:
            try:
                code = execute(
                    expand(
                        check["argv"],
                        dict(
                            pack=root,
                            workspace=Path(directory),
                            artifact=Path(directory),
                            run=output,
                        ),
                    ),
                    Path(directory),
                    output / f"author-{check['id']}.log",
                    60,
                )
                passed = code == 0
            except (OSError, subprocess.TimeoutExpired):
                passed = False
            rows.append(dict(gate="author:" + check["id"], passed=passed))
    unchanged = digest_tree(root) == start_digest
    receipt = {
        "schema_version": 1,
        "pack_id": manifest["id"],
        "pack_version": manifest["version"],
        "pack_digest": start_digest,
        "status": "pass" if unchanged and all(r["passed"] for r in rows) else "fail",
        "qualified_profiles": sorted(profiles)
        if unchanged and all(r["passed"] for r in rows)
        else [],
        "attempted_profiles": sorted(profiles),
        "draft_profiles": [
            p for p, v in manifest["profiles"].items() if v["validation"] == "draft"
        ],
        "pack_unchanged": unchanged,
        "gates": rows,
        "validator_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
        "environment": {
            "python": platform.python_version(),
            "system": platform.system(),
            "machine": platform.machine(),
        },
        "limits": [
            "Trusted native execution, not a security sandbox",
            "Draft profiles are included only with --include-draft",
            "This receipt qualifies pack profiles only; application and release gates have separate evidence",
        ],
    }
    (output / "qualification.json").write_text(json.dumps(receipt, indent=2) + "\n")
    print(
        json.dumps(
            {
                k: receipt[k]
                for k in (
                    "status",
                    "qualified_profiles",
                    "draft_profiles",
                    "pack_digest",
                )
            },
            indent=2,
        )
    )
    return receipt["status"] == "pass"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    for command in ("lint", "verify", "check"):
        p = sub.add_parser(command)
        p.add_argument("pack", type=Path)
        if command != "lint":
            p.add_argument("--out", type=Path, required=True)
        if command == "verify":
            p.add_argument(
                "--include-draft",
                action="store_true",
                help="Qualify every declared profile before promoting draft profiles in the manifest",
            )
        if command == "check":
            p.add_argument("--workspace", type=Path, required=True)
            p.add_argument("--profile", required=True)
            p.add_argument("--stage", required=True)
    p = sub.add_parser("catalog")
    p.add_argument("root", type=Path)
    args = parser.parse_args()
    if args.command == "catalog":
        catalog = read_json(args.root / "catalog.json")
        keys(catalog, ["schema_version", "packs"], "catalog")
        if catalog["schema_version"] != 1:
            raise ValueError("Unknown catalog schema")
        seen = set()
        for entry in catalog["packs"]:
            keys(entry, ["path"], "catalog entry")
            root = inside(args.root, entry["path"], True)
            m = load_pack(root)
            identity = (m["id"], m["version"])
            if identity in seen:
                raise ValueError("Duplicate pack identity")
            seen.add(identity)
            print(f"{m['id']}@{m['version']} {digest_tree(root)}")
        return 0
    root = args.pack.resolve()
    manifest = load_pack(root)
    if args.command == "lint":
        print(f"Valid manifest and assets: {manifest['id']}@{manifest['version']}")
        return 0
    output = args.out.resolve()
    if output.is_relative_to(root):
        raise ValueError("Run evidence must be outside the immutable pack")
    if args.command == "verify":
        return 0 if verify(root, manifest, output, args.include_draft) else 1
    if args.profile not in manifest["profiles"]:
        raise ValueError("Unknown profile")
    index = next(
        (i for i, s in enumerate(manifest["stages"]) if s["id"] == args.stage), None
    )
    if index is None:
        raise ValueError("Unknown stage")
    result = run_candidate(
        root,
        manifest,
        args.profile,
        args.workspace.resolve(),
        manifest["stages"][: index + 1],
        output,
    )
    print(json.dumps(result, indent=2))
    return 0 if result["status"] == "pass" else 1 if result["status"] == "fail" else 2


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (OSError, ValueError) as error:
        print(f"catalog-tool: {error}", file=sys.stderr)
        raise SystemExit(2)
