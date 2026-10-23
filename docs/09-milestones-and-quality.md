# Milestones and engineering quality gates

These remain required milestones for the implemented Rust application; the
presence of code or passing pack checks does not certify milestone completion.
Keep the daily loop usable without making a future DSL, admission service or
whole-application proof a prerequisite. Document 12's targeted formal claims
are required, with results established only by candidate-bound evidence.

## Milestone order and exit evidence

| Milestone | Deliverable | Exit evidence |
| --- | --- | --- |
| M0 Foundation | Rust workspace, typed core, protocol types, repository-owned gate runner, pinned toolchain, first BuildKit build, JSONL event schema. | Clean fmt/lint/unit/protocol gates; actual exported executable runs `--version` and `doctor`; one command creates a parseable correlated log. |
| M1 First evening | Catalogue registration, `start`, current lesson preview, `test`, basic status, first Git pack. | From a fresh WSL directory: start → read → edit → see useful failure → pass → restart and resume; `test` never advances. Gates P0–P3 and relevant P7/P8. |
| M2 Reliable completion | Snapshot-bound local `submit`, tracked progress, journal recovery, checkpoint, hints/solutions. | Exact tested tree committed once; cancellation, stale source/HEAD/index and injected transaction failures preserve correct stage/history. Gates P4–P6. This is the first daily-driver milestone. |
| M3 Polish and extensibility | Complete pretty/plain/JSON output, byte/source diagnostics, lesson lifecycle, unrelated second pack, author docs. | PTY/no-colour/narrow/Unicode checks; second pack needs no application edits; actual diagnostic gallery reviewed; interrupted children cleaned up. Gates P0, P2, P7, P8, P11 plus observability gates below. |
| M4 Owner release | Cached and cold BuildKit workflows, optional Compose tooling, exact binary installation and qualification receipts. | Gates P9/P10 and all engineering gates pass for one source/artifact; real WSL journey; repeat install and interrupted qualification work. |
| Later | `temper admit`, optional finite fixture language, sandbox backend, spaced review. | Separate proposals and gates; no claim that admission implies execution safety. |

Each milestone ends with a runnable demo, its evidence directory, a concise
known-limit list and updated remaining gates. Avoid calendar promises before M1
establishes build and WSL constraints. Keep the first exercise usable as work
continues; do not spend weeks building infrastructure before the first practice.

The formal-verification overlay in document 12 is required: define claims and
verify a first kernel in M0; use it in M1; qualify submission modelling/proofs
and correspondence in M2; bind all required proof receipts to the M4 release.

## Workspace and dependency direction

The workspace implements these boundaries. Split further only when a real
ownership or dependency boundary appears; not every feature needs a crate.

| Crate | Responsibility | Allowed project dependencies |
| --- | --- | --- |
| `temper-core` | Domain IDs, validated values, policies, progress/submit transitions and pure decisions. No process, filesystem, terminal, HTTP or SQLite I/O. | None. |
| `temper-protocol` | Versioned wire records, parser limits, diagnostic evidence/span validation and conversions into domain values. | Core. |
| `temper-runtime` | Catalogue/workspace storage, process supervision, Git transaction adapter, lesson server and journal. | Core and protocol. |
| `temper-cli` | Clap boundary, composition, pretty/plain/JSON rendering, browser launch policy and command exit mapping. | Core, protocol and runtime. |

The CLI must not implement a second progress engine. Keep runtime modules by
responsibility: `catalog`, `workspace`, `runner`, `submission`, `git`, `journal`,
`lessons` and `observability`, each split into focused files when needed. Do not
create a growing `utils.rs`, a giant `manager.rs` or a catch-all `AppContext`.
Put composition at the outer boundary; pass the small dependencies a function
actually needs. Keep test-only helpers out of production dependencies.

## Domain types and naming

- No naked primitives at domain/API boundaries when confusing them is plausible.
  Use distinct `PackId`, `StageId`, `RunId`, `SubmissionId`, `PackDigest`,
  `CandidateDigest`, `GitObjectId`, `ArtifactDigest` and validated relative paths.
  A `type StageId = String` alias is not a distinct type and does not meet this rule.
- Keep invariant-bearing fields private. Construct through validated parsers or
  checked constructors. Reject invalid wire data before creating domain objects.
  Use enums for execution outcomes, transaction states and supported operations;
  do not spread string comparisons and combinations of boolean flags.
- Use `Duration` for elapsed time and explicit UTC timestamps for wall time.
  Distinguish byte offsets from character indices; use `ByteOffset`/`ByteSpan`
  at diagnostic boundaries. Use `Path`/`PathBuf` for OS paths and a separate
  checked relative-path type for catalogue paths. Do not force OS paths to UTF-8.
- Prefer descriptive names such as `SubmissionReceipt`, `CandidateSnapshot`,
  `StageSelection`, `ProcessOutcome` and `DiagnosticEvidence`. Avoid terse
  semantic names like `Ctx`, `Mgr`, `Req`, `Res`, `Data` or `Info`. Conventional
  short local indices and small generic parameters are fine when unambiguous.
- Do not wrap every local number or string mechanically. A newtype should
  prevent a concrete mix-up, carry an invariant or define a useful operation.

`Pack` and `Workspace` are admitted runtime objects: their fields are restricted
to trusted runtime code, with immutable accessors for library consumers. Public
wire/storage DTOs still undergo admission checks. Git object APIs retain
`GitObjectId`; receipts and journals share `SubmissionKind`; process termination
is an enum rather than independent success/timeout/cancellation flags.

## Module size and abstraction review

Aim for production files around 150–350 substantive lines and functions with a
single purpose. `./dev/gate structure` reports at 400 lines and fails above 600
nonblank, noncomment production Rust lines per file, or above 100 per function.
Treat these as review thresholds, not a substitute for cohesion. Generated files
must be identifiable and reproducible; fixture data belongs in fixture files.
Tests should be in focused modules/files rather than used to hide production size.

Keep narrowly scoped exceptions in `quality-exceptions.toml`, with path/rule,
reason, owner and a review date; expired exceptions fail. Routine justified
exceptions do not require a separate user permission flow. Splitting a function
into meaningless forwarding methods merely to pass a counter fails review.

Prefer concrete functions and structs until polymorphism serves multiple real
implementations or an I/O testing seam. Use traits for boundaries such as process
execution or durable state when needed; avoid generic repositories, service
locators, needless boxed futures and traits with only speculative consumers.
Represent invalid states explicitly, and make ownership/lifetimes visible rather
than cloning data or wrapping everything in `Arc<Mutex<_>>` to silence the compiler.

## Errors, side effects and readability

- Use typed library errors with causal sources. Convert to stable diagnostics
  at the edge; do not discard the source chain or stringify errors too early.
  Top-level contextual reporting may erase types only after domain decisions.
- Forbid unsafe code in project crates initially. Any future unavoidable unsafe
  boundary needs a documented invariant, narrow API and focused validation.
- Deny production `unwrap`, `expect`, intentional panic, `todo!` and `unimplemented!`
  through configured lints/review. Allow concise assertions in tests. Handle
  errors from processes, writes, locks, log flushing and cleanup explicitly.
- Keep stdout owned by the selected CLI output mode. Library code never prints.
  Preserve bytes at protocol boundaries. Use argument arrays, RAII cleanup,
  bounded channels/output, explicit cancellation and atomic durable writes where
  transaction correctness requires them. Do not hold locks across unrelated I/O.
- Comments explain invariants, non-obvious choices, concurrency hazards, protocol
  quirks or evidence. Remove prose narrating each line. Use rustdoc for public
  contracts and examples; put long architectural rationale in short decision
  documents. Keep a necessary longer explanation when it improves readability.
- Build the smallest abstraction that matches current behaviour. Avoid optional
  feature flags without consumers, duplicate formatters, magic strings, silent
  fallbacks and broad lint suppression. Name constants and document real limits.

## Repository-owned quality commands

Tools/configuration are pinned in `Dockerfile`, `rust-toolchain.toml`,
`formal/policy.json` and the gate implementations. Rust is **1.98.0**.
The repository-owned commands below have meaningful exit status and structured
evidence; the host `./dev/gate` binds passing receipts to the exact candidate.
Development checks inside Compose are explicitly not qualification receipts.
The responsibilities below remain requirements, not claims that a command's
presence proves every review criterion.

| Gate | Minimum responsibility |
| --- | --- |
| `fmt` | `cargo fmt --all -- --check`; formatting for authored Python/shell/TOML/JSON as applicable. |
| `lint` | `cargo clippy --workspace --all-targets --locked -- -D warnings`; configured applicable pedantic lints, no broad suppressions; Ruff for Python and ShellCheck for shell. |
| `types` | Review/AST checks for domain primitive leakage, opaque aliases, unchecked constructors, typed units/states and public naming. No regex-only claim of complete type quality. |
| `structure` | Crate dependency direction, focused modules, size thresholds, visibility and valid exceptions. Abstraction quality remains a recorded review check. |
| `test` | Pure transition/parser tests, real boundary integration tests, property tests where invariants warrant them. Test public behaviour; avoid tests that mirror implementation. |
| `protocol` | Versioned golden envelopes, invalid/oversize inputs, duplicate/unknown IDs, zero tests, span boundaries, binary/Unicode data and error taxonomy. |
| `integration` | Real process/filesystem/Git journeys, concurrent external edits, interruption/failure injection and state recovery. |
| `pty` | Real terminal widths, no colour, non-TTY, Unicode, progress cleanup, Ctrl-C and agreement with machine output. |
| `observability` | JSONL schema, causal linkage, event completeness, escaping, bounds, redaction and failure-path logs; see document 10. |
| `dependencies` | Lockfile/toolchain policy, relevant advisory and licence review, duplicate-dependency reasoning; stale advisory data is reported, never called current. |
| `container` | Compose config, actual Dockerfile targets, nonroot tooling where supported, exported artifacts, cache invalidation and cold/warm builds; see document 11. |
| `model`, `proof`, `verify`, `correspondence` | TLC bounded exploration, TLAPS safety proofs, Verus production kernels and model/code correspondence from document 12. |
| `release-build`, `release-smoke`, `qualify` | Exact artifact and platform acceptance from document 05; aggregate all required gates with honest skip/fail semantics. |
| `review` | Mandatory source/artifact-bound qualitative evidence for types, structure, dependencies, WSL browser opening and diagnostic gallery; never synthesize a pass from automated results. |

`dev/gates.py:REQUIRED` lists **18** gates. `qualify` is their aggregate,
not a nineteenth constituent gate. `identity` prints candidate identities;
`review-template` prints unpassed review entries. Save real reviewed evidence
in `.temper/review.json` or `TEMPER_REVIEW_FILE`, with reviewer, timezone-aware
review/expiry dates, meaningful notes and evidence files. See document 05 for
the exact receipt identity, expiry, source-freeze and resume contracts.

Run `./dev/gate qualify` again after interruption: only identical, unexpired,
complete receipts with intact hashed evidence are reused. `--force` reruns
gates deliberately. Source changes, including documentation changes, invalidate
the candidate; finish editing before qualification. The aggregate is written to
`.temper/qualification.json` only when every required receipt is valid. Neither
first smoke evidence nor pack author qualification establishes M4.

Select supported feature combinations explicitly; do not blindly enable mutually
exclusive features with `--all-features`. Pin Clippy and promote chosen warnings
to errors instead of automatically enabling every restriction lint. Avoid
whole-project coverage quotas that reward trivial tests; require evidence for
critical transaction and process failure paths instead.

Use the same expectations for supporting code: descriptive Python types and
dataclasses where meaningful, typed public functions, structured exceptions and
small modules; little shell glue with careful quoting. Do not impose the
trainer's internal architecture on learner solutions unless teaching that
architecture is explicitly part of an exercise contract.

## Qualitative review gates

Record a short review against: coherent responsibility per module; names that
explain domain meaning; invariants enforced at construction; readable control
flow; useful error context; comments that earn their space; and abstractions
that serve current code. A passing linter does not certify these properties.

Independent assistant review is owner-authorized. Record the reviewer identity
and kind as specified in document 05; this is not a claim of human sign-off.

Primary references: https://doc.rust-lang.org/clippy/usage.html and
https://doc.rust-lang.org/stable/clippy/continuous_integration/index.html .
