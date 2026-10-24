# Temper

A local Rust CLI for daily programming practice on **Linux x86_64 and WSL2**.
Read an offline lesson, work in your own editor, test a captured source snapshot,
and submit that exact passing work to a local Git repository. No account, cloud
grader, TUI, subscription, automatic push, or LLM dependency.

Temper ships as a statically linked musl executable with its exercise catalogue,
lessons, diagrams, reference solutions, and author tools embedded. Git, Python 3,
a browser, and your chosen learner compiler remain external tools.

## Start practising

```sh
temper doctor
temper catalog list
temper start binary-cli --profile rust --dir ~/practice/bytepipe
cd ~/practice/bytepipe
temper
# Edit src/main.rs in your editor.
temper test
temper hint --level 1
temper submit
```

`temper` opens the current lesson and returns your shell prompt. `--no-open`
prints its private loopback URL instead. `test` never advances progress or
commits. `submit` retests, commits the captured passing inputs, and advances one
stage; `submit --open` also opens the next lesson. The final stage reports
completion without inventing a next-stage link.

Lesson pages, their diagrams, and diagnostic galleries automatically follow your
system/browser light or dark preference. No JavaScript or external assets are
needed; both themes retain the same lesson content and navigation.
Dark surfaces use neutral charcoal, soft text and restrained blue/amber accents.

Use `--profile python` for Python practice. `doctor` checks the default Rust
prerequisites too; an absent Cargo installation does not prevent an explicitly
selected Python exercise from running.

### Included exercises

| Exercise | Stages | Concepts | Profiles |
| --- | ---: | --- | --- |
| `binary-cli` | 2 | Preserve opaque bytes; validate a big-endian length-prefixed frame before emitting output | Rust, Python |
| `git-loose-objects` | 5 | Repository initialization, Git blob IDs, compressed storage, binary reads, corruption detection | Rust, Python |
| `redis-server` | 5 | RESP byte streams, binary-safe key/value state, concurrent clients, atomic increments and monotonic expiry | Rust, Python |

Both profiles have cumulative solutions, meaningful starter/next-stage negative
controls, deliberately faulty implementations, and independent oracle checks.
Digest-bound author receipts live in `catalog/qualifications/`, outside the pack
bytes they identify. `catalog list` distinguishes recorded qualification from a
profile merely declaring that qualification is required.

Git and Bytepipe's refreshed teaching editions are version `0.2.0`; Redis starts
at `0.1.0`. Existing workspaces keep their pinned content and are not overwritten.
To read a new edition while keeping earlier work intact, choose a fresh directory:

```sh
temper start git-loose-objects --profile rust --dir ~/practice/git-refreshed
temper start redis-server --profile rust --dir ~/practice/tinyredis
```

The Git Rust profile uses locked `sha1` and `flate2` dependencies. Populate its
Cargo download cache once, outside a test attempt:

```sh
temper start git-loose-objects --profile rust --dir ~/practice/my-git
cargo fetch --locked --manifest-path ~/practice/my-git/Cargo.toml
```

Exercise builds then use `--locked --offline` and an artifact directory separate
from the captured source. Bytepipe and Redis Rust profiles use only the standard
library. Practising Redis does not require Redis itself; its independent author
qualification oracle uses the real `redis-server` supplied by the pinned tooling image.

## Keep a useful breadcrumb

```sh
temper note 'Next: check an empty payload'
temper checkpoint -m 'working on binary input'
temper status
temper solution show
temper test --stage s01
temper --minutes 10 --no-open
temper server stop
```

Hints and solution reveals are recorded without changing acceptance criteria or
overwriting your work. `solution show` displays the selected stage's complete
source and explanation read-only. Status offers an explicit assisted-first
review heuristic, not a mastery score or a spaced-repetition guarantee. Session
length defaults to 30 minutes; it does not control stage completion.
Use `temper hint --level 2` or `--level 3` for progressively stronger explanations
and Rust/Python snippets. Repeating plain `temper hint` keeps level 1. A complete
solution is available with `temper solution show --profile rust` (or `python`),
with a walkthrough and no changes to the learner's source files.

## Integrity and local evidence

- Active work pins exact pack bytes. Registering an edited pack under an existing
  ID/version is rejected; publish a new pack version instead.
- Submissions use isolated Git indexes, explicit commit trees, compare-and-swap
  reference publication, and a durable recovery journal. Changed source, HEAD,
  index, or tracked metadata is rejected. Unrelated staged work is preserved.
- Only the starter's declared top-level learner paths and Temper metadata are
  committed. Generated directories are excluded. Add modules under an owned
  source directory; unrelated files do not silently become certified inputs.
- Lesson HTTP serves only published HTML/CSS/SVG, with a random URL prefix,
  authenticated lifecycle control, strict paths/Host checks, and a restrictive
  CSP. Tests, solutions, `.temper/`, and arbitrary workspace files are not served.
- Build/test processes have bounded output and deadlines. Owned descendants are
  terminated and reaped on cancellation, timeout, and normal tester exit.
- Packs and learner programs execute with your user privileges. **This is trusted
  native execution, not a sandbox for untrusted downloads.**

Human output goes to stderr; `--json` emits one versioned result on stdout.
`--jsonl` requests lifecycle events rather than the final result envelope.

```sh
temper doctor --json
temper test --json
temper logs --last --jsonl
temper logs --run RUN_ID --json
temper debug bundle --run RUN_ID --output ./failure.json
```

A local debug bundle contains allowlisted identities, outcomes, diagnostic codes,
and evidence hashes; it excludes raw source, arbitrary child output, environment
values, and solutions. Nothing is uploaded automatically.
Native paths use readable JSON strings or lossless `{"unix_bytes":[...]}` values.
Rust exercise builds use verified copies in supervised UTF-8 scratch storage;
their external compiler/toolchain/cache configuration must be UTF-8.

## Build, qualify, install

```sh
./dev/build
./dev/gate qualify
./scripts/install.sh                  # installs the exact export to ~/.local
```

Builds use the owner's existing, storage-admitted Docker/BuildKit capacity. Both
BuildKit compilation caches and Compose's project-scoped development cache live
in the Docker store on the active NVMe. No new daemon, hosted runner, or destructive
storage migration is required. Optional tooling: `./dev/compose run --build --rm
tooling ./dev/gate test`.

`dist/candidate/` contains the executable, licence notices, and a source/lock/tool/
artifact-bound manifest. The release gate rejects an ELF interpreter or shared
library dependency. Rust's bundled linker produces the static musl executable;
`musl-gcc` compiles bundled C dependencies, not the final Rust executable.
The licence inventory includes exact dependency source URLs and upstream notice
provenance, including MPL source availability and Rust/musl runtime notices.

Qualification includes actual CLI/PTY/Git journeys, cold/warm/concurrent builds,
network-disabled installation smoke, dependency review, and the formal claims
listed in `formal/policy.json`. It refuses missing or failed gates. Candidate-bound
review evidence is also required: `./dev/gate review-template` describes
`.temper/review.json`. Rerunning `qualify` reuses only matching, intact, unexpired
receipts; `.temper/qualification.json` is the final acceptance record.

Use `TEMPER_ARTIFACT_DIR` to choose a release-export directory. Retain completed
release bundles and their qualification evidence on the owner's archive disk;
keep active builds and caches on the NVMe. Do not assume an archive disk is
mounted or writable. Storage identity and admission remain owned by the shared
infrastructure configuration.

Published binaries and checksums are available from
[GitHub Releases](https://github.com/tknawara/temper/releases). Publication is a
separate explicit operation over qualified bytes; normal practice never pushes.

## Contracts and authoring

Start with [CLI behaviour](docs/01-product-and-cli.md),
[state and submissions](docs/03-state-and-submission.md), and
[acceptance gates](docs/06-acceptance.md). New exercise packs use the
[tester protocol](docs/02-catalog-and-runner.md),
[diagnostic contract](docs/07-diagnostic-contract.md), and
[lesson authoring standard](docs/lesson-authoring.md).

```sh
temper catalog add /path/to/catalog
temper pack lint /path/to/pack
temper pack verify /path/to/pack --out /tmp/fresh-qualification
```

See [build/release](docs/05-build-and-release.md),
[observability](docs/10-observability.md),
[container/cache workflow](docs/11-docker-compose-and-cache.md), and
[formal verification](docs/12-formal-verification.md) for exact boundaries.
Verified kernels and submission specifications are not a proof of the whole
application, Git, the operating system, or pedagogical quality. Admission services,
a declarative tester language, sandboxed execution, and timed spaced review remain
separate future proposals, not hidden runtime dependencies.
