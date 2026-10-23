# Formal verification with explicit claims

TLA+ with TLC, TLAPS and Verus implement focused verification gates, governed by
`formal/policy.json`. Do not label the application “proved correct” because a
model or small helper verifies. The commands and sources below exist; this
document does not assert that their required proofs have executed successfully.
Only candidate-bound receipts establish results. Unavailable tooling, checksum
mismatches, timeouts and incomplete obligations block qualification.

## Tool responsibilities

| Tool | Temper responsibility | Scope of evidence |
| --- | --- | --- |
| TLA+ and TLC | Explore submission, retry, crash/recovery and competing actor transitions. | A checked finite configuration with stated bounds, invariants, state counts and any counterexample. |
| TLAPS | Prove inductive safety invariants of the reviewed submission specification beyond the particular TLC bounds. | Mechanically discharged obligations for a specification, under explicit assumptions; not automatic proof of the Rust implementation. |
| Verus | Verify small production Rust kernels for acceptance decisions, byte ranges and pure state transitions. | Executable functions satisfy their contracts in the supported Rust subset, subject to declared trusted boundaries. |
| Property/fuzz/integration tests | Exercise parsers, adapters, actual Git/filesystem/process behaviour and correspondence with the model. | Executed evidence for the real implementation; complementary to formal proofs. |

Start with this set. Add Kani, Loom, Miri or another tool only for a concrete
remaining risk that it can check and a maintained repeatable gate. Do not add
tools merely to collect names or force the CLI/HTTP stack into a proof subset.

## Required claims

| Claim ID | Statement | Primary method |
| --- | --- | --- |
| F1 Acceptance | Accept only a nonempty exact expected test set, with each test represented once, required passing status, matching request/candidate/pack identity and valid required diagnostics. Unknown/missing/duplicate results and infrastructure errors never become success. | Verus on the production decision kernel, parser conformance and negative tests. |
| F2 Evidence ranges | Every accepted byte range satisfies `0 <= start <= end <= source_length`; arithmetic does not overflow, and indexed rendering cannot escape its validated evidence buffer. Text rendering additionally requires independently validated UTF-8 boundaries. | Verus range kernel; Unicode/property tests for the encoding adapter unless that algorithm is also verified. |
| F3 Completion safety | A completed stage has a durable referenced submission receipt for the tested snapshot and pinned pack, not merely a successful test or an unreferenced commit object. | TLA+/TLC, TLAPS inductive invariant, real Git integration. |
| F4 At-most-once advance | Retrying the same submission cannot advance twice or create a second completion; failed/cancelled attempts never complete a stage. | TLA+/TLC and TLAPS; Verus pure transition rules. |
| F5 Recovery consistency | After a crash at any modelled journal boundary, recovery reconciles the journal with the actual branch/receipt and does not certify untested bytes or overwrite unrelated newer work. | TLA+/TLC and TLAPS plus failure injection at each real boundary. |
| F6 Receipt reuse | A cached gate result is reusable only when all declared relevant input/tool/policy/artifact identities match; incomplete receipts are never success. | Production Python `dev/gates.py:reusable` and identity/invalidation/interruption tests in `dev/test_infra.py`; not Verus. |

Avoid overclaiming “exactly once.” F4 is an at-most-once safety property.
Eventual successful completion additionally needs liveness assumptions: the
user stops cancelling/changing inputs, I/O eventually returns, resources remain
available and recovery is scheduled fairly. Explore those assumptions with TLC;
do not claim liveness from a safety proof or promise completion under permanent
disk failure. Bound any model-checking claim to its actual configuration.

F1/F2/F4 use the single-source executable kernels `accepts`, `valid_range` and
`advance` in `crates/temper-core/src/kernels.rs`, compiled by Cargo and passed
directly to Verus. F1's identity, set-membership and diagnostic boolean inputs
are established by tested/reviewed parser adapters, not proved by the kernel.
F2 proves the numeric range predicate, not UTF-8 decoding or rich rendering.
F4 proves the pure ordinal transition, not Git publication itself.
F6 belongs to the real Python receipt adapter; no unused Rust mathematical
copy is shipped or counted as a proof.

## Submission model

Model separate facts for selected stage, captured candidate/pack identities,
expected and observed test results, branch HEAD, commit objects, referenced
receipts, working/index generations and journal phase. Include actions for
prepare, test success/failure, external edit, external HEAD change, commit object
creation, compare-and-swap ref update, local finalization, crash, retry and
recovery. Do not assume the workspace lock excludes editors or independent Git.

Keep irreversible reference update distinct from commit-object creation and
from local cached state. Do not model all of submit as one atomic action: that
would remove the crash/interleaving bugs the model is meant to expose. State
which lower-level operations are assumed atomic and what crash durability each
filesystem/Git operation must provide.

The implemented artifacts and their continuing obligations are:

- `formal/tla/Submission.tla`, small TLC configurations and deliberate faulty
  variants/configurations that demonstrate the checker catches lost identity,
  double advance and premature completion.
- `formal/tla/SubmissionProof.tla` with TLAPS obligations for initialization,
  invariant preservation by every action, and invariant implication of F3–F5.
- A correspondence map from each model action/variable to production functions,
  durable fields, instrumentation events and failure-injection points.

`formal/policy.json` maps `model`/`proof`/`correspondence` to F3–F5 and `verify`
to F1/F2/F4. `formal/correspondence.json` records production anchors, durable
fields, instrumentation, failpoints and the reviewed adapter limitations.
The model's `ExternalHead` represents **append-only external commits** on the
recorded branch, not history rewrite, branch deletion, corruption, garbage
collection or hostile receipt forgery. Referenced records mean historical
successful CAS publication, not guaranteed permanent retention of a branch.
Runtime must refuse unverifiable ancestry rather than infer success from this
abstraction. The workspace lock does not exclude independent editors or Git.

The correspondence map is reviewed evidence, not a mechanically proved
refinement by itself. If implementation refinement is later formally proved,
state the exact theorem and trusted adapters. Until then, expose this gap.
Replay representative TLC traces through the Rust transition layer and real
failure-injection harness so drift is likely to be detected.

## Verus boundary

Put verified kernels in a focused module within the core or a narrowly justified
`temper-verified` crate. Use immutable validated inputs and small outputs.
Keep filesystem, process launching, Git, HTTP, SQLite and rich rendering outside
that boundary. A wrapper converts external data and discharges the kernel's
preconditions; test and review the wrapper as part of the claim.

The shipped application must call the verified executable implementation. Do
not prove a mathematical copy while shipping a separately maintained Rust
version. Pin a compatible Verus/Rust/toolchain integration and check the actual
release configuration. Account for ghost/spec erasure and dependencies in the
build recipe; do not assume ordinary Cargo automatically runs verification.

The pinned integration is Rust **1.98.0**, Verus
`0.2026.09.06.8dea4a2`, `vstd =0.0.0-2026-09-06-0133`, Z3 **4.16.0**,
TLC **1.7.4** and the TLAPS revision/bundle hash in `formal/policy.json`.
`Dockerfile` builds `formal-toolchain` with checksum-checked downloads;
never repair a mismatch by trusting the received bytes alone. Confirm the
authoritative release asset and policy together. Cargo compilation erases
ghost/spec code but does **not** run verification.

Reject proof holes such as unchecked assumptions, unreviewed `external_body`
boundaries or admission of the very property being claimed. Maintain an explicit
trusted-boundary register for unavoidable external functions, specification
axioms and tool/solver assumptions. A broad trusted wrapper around the entire
function under test defeats the claim and fails review.

Check that specifications are meaningful: include reachable positive witnesses,
negative examples and deliberate mutations that violate each major property.
Contradictory preconditions, an always-reject acceptance function and unreachable
completion can make safety claims vacuously true. Demonstrate legitimate runs
still succeed and the model permits intended progress.

## Proof gates and milestone integration

Run these repository-owned host commands:

- `./dev/gate model`: parse the spec, run the declared TLC matrix, retain bounds,
  state counts and counterexamples, and run negative controls.
- `./dev/gate proof`: run TLAPS on all required obligations and fail on incomplete
  or skipped proof steps. Distinguish named environmental assumptions from
  theorem obligations.
- `./dev/gate verify`: verify the production Verus kernels, check the trusted
  boundary allowlist and confirm the release uses those same sources/configuration.
- `./dev/gate correspondence`: check trace mappings and execute representative
  model traces plus real journal/Git failure injection. Include a recorded review
  of the model/implementation relationship.

The TLAPS calibration mutates `Reference` to publish a foreign pack identity.
TLC must show that exact action violating identity safety and separately establish
that every concrete witness premise is jointly reachable. TLAPS then proves the
identity-safety **violation** under that witnessed prestate and mutated action.
This is stronger than treating failure to prove a false theorem as a counterexample:
solver timeouts never count as proof evidence. The positive run still checks every
unbounded safety obligation and every named theorem.

`dev/formal.py` implements fresh execution and structured formal evidence.
`model` runs the policy's small (1 actor, 1 stage, 1 generation, 1 submission)
and concurrent (2 of each) configurations, plus identity/double/premature
negative controls and completion/recovery witnesses. TLC runs one worker,
seed 1, Serial GC and a 2 GiB Java heap; its default invocation deadline is
600 seconds. `proof` checks the TLAPS obligations and uses a 1200-second
invocation deadline. `verify` checks named production kernels, trusted-function
policy and deliberate kernel mutations. `correspondence` replays TLC traces
through production transitions and invokes actual CLI journal/Git failpoints
(including abrupt SIGKILL), with a 1200-second Git harness deadline.

This is reviewed correspondence plus executable replay/failure injection,
**not mechanically proved refinement**. A source mapping alone is not execution
evidence. The formal runner executes fresh; the outer host gate may reuse only
valid exact-input receipts under document 05's policy. Formal exports include
the exact release artifact identity and the aggregate rejects mismatches.

M0 defines claims, assumptions and toolchain compatibility, and verifies a first
small range/acceptance kernel. M1 uses the checked acceptance/range path in actual
tests. M2 requires the submission model, TLC matrix, TLAPS safety obligations and
correspondence checks before treating `submit` as a reliable daily feature.
M3 protects those properties during UI/extensibility changes. M4 requires proof
receipts for the exact release candidate alongside tests and WSL qualification.
Do not silently waive a failed/unavailable formal gate; report it as blocked.

Build pinned verification tooling through the existing owned BuildKit capacity;
`./dev/build --target formal-toolchain --image TAG` can load tooling explicitly,
and host `./dev/gate` routes formal gates through `formal-export`. The ordinary
Compose `dev` service is not an alternative proof recipe. Keep compiler/solver
caches separate from evidence. Receipts record source/spec/config identities,
tools, claims, assumptions, bounds, results and invocations. Unknown/timeout
results are not proofs; retain readable summaries and machine-readable evidence.

## Guarantees we are not making

Cryptographic digest collision resistance, compiler/solver correctness, kernel
process isolation, storage hardware durability, Git internals, browser security
and pedagogical quality remain outside these kernel/model proofs. Declare which
parts are trusted, tested or unverified. A specification can faithfully prove
the wrong product rule, so readable requirements and review remain necessary.

In particular, digest collision resistance, Git atomic commit construction/CAS,
acknowledged journal durability, atomic replacement/fsync, OS process behavior,
compiler/solver correctness, Verus erasure and TLA semantics are assumptions,
not outcomes of these proofs. Protocol parsing, UTF-8 boundaries and evidence
ownership are tested adapters. `formal/policy.json` has an explicit
trusted-function allowlist (currently empty); an empty allowlist does not
remove those wider trusted boundaries. Native learner execution is trusted,
not sandboxed. Policy establishes safety only: no fairness or eventual
completion theorem is claimed; reachability witnesses guard against vacuity.

## Primary references

- Verus project and supported Rust scope: https://github.com/verus-lang/verus
  and https://verus-lang.github.io/verus/guide/spec-rust-subset.html
- Verus compilation/ghost erasure: https://github.com/verus-lang/verus/blob/main/source/CODE.md
- TLA+ tools and TLC: https://lamport.org/tla/tools.html
- TLAPS: https://proofs.tlapl.us/doc/web/content/Home.html
- Inductive invariant tutorial: https://proofs.tlapl.us/doc/web/content/Documentation/Tutorial/A_simple_proof.html
