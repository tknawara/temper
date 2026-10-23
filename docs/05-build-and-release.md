# Linux/WSL builds and releases

## Platform and ownership

The shipped application is Rust, initially Linux x86_64 for native Linux and WSL2.
No native Windows or macOS targets. The release target is
`x86_64-unknown-linux-musl`; `dev/artifact.py` rejects an ELF with `PT_INTERP` or
`DT_NEEDED` rather than trusting the target name. A static CLI does not bundle
Git, learner compilers, a browser or every exercise's runtime.

Use BuildKit on owned Linux/WSL capacity for building and release gates. Buildbot,
if the owner's shared scheduler is available, may schedule repository-owned
commands. It does not own their logic. GitHub Actions is not required for build,
qualification, installation or release. Never block a local release waiting for
an unavailable hosted runner.

The existing owned Docker default daemon is admitted by the configured
`ci-infra storage-check`; its NVMe storage and daemon identity must match.
The wrappers do not provision or migrate infrastructure. See document 11.

## Required build interface

The concrete Docker/Compose artifact requirements, cache semantics and build
matrix are specified in `11-docker-compose-and-cache.md`. Engineering and JSONL
gates from documents 09–10 apply to the same candidate qualification.

The repository owns `./dev/build`, `./dev/compose` and `./dev/gate`.
`dev/gates.py:REQUIRED` contains **18** mandatory gates: `release-build`, `fmt`,
`lint`, `types`, `structure`, `test`, `protocol`, `integration`, `pty`,
`observability`, `dependencies`, `container`, `model`, `proof`, `verify`,
`correspondence`, `release-smoke`, and `review`. `qualify` aggregates them;
`identity` and `review-template` are inspection helpers, not extra gates.
Build-compatible and formal gates execute through BuildKit. Real CLI/PTY,
host installation and qualitative/platform review belong on the owner host.

`Dockerfile` pins the frontend and image digests, Rust **1.98.0**, dated OS
repositories and supporting tools; `Cargo.lock` is mandatory. The Rust-bundled
`rust-lld` links the musl executable. `musl-gcc` is only the C-dependency compiler:
the direct musl-gcc Rust-linker probe produced an interpreter-bearing/crashing
binary, so the strict ELF guard remains mandatory.

```sh
./dev/build
python3 dev/artifact.py check dist/candidate
./dev/gate identity
./dev/gate review-template
# Record actual review evidence as described below, then:
./dev/gate qualify
scripts/install.sh dist/candidate "$HOME/.local"
```

The scratch `release-export` target exports `dist/candidate/temper`, `LICENSE`,
`licenses/` (including `dependencies.json`) and `manifest.json`. The manifest
binds file hashes, source, lockfile, Dockerfile, target, toolchain, ELF checks and
executed version output. `TEMPER_ARTIFACT_DIR` selects another destination.
`scripts/install.sh [artifact-dir] [prefix]` takes positional arguments, not
flags; defaults are the configured artifact directory and
`TEMPER_INSTALL_PREFIX` or `$HOME/.local`. It validates the complete export,
copies exact bytes to `bin/temper` and notices to `share/temper`, without
downloading, rebuilding or sudo. Installation alone does not certify qualification.

`licenses/dependencies.json` includes authors, attribution/notice provenance and
exact-version source archive URLs, including the source-availability notice for
MPL-covered dependencies. Supplemental verified upstream notices cover crates
whose archives omit their licence files. The export also contains Rust standard
library and musl notices; installation preserves them with the binary.
The build fetches the complete locked dependency set before compilation, including
platform-gated crates needed by the notice inventory. Notice generation then runs
offline; a cold cache cannot rely on unrelated earlier builds to supply them.

`./dev/build --engine buildctl` supports an already-running owned worker with
`BUILDKIT_HOST=docker-container://NAME` and `TEMPER_BUILDKIT_CONTAINER=NAME`;
it never creates one. The default is the admitted Docker-driver Buildx
`default` builder. GitHub Actions is not a prerequisite.

## Candidate-bound qualification

Freeze source before building or qualifying: finish edits first, including docs.
`dev/common.py` hashes sorted relative paths, executable bits, lengths and bytes,
rejects source symlinks/nonregular files, and excludes `.git`, generated/cache
directories, secrets and artifact exports according to `files()`. It copies a
snapshot and checks both live and copied identities; source drift prevents
promotion or a passing gate receipt.

Receipts under `.temper/receipts/<source>/<artifact>/` bind source, lockfile,
gate-runner hash, manifest and artifact hashes, target, tool identities, host and
declared environment. Reuse requires exact identity equality, `passed` status,
unexpired timestamps, and a nonempty inventory of unchanged regular evidence
files. Dependency receipts expire after one day, other gates after 30 days;
review also expires at its recorded deadline. Re-run `./dev/gate qualify` to
resume interrupted work; `--force` deliberately ignores valid cached receipts.
No failed/interrupted gate gets a pass. Gate execution uses a nonce to prevent
an old BuildKit test-result layer masquerading as new execution.

Formal checks keep captured source snapshots read-only while executing. After
successful completion, their evidence is made owner-writable for nonroot local
export. Contents and hashes are unchanged; exported file modes are not evidence
of runtime snapshot immutability.

`./dev/gate review-template` prints the current source/artifact identity and
unpassed entries for `types`, `structure`, `dependencies`, `wsl-browser` and
`diagnostic-gallery`. Complete `.temper/review.json` (or `TEMPER_REVIEW_FILE`)
only from actual review: named reviewer, explicit `reviewer_kind` (`human` or
`assistant`), timezone-aware `reviewed_at` and `expires_at`, passing checks with
substantive notes and existing nonsymlink evidence files. Future-dated, expired,
missing or differently bound review fails. The template itself is not evidence.

The owner has delegated qualitative review to independent assistants for local
releases. This does not waive any technical or platform gate. Identify assistant
review honestly; never represent it as human approval or synthesize a review
pass from automated check results.

Host CLI gates require user-installed **uv 0.9.27**, found on PATH or in
`~/.local/bin`, and isolated **jsonschema 4.25.1** with the transitive pins in
`dev/host_tools.py`. No global Python installation is changed, project config is
ignored and Python downloads are disabled. Host Rust 1.98.0, Git and Docker
identities are also recorded.

Only successful aggregation writes `.temper/qualification.json`, after
revalidating every required receipt and its evidence. A fresh aggregate attempt
removes the old summary first. Inspect the summary's candidate identities,
required-gate inventory and receipt hashes, not an earlier smoke report or a
cached success message. This document does not assert a fully qualified release.

Inspect the exported ELF, then install that exact binary in a fresh private home
with networking disabled. Run doctor, catalogue discovery, exercise start,
lesson-serving, a failing test, passing test, submit, restart/resume and solution
reveal. Verify the resulting Git commit against the captured candidate. Exercise
real WSL browser opening separately and retain its platform-specific evidence.

No public upload, release tagging, registry publication or push is implied by
qualification; the aggregate records `publication: none`. Owner installation
comes first. Publication requires an explicit owner request here and the exact
qualified artifact; it never happens during daily practice or qualification.

## BuildKit is not the daily exercise loop

Daily `temper test` uses the pack's local build/run adapter in WSL. It does not
rebuild the Temper binary or submit a CI job. Optional isolated exercise execution
can be added as an explicit backend later; a BuildKit build worker is not a
general-purpose interactive process/server runtime.
