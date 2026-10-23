#!/usr/bin/env python3
"""Fresh, fail-closed formal gates over shipped sources; never manufacture proof receipts."""

from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parent.parent
POLICY = json.loads((ROOT / "formal/policy.json").read_text())
EVIDENCE = Path(
    os.environ.get("TEMPER_EVIDENCE_DIR", ROOT / "evidence/formal")
).resolve()
KERNEL = ROOT / "crates/temper-core/src/kernels.rs"
INVOCATIONS: list[dict] = []
TOOLS: dict = {}


class GateError(RuntimeError):
    pass


def require(condition, message):
    if not condition:
        raise GateError(message)


def sha(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def inputs():
    paths = [
        ROOT / name
        for name in (
            "Cargo.toml",
            "Cargo.lock",
            "rust-toolchain.toml",
            "Dockerfile",
            "compose.yaml",
            ".dockerignore",
        )
    ]
    for directory in (
        "formal",
        "crates",
        "dev",
        "schemas",
        "catalog",
        "tools",
        "scripts",
    ):
        paths.extend(
            p
            for p in (ROOT / directory).rglob("*")
            if p.is_file()
            and not any(x in {"__pycache__", ".tlacache", "target"} for x in p.parts)
        )
    return {str(p.relative_to(ROOT)): sha(p) for p in sorted(set(paths)) if p.is_file()}


def run(command, name, cwd=ROOT, env=None, timeout=600):
    started = time.monotonic()
    print("RUN " + " ".join(map(str, command)), flush=True)
    try:
        result = subprocess.run(
            list(map(str, command)),
            cwd=cwd,
            env=env,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            timeout=timeout,
            check=False,
        )
        output, code = result.stdout, result.returncode
    except subprocess.TimeoutExpired as error:
        output = error.stdout or b""
        if isinstance(output, bytes):
            output = output.decode(errors="replace")
        code = 124
    except OSError as error:
        output, code = str(error), 127
    log = EVIDENCE / (name + ".log")
    log.write_text(output)
    INVOCATIONS.append(
        {
            "command": list(map(str, command)),
            "cwd": str(cwd),
            "exit_code": code,
            "seconds": time.monotonic() - started,
            "log": log.name,
            "log_sha256": sha(log),
        }
    )
    print(output, end="" if output.endswith("\n") else "\n", flush=True)
    require(code not in {124, 127}, f"{name}: unavailable or timed out; see {log}")
    return code, output


def tool_version(command, expected, name):
    code, output = run(command, name + "-version")
    require(
        code == 0 and expected in output, f"wrong {name} version; expected {expected}"
    )
    executable = shutil.which(str(command[0]))
    TOOLS[name] = {
        "version": output.strip(),
        "executable_sha256": sha(executable) if executable else None,
    }


def tlc_tool():
    jar = Path(os.environ.get("TLC_JAR", str(Path.home() / ".local/tla/tla2tools.jar")))
    require(jar.is_file(), "TLC_JAR must point to the pinned TLC 1.7.4 jar")
    require(
        sha(jar) == POLICY["tools"]["tlc_jar_sha256"],
        "TLC jar checksum differs from pin",
    )
    tool_version(["java", "-version"], "version", "java")
    TOOLS["tlc"] = {"jar_sha256": sha(jar), "release": "1.7.4"}
    return jar


def tlc(name, jar, temporary):
    work = temporary / name / "spec"
    shutil.copytree(ROOT / "formal/tla", work)
    code, output = run(
        [
            "java",
            "-XX:+UseSerialGC",
            "-Xmx2g",
            "-cp",
            jar,
            "tlc2.TLC",
            "-workers",
            "1",
            "-seed",
            "1",
            "-metadir",
            temporary / name / "states",
            "-config",
            name + ".cfg",
            "Submission.tla",
        ],
        "model-" + name,
        work,
    )
    expected = POLICY["negative_controls"].get(name)
    if expected:
        require(
            code == 12 and f"Invariant {expected} is violated" in output,
            f"{name}: expected named semantic counterexample, not parser/tool failure",
        )
        require(
            "State 1:" in output and "State 2:" in output,
            f"{name}: missing counterexample trace",
        )
    else:
        require(
            code == 0
            and "Model checking completed. No error has been found." in output,
            f"{name}: model did not finish successfully",
        )
    counts = re.search(
        r"([\d,]+) states generated, ([\d,]+) distinct states found", output
    )
    require(counts is not None, f"{name}: missing explored-state counts")
    INVOCATIONS[-1]["states"] = {
        "generated": int(counts[1].replace(",", "")),
        "distinct": int(counts[2].replace(",", "")),
    }
    INVOCATIONS[-1]["expected_counterexample"] = expected
    return output


def model():
    jar = tlc_tool()
    with tempfile.TemporaryDirectory(prefix="temper-tlc-") as directory:
        for name in (*POLICY["model_matrix"], *POLICY["negative_controls"]):
            tlc(name, jar, Path(directory))


def proof_results(output, minimum=20):
    blocks = re.findall(r"(?ms)^@!!BEGIN\n(.*?)^@!!END\s*$", output)
    require(len(blocks) == output.count("@!!BEGIN"), "truncated TLAPS evidence")
    count, obligations = None, {}
    for block in blocks:
        fields = {}
        for line in block.splitlines():
            if line.startswith("@!!") and ":" in line:
                key, value = line[3:].split(":", 1)
                require(key not in fields, "duplicate TLAPS result field")
                fields[key] = value
        if fields.get("type") == "obligationsnumber":
            require(count is None, "duplicate TLAPS obligation inventory")
            count = int(fields["count"])
        elif fields.get("type") == "obligation":
            obligations[int(fields["id"])] = fields
    require(
        count == len(obligations) and count and count >= minimum,
        "missing TLAPS obligation inventory",
    )
    return obligations


def theorem_ranges(source):
    lines = source.splitlines()
    starts = [
        (match[1], number)
        for number, line in enumerate(lines, 1)
        if (match := re.match(r"THEOREM (\w+)\b", line))
    ]
    return {
        name: (start, starts[i + 1][1] - 1 if i + 1 < len(starts) else len(lines))
        for i, (name, start) in enumerate(starts)
    }


def tlc_counterexample(work, config, jar, name, invariant, action=None):
    code, trace = run(
        [
            "java",
            "-XX:+UseSerialGC",
            "-Xmx2g",
            "-cp",
            jar,
            "tlc2.TLC",
            "-workers",
            "1",
            "-seed",
            "1",
            "-metadir",
            work / name,
            "-config",
            config.name,
            "Submission.tla",
        ],
        name,
        work,
    )
    require(
        code == 12
        and f"Invariant {invariant} is violated" in trace
        and (action is None or f"<{action} " in trace),
        f"missing named semantic counterexample: {invariant}",
    )
    return trace


def reference_mutation_witness(work, source):
    """Prove the mutation's safety violation at a fully witnessed reachable state."""
    model = work / "Submission.tla"
    text = model.read_text()
    before = "referenced' = referenced \\cup {Receipt}"
    require(text.count(before) == 1, "TLAPS negative-control anchor drift")
    model.write_text(
        text.replace(
            before,
            'referenced\' = referenced \\cup {[Receipt EXCEPT !.pack = "foreign"]}',
        )
    )
    config = work / "proof-negative.cfg"
    config.write_text("""SPECIFICATION Spec
CONSTANTS
    Actors = {"writer"}
    Stages = 1
    Generations = 1
    Tests = {"case"}
    Pack = "pinned"
    MaxSubmissions = 1
    Fault = "none"
INVARIANT IdentitySafety
CHECK_DEADLOCK FALSE
""")
    jar = tlc_tool()
    trace = tlc_counterexample(
        work, config, jar, "proof-mutation-witness", "IdentitySafety", "Reference"
    )
    states = re.split(r"(?m)^State \d+: ", trace)[1:]
    require(len(states) >= 2, "mutation counterexample has no prestate")
    observed = dict(re.findall(r"(?m)^/\\ (\w+) = (.+)$", states[-2]))
    zero = (
        "selected",
        "candidate",
        "capturedIndex",
        "capturedHead",
        "work",
        "index",
        "head",
        "current",
    )
    expected = {name: "0" for name in zero} | {
        "owner": '"writer"',
        "phase": '"commit-created"',
        "alive": "TRUE",
        "serial": "1",
        "passed": "TRUE",
        "completed": "{}",
        "referenced": "{}",
    }
    require(
        all(observed.get(name) == value for name, value in expected.items()),
        "concrete TLAPS mutation prestate differs from the actual TLC witness",
    )
    INVOCATIONS[-1]["witness"] = {
        "prestate": expected,
        "model_sha256": sha(model),
        "config_sha256": sha(config),
    }
    # Proving a concrete violation avoids mistaking an inconclusive attempt to
    # prove a false universal theorem for a semantic negative-control result.
    assumptions = [
        "Parameters",
        "Invariant",
        'Actors = {"writer"}',
        "Stages = 1",
        "Generations = 1",
        'Tests = {"case"}',
        'Pack = "pinned"',
        "MaxSubmissions = 1",
        "capturedPack = Pack",
        "observed = Tests",
        "objects = {Receipt}",
        r"advances = [s \in 0..(Stages - 1) |-> 0]",
    ]
    assumptions.extend(f"{name} = {value}" for name, value in expected.items())
    model_lines = model.read_text().splitlines()
    require(model_lines[-1].startswith("===="), "model closing delimiter changed")
    model.write_text(
        "\n".join(model_lines[:-1])
        + "\nMutationWitness == "
        + r" /\ ".join(assumptions)
        + "\nNoMutationWitness == ~MutationWitness\n"
        + model_lines[-1]
        + "\n"
    )
    reachable = work / "proof-reachable.cfg"
    reachable.write_text(
        config.read_text().replace(
            "INVARIANT IdentitySafety", "INVARIANT NoMutationWitness"
        )
    )
    tlc_counterexample(
        work, reachable, jar, "proof-mutation-prestate", "NoMutationWitness"
    )
    INVOCATIONS[-1]["witness"] = {
        "model_sha256": sha(model),
        "config_sha256": sha(reachable),
        "meaning": "All concrete proof premises jointly hold in a reachable state",
    }
    proof_lines = source.splitlines()
    require(proof_lines[-1].startswith("===="), "proof closing delimiter changed")
    witness = (
        "\nTHEOREM ReferenceMutationViolation == ASSUME MutationWitness, Reference PROVE ~IdentitySafety'\n"
        "BY SMT DEF MutationWitness, Reference, IdentitySafety, Eligible, Receipt\n"
    )
    proof_source = "\n".join(proof_lines[:-1]) + witness + proof_lines[-1] + "\n"
    (work / "SubmissionProof.tla").write_text(proof_source)
    return theorem_ranges(proof_source)["ReferenceMutationViolation"]


def proof():
    executable = os.environ.get("TLAPM", "tlapm")
    tool_version([executable, "--version"], POLICY["tools"]["tlaps_revision"], "tlaps")
    source = (ROOT / "formal/tla/SubmissionProof.tla").read_text()
    require(
        not re.search(r"\b(OMITTED|AXIOM|ASSUMPTION)\b", source),
        "proof hole in TLAPS source",
    )
    ranges = theorem_ranges(source)
    actions = (
        "Prepare",
        "TestSuccess",
        "TestFailure",
        "ExternalEdit",
        "ExternalIndex",
        "ExternalHead",
        "JournalPrepare",
        "CreateCommit",
        "Reference",
        "RecordReference",
        "Finalize",
        "Finish",
        "Crash",
        "Retry",
        "Recover",
        "AbortChanged",
    )
    required = {action + "Preserves" for action in actions} | {
        "Initialization",
        "NextPreserves",
        "StutteringPreserves",
        "InductiveSafety",
        "CompletionF3",
        "AtMostOnceF4",
        "RecoveryF5",
        "RecoveryPreservesExternal",
    }
    require(set(ranges) == required, "required inductive theorem inventory changed")
    with tempfile.TemporaryDirectory(prefix="temper-tlaps-") as directory:
        for mutant in (False, True):
            work = Path(directory) / ("negative" if mutant else "positive")
            work.mkdir()
            for path in (ROOT / "formal/tla").glob("*.tla"):
                shutil.copy2(path, work / path.name)
            start, end = (1, len(source.splitlines()))
            if mutant:
                start, end = reference_mutation_witness(work, source)
            code, output = run(
                [
                    executable,
                    "--strict",
                    "--prefer-stdlib",
                    "--nofp",
                    "--stretch",
                    "4",
                    "--toolbox",
                    str(start),
                    str(end),
                    "--threads",
                    "2",
                    "--cache-dir",
                    work / "cache",
                    "SubmissionProof.tla",
                ],
                "proof-mutation-violation" if mutant else "proof-positive",
                work,
                timeout=1200,
            )
            obligations = proof_results(output, minimum=2 if mutant else 20)
            require(
                all(item.get("already") == "false" for item in obligations.values()),
                "cached TLAPS obligation",
            )
            if mutant:
                require(
                    code == 0
                    and all(
                        item.get("status") in {"proved", "trivial"}
                        for item in obligations.values()
                    ),
                    "TLAPS did not prove the reachable mutation's identity-safety violation",
                )
                require(
                    any(
                        start <= int(item["loc"].split(":")[0]) <= end
                        for item in obligations.values()
                    ),
                    "missing mutation-violation obligation",
                )
                INVOCATIONS[-1]["mutation_violation_proved"] = True
            else:
                require(
                    code == 0
                    and all(
                        item.get("status") in {"proved", "trivial"}
                        for item in obligations.values()
                    ),
                    "undischarged TLAPS obligations",
                )
                for name, (lo, hi) in ranges.items():
                    require(
                        any(
                            lo <= int(item["loc"].split(":")[0]) <= hi
                            for item in obligations.values()
                        ),
                        "no executed obligation for " + name,
                    )
            INVOCATIONS[-1]["obligations"] = len(obligations)


def verus_results(output):
    reports = []
    decoder = json.JSONDecoder()
    for match in re.finditer(r"(?m)^\{", output):
        try:
            value, _ = decoder.raw_decode(output, match.start())
        except json.JSONDecodeError as error:
            raise GateError("malformed verifier JSON") from error
        if "verification-results" in value:
            reports.append(value)
    require(len(reports) == 1, "expected one structured Verus report")
    report = reports[0]
    results = report["verification-results"]
    require(
        results.get("is-verifying-entire-crate") is True
        and results.get("encountered-vir-error") is False,
        "partial verification or front-end failure is not proof evidence",
    )
    functions = {}
    for module in (
        report.get("times-ms", {}).get("smt", {}).get("smt-run-module-times", [])
    ):
        for item in module.get("function-breakdown", []):
            name = item["function"].split("::")[-1]
            require(type(item.get("success")) is bool, "missing solver verdict")
            functions[name] = functions.get(name, True) and item["success"]
    require(functions, "no named production solver obligations")
    return results, functions


def verify():
    executable = os.environ.get(
        "VERUS", str(Path.home() / "verus-toolchain/verus-x86-linux/verus")
    )
    tool_version([executable, "--version"], POLICY["tools"]["verus"], "verus")
    installation = Path(shutil.which(executable) or executable).resolve().parent
    bundled = (
        "rust_verify",
        "libvstd.rlib",
        "vstd.vir",
        "libverus_builtin.rlib",
        "libverus_builtin_macros.so",
        "version.json",
    )
    require(
        all((installation / name).is_file() for name in bundled),
        "incomplete pinned Verus distribution",
    )
    TOOLS["verus"]["distribution"] = {
        name: sha(installation / name) for name in bundled
    }
    tool_version(["rustc", "--version"], POLICY["tools"]["rust"], "rustc")
    z3 = os.environ.get("VERUS_Z3_PATH", "z3")
    tool_version([z3, "--version"], POLICY["tools"]["z3"], "z3")
    source = KERNEL.read_text()
    require(
        not re.search(
            r"\b(assume|admit)\s*\(|external_body|external_fn_specification|verifier::external",
            source,
        ),
        "unallowlisted Verus trusted boundary",
    )
    require(POLICY["trusted_functions"] == [], "trusted boundary allowlist changed")
    require(
        POLICY["tools"]["vstd"] in (KERNEL.parent.parent / "Cargo.toml").read_text(),
        "vstd pin drift",
    )
    require(
        "pub mod kernels;" in (KERNEL.parent / "lib.rs").read_text(),
        "release does not compile verified source",
    )
    require(
        'channel = "1.98.0"' in (ROOT / "rust-toolchain.toml").read_text(),
        "release/verifier compiler drift",
    )
    mutations = {
        "valid_range": ("    start <= end && end <= length\n", "    start <= end\n"),
        "accepts": (
            "    expected > 0 && expected == observed && unique && identities && diagnostics && all_pass\n",
            "    expected == observed && unique && identities && diagnostics && all_pass\n",
        ),
        "advance": (
            "    if current == submitted && referenced && passed && current < usize::MAX {\n",
            "    if referenced && passed && current < usize::MAX {\n",
        ),
    }
    with tempfile.TemporaryDirectory(prefix="temper-verus-") as directory:
        work = Path(directory)
        for name in ("positive", *mutations):
            path = KERNEL
            if name != "positive":
                before, after = mutations[name]
                require(source.count(before) == 1, "mutation anchor drift for " + name)
                path = work / (name + ".rs")
                path.write_text(source.replace(before, after))
            code, output = run(
                [
                    executable,
                    path,
                    "--crate-type=lib",
                    "--crate-name=temper_kernels",
                    "--edition=2024",
                    "--output-json",
                    "--time-expanded",
                    "--error-format=json",
                ],
                "verify-" + name,
                work,
            )
            results, functions = verus_results(output)
            if name == "positive":
                require(
                    code == 0
                    and results.get("success") is True
                    and results.get("errors") == 0
                    and results.get("verified", 0) >= 3,
                    "production kernels failed verification",
                )
                require(
                    all(functions.get(function) is True for function in mutations),
                    "missing production kernel proof",
                )
            else:
                failed = {
                    function for function, passed in functions.items() if not passed
                }
                require(
                    code != 0
                    and results.get("success") is False
                    and results.get("errors", 0) >= 1
                    and failed == {name},
                    "mutation failed outside its named kernel: " + name,
                )
            INVOCATIONS[-1]["verification"] = results
            INVOCATIONS[-1]["functions"] = functions


def correspondence():
    mapping = json.loads((ROOT / "formal/correspondence.json").read_text())
    require(
        mapping["mechanical_refinement"] is False, "do not overclaim correspondence"
    )
    for item in mapping["actions"]:
        require(
            item["model"] in (ROOT / "formal/tla/Submission.tla").read_text(),
            "missing model action",
        )
        for anchor in item["production"]:
            needle = re.sub(r"\s+", "", anchor["anchor"])
            source = re.sub(r"\s+", "", (ROOT / anchor["file"]).read_text())
            require(
                needle in source,
                "missing runtime correspondence anchor: " + anchor["anchor"],
            )
    jar = tlc_tool()
    with tempfile.TemporaryDirectory(prefix="temper-trace-") as directory:
        traces = []
        for name in ("witness", "recovery"):
            output = tlc(name, jar, Path(directory))
            states = []
            for block in re.split(r"(?m)^State \d+: ", output)[1:]:
                values = dict(re.findall(r"(?m)^/\\ (\w+) = (.+)$", block))
                if all(
                    key in values for key in ("current", "selected", "phase", "passed")
                ):
                    states.append(values)
            recovered = name == "recovery"
            if recovered:
                require(
                    "<Recover " in output and "<Crash " in output,
                    "missing actual recovery/crash witness",
                )
            start = len(traces)
            for before, after in zip(states, states[1:]):
                if before["current"] != after["current"]:
                    require(
                        before["phase"] == '"ref-updated"',
                        "TLC advanced outside reference finalization",
                    )
                    traces.append(
                        {
                            "current": int(before["current"]),
                            "submitted": int(before["selected"]),
                            "referenced": True,
                            "passed": before["passed"] == "TRUE",
                            "next": int(after["current"]),
                            "recovered": recovered,
                        }
                    )
            require(
                len(traces) > start, "TLC produced no successful advancement witness"
            )
        trace = EVIDENCE / "model-trace.json"
        trace.write_text(json.dumps(traces, indent=2) + "\n")
        tool_version(["cargo", "--version"], POLICY["tools"]["rust"], "cargo")
        from cache_inputs import prepare

        prepare()
        env = {**os.environ, "TEMPER_TRACE_FILE": str(trace.resolve())}
        code, _ = run(
            [
                "cargo",
                "test",
                "--locked",
                "-p",
                "temper-core",
                "--test",
                "correspondence",
            ],
            "correspondence-kernels",
            env=env,
        )
        require(code == 0, "TLC trace failed production kernel replay")
    binary = os.environ.get("TEMPER_BIN", str(ROOT / "dist/candidate/temper"))
    require(
        Path(binary).is_file(), "correspondence requires TEMPER_BIN release candidate"
    )
    code, _ = run(
        [
            sys.executable,
            ROOT / "dev/cli_checks.py",
            "--binary",
            binary,
            "--gate",
            "correspondence",
            "--output",
            EVIDENCE / "git-correspondence",
        ],
        "correspondence-git",
        timeout=1200,
    )
    require(code == 0, "real journal/Git crash correspondence failed")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("gate", choices=("model", "proof", "verify", "correspondence"))
    args = parser.parse_args()
    EVIDENCE.mkdir(parents=True, exist_ok=True)
    before, started = inputs(), time.time()
    receipt = {
        "schema_version": 1,
        "gate": args.gate,
        "complete": False,
        "status": "fail",
        "inputs": before,
        "policy_sha256": sha(ROOT / "formal/policy.json"),
        "claims": POLICY["gate_claims"][args.gate],
        "assumptions": POLICY["assumptions"],
        "bounds": POLICY["model_matrix"],
        "trusted_functions": POLICY["trusted_functions"],
    }
    target = EVIDENCE / (args.gate + ".json")
    target.unlink(missing_ok=True)
    failure = None
    try:
        globals()[args.gate]()
        require(inputs() == before, "relevant sources changed during formal gate")
        receipt.update(complete=True, status="pass")
    except (GateError, OSError, ValueError, KeyError) as error:
        failure = str(error)
        receipt["error"] = failure
    finally:
        receipt.update(
            tools=TOOLS, invocations=INVOCATIONS, seconds=time.time() - started
        )
        artifact = os.environ.get("TEMPER_BIN")
        receipt["artifact_sha256"] = (
            sha(artifact) if artifact and Path(artifact).is_file() else None
        )
        temporary = target.with_suffix(".tmp")
        temporary.write_text(json.dumps(receipt, indent=2, sort_keys=True) + "\n")
        temporary.replace(target)
        with (EVIDENCE / "receipts.jsonl").open("a") as stream:
            stream.write(json.dumps(receipt, sort_keys=True) + "\n")
    if failure:
        raise SystemExit("BLOCKED: " + failure)
    print(f"{args.gate}: passed; receipt {target}")


if __name__ == "__main__":
    main()
