# Catalogue and tester protocol v1

## Package ownership

A catalogue is a directory with `catalog.json`, listing relative pack directories.
Each pack has an ID, semantic version and content digest. Its immutable bytes
include specifications, lessons, diagrams, hints, test code, fixtures, starters,
all qualified stage solutions and deliberately wrong implementations.

| Path in a pack | Purpose |
| --- | --- |
| `pack.json` | Versioned machine contract, profiles, linear stage order and exact test IDs. |
| `stages/s02/spec.md` | Normative behaviour and boundaries. |
| `stages/s02/hints.json` | Progressive hints, from a question to an explicit strategy. |
| `stages/s02/explanation.md` | Solution reasoning, trade-offs and common mistakes. |
| `pages/s02.html`, `pages/style.css` | Pre-rendered offline lesson publication. |
| `diagrams/s02.svg` | Meaningful labelled diagram with accessible prose equivalent. |
| `diagram-src/` | Optional Typst or other editable sources and rendering receipt. |
| `starters/rust/` | Learner starting point; no reference solution. |
| `tests/run.py` | Example tester; any executable implementing the protocol is allowed. |
| `fixtures/` | Optional shared golden data, independent of reference implementation output. |
| `solutions/python/s02/` | A complete runnable cumulative solution through stage s02. |
| `mutants/wrong-header/` | Plausible bug expected to fail named tests. |
| `tools/` | Build adapters and independent author checks. |
| `SOURCES.md` | Source provenance, supported subset, exclusions and dependency facts. |

V1 uses a linear predecessor chain. Branching curricula can be added in a new
schema when needed. Test IDs are stable, unique within the pack and owned by a
specific stage. Every stage introduces new passing criteria. Cumulative checking
selects all tests through the chosen stage. Nothing is embedded in the trainer
about Git, Redis, interpreters or the example pack's paths.

Use separate catalogue and learner Git repositories. An active workspace pins
the exact pack digest and version; catalogue changes never silently replace that
pin. There is no automatic upgrade/migration command in this CLI. Old results
retain their original identity. Moving a catalogue root does not change its digest.
Registration validates without executing and copies verified bytes into the
content-addressed `$XDG_DATA_HOME/temper/packs/` store (default
`~/.local/share/temper/packs/`). Immutable cached packs are revalidated before use;
the registry is `$XDG_CONFIG_HOME/temper/catalogs.json` (default `~/.config/temper/`).
Embedded bundles are extracted and checked under the XDG data `temper/bundles/`
directory. This is a data store, not a mutable build cache.

## Process contract

Build and run definitions are argv arrays, never implicit shell fragments.
Supported literal placeholders are `{pack}`, `{workspace}`, `{artifact}` and
`{run}`. Expand each argument as an argument; do not pass it through a shell.
An author can deliberately name a shell executable when a script is required.
All metadata paths must be relative and contained in the pack. V1 rejects
symlinks. A pack may declare optional runtime profiles; an unexecuted profile
must remain `draft` and cannot inherit another profile's qualification.

For each attempt:

1. Capture the declared source inputs into a private immutable snapshot.
2. Build once into a separate artifact directory using the selected profile.
3. Produce a request containing run ID, pack digest, candidate source digest,
   selected stage IDs, exact test IDs, candidate executable argv and run directory.
4. Invoke the pack's tester with the request and a fresh result path.
5. The tester starts the candidate in private case directories and exercises its
   public interface. It writes a complete structured result, then exits.
6. Validate all result identities, exact test coverage and overall status before
   allowing the attempt to count. Preserve logs and precise failure category.

The Rust runtime implements capture, build, process supervision and strict result
validation. `tools/catalog_tool.py` remains the executable author-qualification
utility used by `temper pack verify`; it is not the learner CLI. Execution is
native and trusted: process ownership, time/output limits and private directories
do not isolate a hostile pack or learner program from the user's account.

Native OS paths and argv remain UTF-8 JSON strings when representable. Otherwise
they use `{"unix_bytes":[0,255,...]}` with exact Unix bytes. This applies to
request `candidate_argv`/`run_dir`, persisted native paths and CLI path reports;
declared pack-relative names remain checked UTF-8 paths. Display text is never
converted back into an execution path.

The included Rust adapters cross Cargo's narrower path boundary explicitly:
they copy captured inputs into a fresh UTF-8 source/target directory, verify
per-file hashes before and after compilation, and copy only the executable back.
`artifact/build-inputs.json` records original native paths, temporary build paths
and source hashes. Compiler diagnostics remap that copy to the captured source.
Rust entry points discard executable argv[0] with `args_os()` before validating
textual commands and object IDs.
Diagnostic remapping is an extra argument to `cargo rustc --bin`, preserving
[Cargo's normal compiler-flag resolution](https://doc.rust-lang.org/cargo/commands/cargo-rustc.html#description)
instead of replacing configured rustflags.

Compiler configuration is explicit: Cargo/Rust and linker/tool-path settings are
preserved, while HOME, XDG directories and TMPDIR are isolated. Toolchain/cache
configuration and the canonical `/tmp` scratch location must be UTF-8; unsupported
settings fail clearly rather than being lossily repaired. Ordinary application
and Git session environment is not inherited by compilation. Managed subprocess
scratch belongs to Temper through child termination and capture cleanup, including
timeout and Ctrl-C. Killing Temper itself abruptly cannot promise cleanup.

Capture owns the starter's declared top-level learner paths, recursively, excluding
generated `.git`, `.temper`, `target`, and `__pycache__` directories. New files
under those owned paths participate; unrelated new top-level paths do not
silently become submission inputs. Symlinks and non-regular inputs are rejected.
The before-commit source fingerprint streams those owned files without making
a second source copy; it must match the tested snapshot.

Protocol constants in `temper-protocol` cap a manifest at 1 MiB, a result at
8 MiB, each decoded evidence source at 64 KiB and aggregate result evidence at
4 MiB. Diagnostics permit at most 16 sources and 64 labels each. Process capture
retains at most 1 MiB each of stdout and stderr and records truncation. Bounds
do not turn truncated output, malformed JSON or a successful process exit into
a passing result.

## Write behaviour tests once

For a Git exercise the tester invokes `candidate hash-object --stdin` and checks
stdout, exit status and repository files. It does not import Rust functions.
A Rust binary, Python script or Go binary implementing that contract runs the
same tester. Language profiles provide only build/run/start scaffolding.

For a server, the tester owns launch, readiness, ephemeral ports, request/response
traffic and cleanup. For a library exercise, declare a small language adapter
around common fixture cases. One black-box tester cannot directly verify private
borrowing rules or every internal representation; use named profile-specific
checks where such requirements are part of the lesson. Do not claim universal
test reuse for unobservable language properties.

## Results and errors

The tester process exits 0 when it produced a valid result, even if tests failed.
Its result has `pass`, `fail` or `error`. A wrong candidate output is `fail`;
tester exceptions, broken setup or missing tools are `error`. The supervisor
also distinguishes build error, timeout, cancellation and malformed protocol.
None is a pass. A missing/duplicate/unexpected test result, a mismatched run ID,
or an empty test set is a protocol error. Exit 0 alone is never acceptance.

The result contains one item for every requested test, with ID, stage, status and
message. Mandatory structured diagnostics use `schemas/diagnostic.schema.json`.
Do not derive machine facts by parsing coloured terminal text. Exact bytes,
source spans and stage links belong to the structured data.

Tests must be independent of solution internals and preserve fixtures. Provide
deterministic seeds and fake clocks where useful; use readiness protocols rather
than fixed sleeps for concurrency. Bound time, output and child lifetimes. The
production supervisor terminates the complete owned process group on timeout
or Ctrl-C and ensures children cannot hold the lesson server alive.

## Author qualification

For every profile marked required, run its starter against stage 1 and require a
meaningful test failure. Run each stage's complete solution against all tests up
to that stage and require pass. Run that solution against the next stage and
require at least one learner failure, not an infrastructure error. Run every
mutant and require its named test failures. Execute any independent format/oracle
checks. Validate every lesson link, diagram and worked example.

Publish a digest-bound receipt listing exact gates, tool facts and exclusions.
Qualification only covers the profiles actually run. A static schema validator,
an LLM review, or a final solution alone does not qualify the exercise sequence.
No test can prove the educational explanations are good; an author must walk
through each lesson as a learner and inspect the rendered assets as well.
