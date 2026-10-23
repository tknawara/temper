# Implementation gates

These are continuing acceptance obligations for the implemented Rust application,
not a completed checklist. A passing pack, first smoke or documentation edit
does not make a gate green. Current source/artifact-bound receipts and
`.temper/qualification.json` are the release evidence (document 05).

| Gate | Required observable evidence |
| --- | --- |
| P0 Catalogue | Discover two unrelated packs without changing application source; reject malformed paths, duplicate IDs and unknown schema versions. |
| P1 Start | Create a dedicated repository, copy only the selected starter, pin the pack and create an initial commit. |
| P2 Lessons | Resume opens the correct local page after a process restart; no external requests; private paths and solutions are not served. |
| P3 Tests | Build and execute an actual learner binary, cumulative cases, exact result validation, separate infrastructure errors. |
| P4 Progress | `test` never advances; failed/cancelled `submit` never completes; successful submit advances exactly once. |
| P5 Git | Commit exact tested inputs, preserve unrelated changes, reject stale HEAD/index, recover interruptions at every transaction boundary. |
| P6 Help | Stage-specific progressive hints and full solutions with explanations; reveal recorded; no destructive overwrite. |
| P7 Terminal | Pretty green progress, real source spans/byte diffs, plain/no-colour output, narrow terminals and JSON agreement. |
| P8 Supervision | Bounded output/time; owned child termination on timeout/Ctrl-C; no orphan candidate or wrong-PID server stop. |
| P9 Qualification | Source-bound BuildKit receipts, actual ELF checks and exact-artifact install smoke in a private home. |
| P10 WSL | Real WSL filesystem, browser-open/localhost, Git and learner-toolchain journey. |
| P11 Authoring | Every reference stage passes predecessors; next-stage/negative controls fail meaningfully; pages/examples/diagrams inspected. |
| P12 Code quality | Domain types, crate direction, readable names, focused modules, configured lints and recorded abstraction review meet document 09. |
| P13 Observability | Agent can investigate failures from schema-valid JSONL with linked command/run/case IDs, bounded evidence and full causal errors; document 10 gates pass. |
| P14 Containers/cache | Actual Compose/Docker/BuildKit workflows pass cold/warm/invalidation/concurrency/export checks in document 11. |
| P15 Formal claims | Required TLA+/TLC, TLAPS and Verus claims pass for the shipped sources; assumptions, bounds, trusted boundaries and implementation correspondence are recorded per document 12. |

### Executable entrypoints

| Acceptance scope | Entry points and evidence owners |
| --- | --- |
| P0–P6 | `./dev/gate integration`, `test`, `protocol`, `release-smoke`; `dev/smoke.py` covers both packs with Rust and Python; runtime integration tests cover journal/Git boundaries. |
| P7–P8 | `./dev/gate pty`, `integration`, `protocol`; `dev/cli_checks.py` and `dev/cli_scenarios/` exercise real terminal/process paths; diagnostic gallery review remains mandatory. |
| P9 | `./dev/build`, `./dev/gate release-build`, `release-smoke`, `qualify`; `dev/artifact.py` and `scripts/install.sh [artifact-dir] [prefix]`. |
| P10 | Host release smoke plus the source/artifact-bound `review` gate's `wsl-browser` evidence. Container localhost checks cannot stand in for real WSL browser opening. |
| P11 | `tools/catalog_tool.py verify` author qualification, pack qualification records and recorded page/example/diagram review; a CLI smoke is not exhaustive author qualification. |
| P12 | `./dev/gate fmt`, `lint`, `types`, `structure`, `dependencies`, `review`; document 09 retains qualitative review obligations. |
| P13 | `./dev/gate observability`, `schemas/event.schema.json`, CLI failure scenarios and document 10. |
| P14 | `./dev/gate container`, `dev/container_checks.py`; document 11's entire matrix remains required. |
| P15 | `./dev/gate model`, `proof`, `verify`, `correspondence`; `formal/policy.json`, `formal/correspondence.json` and document 12. |

These pointers identify implementations and checks, not passing results.
`dev/gates.py:REQUIRED` requires 18 gates including qualitative/platform `review`;
P0–P15 are acceptance categories, not a one-to-one count of runner commands.
Use `./dev/gate review-template` to obtain the review schema and
`./dev/gate qualify` to resume with only still-valid receipts.

Milestone order, required repository commands and code review expectations are
defined in `09-milestones-and-quality.md`. Every milestone includes the applicable
quality and observability gates; these are not a cleanup phase after release.

The vertical slice now uses Rust libraries and CLI/runtime boundaries; preserve
typed identifiers, units, errors and immutable execution inputs as all required
gates are completed. CLI and machine interfaces call the same implementation.
Python utilities serve authoring and conformance/release checks, not a second
trainer engine. Native learner execution is trusted execution, not a sandbox.

Formal work is required for the defined high-value claims in document 12: submit
transaction safety, idempotent recovery, acceptance and evidence ranges. Bind
each claim to production code and explicit assumptions. This documentation does
not assert executed proof results; model/proof gates do not replace external
integration tests, and model correspondence is not mechanical refinement.
