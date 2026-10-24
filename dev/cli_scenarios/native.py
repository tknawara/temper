"""Exercise native Unix parent paths through the real learner workflow."""

from __future__ import annotations

import hashlib
import json
import os

from smoke import Journey, check_publication, native_path


def native_paths(parent: Journey) -> list[str]:
    # Include opaque bytes and a trailing LF: neither UTF-8 decoding nor strip()
    # may silently change the actual workspace/cache directory.
    root = parent.output / os.fsdecode(b"native-\xff \n")
    journey = Journey(parent.binary, root)
    covered = []
    try:
        catalog = journey.invoke("catalog", "list")
        for profile in ("rust", "python"):
            for pack in sorted(item["id"] for item in catalog["exercises"]):
                workspace = journey.start(pack, profile)
                initial = journey.progress(workspace)
                failure = journey.invoke("test", cwd=workspace, expect=1)
                assert failure["status"] == "fail"
                run = native_path(failure["run_dir"])
                assert run.is_relative_to(workspace) and run.is_dir()
                bundle_path = root / f"{pack}-{profile}-bundle.json"
                journey.invoke(
                    "debug",
                    "bundle",
                    "--run",
                    failure["run_id"],
                    "--output",
                    str(bundle_path),
                    cwd=workspace,
                )
                bundle = json.loads(bundle_path.read_text())
                evidence_root = native_path(bundle["evidence_root"])
                assert evidence_root == run
                for evidence in bundle["evidence"]:
                    content = (evidence_root / evidence["path"]).read_bytes()
                    assert (
                        evidence["sha256"]
                        == f"sha256:{hashlib.sha256(content).hexdigest()}"
                    )
                assert journey.progress(workspace) == initial
                revealed = journey.invoke("solution", "show", cwd=workspace)
                assert revealed["workspace_unchanged"]
                journey.solution(workspace, "s01", profile)
                tested = journey.invoke("test", cwd=workspace)
                submitted = journey.invoke("submit", cwd=workspace)
                assert submitted["submitted"] and submitted["current"] == 1
                assert (
                    submitted["run"]["candidate_digest"] == tested["candidate_digest"]
                )
                assert journey.invoke("status", cwd=workspace)["current"] == 1
                resumed = journey.invoke("resume", cwd=workspace)
                check_publication(resumed["url"])
                journey.invoke("server", "stop", cwd=workspace)
                check_publication(journey.invoke("resume", cwd=workspace)["url"])
                covered.append(f"native-paths-{pack}-{profile}")
    finally:
        journey.close()
    return covered
