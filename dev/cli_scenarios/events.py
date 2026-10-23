"""Investigate real failure evidence, redaction and log correlation."""

from __future__ import annotations

import hashlib
import json
from pathlib import Path
import subprocess

from smoke import Journey, ROOT, native_path


def validate_events(path: Path) -> list[dict]:
    import jsonschema

    schema = json.loads((ROOT / "schemas/event.schema.json").read_text())
    rows = [json.loads(line) for line in path.read_text().splitlines()]
    assert rows, f"no events in {path}"
    sessions: dict[str, int] = {}
    for row in rows:
        jsonschema.validate(row, schema)
        assert isinstance(row["sequence"], int) and row["sequence"] > sessions.get(
            row["session_id"], -1
        )
        sessions[row["session_id"]] = row["sequence"]
    return rows


def events(journey: Journey) -> list[str]:
    secret = "TEMPER_FAKE_SECRET_9f1382b55a"
    journey.env["TEMPER_FAKE_CREDENTIAL"] = secret
    workspace = journey.start("binary-cli", name="event-investigation")
    failure = journey.invoke("test", cwd=workspace, expect=1)
    run = native_path(failure["run_dir"])
    rows = validate_events(run / "events.jsonl")
    correlated = [row for row in rows if row.get("run_id") == failure["run_id"]]
    assert correlated and any(
        row.get("candidate_digest") == failure["candidate_digest"] for row in correlated
    )
    assert any("case" in row["event"] for row in rows)
    assert secret not in (run / "events.jsonl").read_text()
    output = journey.output / "failure-bundle.json"
    journey.invoke(
        "debug",
        "bundle",
        "--run",
        failure["run_id"],
        "--output",
        str(output),
        cwd=workspace,
    )
    bundle = output.read_text()
    assert secret not in bundle and "solutions/" not in bundle
    assert failure["run_id"] in bundle and failure["candidate_digest"] in bundle
    assert failure["result"]["tests"][0]["id"] in bundle
    document = json.loads(bundle)
    evidence_root = native_path(document["evidence_root"])
    assert evidence_root.is_absolute()
    for item in document["evidence"]:
        content = (evidence_root / item["path"]).read_bytes()
        assert f"sha256:{hashlib.sha256(content).hexdigest()}" == item["sha256"]
    logs = subprocess.run(
        [str(journey.binary), "logs", "--run", failure["run_id"], "--jsonl"],
        cwd=workspace,
        env=journey.env,
        capture_output=True,
        timeout=15,
        check=True,
    )
    assert [json.loads(line) for line in logs.stdout.splitlines()] == rows
    summary = journey.invoke("logs", "--run", failure["run_id"], cwd=workspace)
    assert summary["complete"] and not summary["corrupt_lines"]
    event_path = run / "events.jsonl"
    original_events = event_path.read_bytes()
    try:
        event_path.write_bytes(original_events + b'{"schema_version":1,"event":')
        incomplete = journey.invoke("logs", "--run", failure["run_id"], cwd=workspace)
        assert not incomplete["complete"] and incomplete["corrupt_lines"]
        assert incomplete["events"] == rows
    finally:
        event_path.write_bytes(original_events)
    journey.solution(workspace, "s01", "python")
    passed = journey.invoke("test", cwd=workspace)
    passed_rows = validate_events(native_path(passed["run_dir"]) / "events.jsonl")
    assert any("test" in row["event"] for row in passed_rows)
    compiler_workspace = journey.start("binary-cli", "rust", name="compiler-evidence")
    (compiler_workspace / "src/main.rs").write_text(
        'fn main() { let _value: u8 = "not a byte"; }\n'
    )
    compiler = journey.invoke("test", cwd=compiler_workspace, expect=2)
    assert (
        compiler["error_code"] == "temper::build_failure"
        and compiler["build_diagnostics"]
    )
    for diagnostic in compiler["build_diagnostics"]:
        assert diagnostic["sources"] and diagnostic["labels"]
        for label in diagnostic["labels"]:
            source = next(
                item
                for item in diagnostic["sources"]
                if item["id"] == label["source_id"]
            )
            assert (
                0 <= label["start"] <= label["end"] <= len(source["content"].encode())
            )
    validate_events(native_path(compiler["run_dir"]) / "events.jsonl")
    for path in (journey.home / "state").rglob("*.jsonl"):
        validate_events(path)
        assert secret not in path.read_text()
    # A state path that cannot be a directory must fail visibly, never imply logging success.
    occupied = journey.output / "not-a-directory"
    occupied.write_text("ordinary file")
    result = subprocess.run(
        [str(journey.binary), "doctor", "--json"],
        env=journey.env | {"XDG_STATE_HOME": str(occupied)},
        capture_output=True,
        timeout=15,
    )
    assert result.returncode == 2 and not json.loads(result.stdout)["ok"]
    return [
        "schema-valid-lifecycle",
        "run-case-correlation",
        "failure-bundle-investigation",
        "fake-secret-redaction",
        "logs-replay",
        "corrupt-log-recovery",
        "visible-log-write-failure",
        "captured-compiler-source-spans",
    ]
