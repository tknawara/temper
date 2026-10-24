"""Build-compatible gate bodies. Called in pinned tooling, not receipt shortcuts."""

from __future__ import annotations

import ast
import datetime
import json
import os
import sys
import tomllib
from pathlib import Path

from common import ROOT, atomic_json, capture, files, run, sha256, source_digest


def formats(evidence: Path) -> list[dict[str, object]]:
    commands = [
        ["cargo", "fmt", "--all", "--", "--check"],
        [
            "ruff",
            "format",
            "--check",
            "dev",
            "tools",
            "catalog",
            "dev/build",
            "dev/compose",
            "dev/gate",
        ],
        ["shfmt", "-d", "-i", "4", "scripts/install.sh"],
    ]
    for manifest in sorted((ROOT / "catalog").rglob("Cargo.toml")):
        commands.append(
            ["cargo", "fmt", "--manifest-path", str(manifest), "--", "--check"]
        )
    for source in sorted((ROOT / "catalog").rglob("*.rs")):
        if "target" not in source.parts:
            commands.append(["rustfmt", "--edition", "2021", "--check", str(source)])
    results = [
        run(command, evidence / f"fmt-{index}.log")
        for index, command in enumerate(commands)
    ]

    # JSON and TOML have no repository-specific cosmetic canonicalization;
    # validate their parsers and reject ambiguous duplicate JSON keys.
    def object_pairs(pairs: list[tuple[str, object]]) -> dict[str, object]:
        record: dict[str, object] = {}
        for key, value in pairs:
            if key in record:
                raise ValueError(f"duplicate JSON key: {key}")
            record[key] = value
        return record

    for path in files():
        if path.suffix == ".json":
            json.loads(path.read_text(), object_pairs_hook=object_pairs)
        elif path.suffix == ".toml":
            tomllib.loads(path.read_text())
        elif path.suffix == ".py":
            ast.parse(path.read_text(), filename=str(path))
    return results


def dependencies(evidence: Path) -> dict[str, object]:
    toolchain = tomllib.loads((ROOT / "rust-toolchain.toml").read_text())["toolchain"][
        "channel"
    ]
    if toolchain != "1.98.0":
        raise ValueError("repository and pinned tooling Rust versions disagree")
    lockfile = tomllib.loads((ROOT / "Cargo.lock").read_text())
    for package in lockfile["package"]:
        if package.get("source", "").startswith("registry+") and not package.get(
            "checksum"
        ):
            raise ValueError("registry lock entry lacks checksum")
        if (
            package.get("source", "").startswith("git+")
            and "#" not in package["source"]
        ):
            raise ValueError("Git dependency lacks a locked revision")
    audit = run(["cargo", "audit", "--json", "--quiet"], evidence / "advisories.json")
    audit_record = json.loads((evidence / "advisories.json").read_text())
    database = audit_record.get("database", {})
    updated = database.get("last-updated")
    if not updated:
        raise ValueError("advisory tool did not report database freshness")
    when = datetime.datetime.fromisoformat(updated.replace("Z", "+00:00"))
    if when.tzinfo is None:
        when = when.replace(tzinfo=datetime.timezone.utc)
    age = (datetime.datetime.now(datetime.timezone.utc) - when).total_seconds()
    # Database commit age is reported, not misrepresented as fetch age. A
    # freshly fetched database can legitimately have no recent new advisory.
    metadata = json.loads(
        capture(["cargo", "metadata", "--locked", "--format-version", "1"])
    )
    packages = [
        {
            "name": package["name"],
            "version": package["version"],
            "license": package["license"],
            "source": package["source"],
        }
        for package in metadata["packages"]
    ]
    duplicates = {}
    for package in packages:
        duplicates.setdefault(package["name"], []).append(package["version"])
    duplicates = {
        name: versions for name, versions in duplicates.items() if len(versions) > 1
    }
    atomic_json(
        evidence / "licenses-and-duplicates.json",
        {"packages": packages, "duplicates": duplicates},
    )
    if any(package["source"] and not package["license"] for package in packages):
        raise ValueError(
            "dependency has no declared licence; explicit policy cannot be inferred"
        )
    return {
        "audit": audit,
        "advisory_database": database,
        "database_commit_age_seconds": age,
        "fetched_at": datetime.datetime.now(datetime.timezone.utc).isoformat(),
        "license_inventory_sha256": sha256(evidence / "licenses-and-duplicates.json"),
        "review_required": "licence compatibility, duplicates and advisory exceptions; freshness is reported, never inferred",
    }


def main() -> None:
    gate = sys.argv[1] if len(sys.argv) == 2 else ""
    evidence = Path(os.environ.get("TEMPER_EVIDENCE_DIR", ROOT / ".temper/checks"))
    evidence.mkdir(parents=True, exist_ok=True)
    from cache_inputs import initialize_target, prepare

    initialize_target(Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target")))
    if gate in {"lint", "test", "protocol"}:
        atomic_json(evidence / "compilation-inputs.json", prepare())
    if gate == "fmt":
        result = formats(evidence)
    elif gate == "lint":
        result = [
            run(command, evidence / f"lint-{index}.log")
            for index, command in enumerate(
                [
                    [
                        "cargo",
                        "clippy",
                        "--workspace",
                        "--all-targets",
                        "--locked",
                        "--",
                        "-D",
                        "warnings",
                    ],
                    [
                        "ruff",
                        "check",
                        "dev",
                        "tools",
                        "catalog",
                        "dev/build",
                        "dev/compose",
                        "dev/gate",
                    ],
                    ["shellcheck", "scripts/install.sh"],
                ]
            )
        ]
    elif gate == "test":
        result = [
            run(["cargo", "test", "--workspace", "--locked"], evidence / "test.log"),
            run(
                [
                    "python3",
                    "-m",
                    "unittest",
                    "discover",
                    "-s",
                    "dev",
                    "-p",
                    "test_infra.py",
                ],
                evidence / "infra-test.log",
            ),
        ]
    elif gate == "protocol":
        result = [
            run(
                [
                    "cargo",
                    "fetch",
                    "--locked",
                    "--manifest-path",
                    str(
                        ROOT
                        / "catalog/packs/git-loose-objects/0.2.0/starters/rust/Cargo.toml"
                    ),
                ],
                evidence / "exercise-fetch.log",
            ),
            run(
                ["cargo", "test", "-p", "temper-protocol", "--locked"],
                evidence / "protocol.log",
            ),
            run(["python3", "tools/test_contract.py"], evidence / "contract.log"),
        ]
    elif gate in ("structure", "types"):
        import quality

        result = getattr(quality, gate)()
    elif gate == "dependencies":
        result = dependencies(evidence)
    else:
        raise ValueError(f"unsupported BuildKit gate: {gate}")
    versions = {
        name: capture(command)
        for name, command in {
            "rustc": ["rustc", "--version", "--verbose"],
            "cargo": ["cargo", "--version"],
            "ruff": ["ruff", "--version"],
            "shellcheck": ["shellcheck", "--version"],
            "shfmt": ["shfmt", "--version"],
            "cargo-audit": ["cargo", "audit", "--version"],
        }.items()
    }
    atomic_json(
        evidence / "execution.json",
        {
            "schema_version": 1,
            "gate": gate,
            "status": "passed",
            "source_sha256": source_digest(),
            "artifact_sha256": None,
            "scope": "build-compatible execution; outer qualification binds the release artifact",
            "tools": versions,
            "result": result,
        },
    )


if __name__ == "__main__":
    main()
