# State, Git and submission

## `.temper/` layout

Small versioned records are readable JSON. SQLite holds local events, notes and
the durable submission recovery journal; it is not merely a disposable query
cache during a transaction and is never tracked in Git.

| Path | Git status | Meaning |
| --- | --- | --- |
| `.temper/project.json` | Tracked | Exercise identity, selected profile, owned learner paths and pinned pack digest. |
| `.temper/progress.json` | Tracked | Current stage, completed stages, compact assistance and review facts; explicit schema version. |
| `.temper/submissions/<id>.json` | Tracked | Source/pack hashes, test receipt summary and completion fact for one submission. |
| `.temper/local/state.sqlite` | Ignored | Attempt/reveal events, notes and durable recovery journal. |
| `.temper/local/runs/<id>/` | Ignored | Source snapshot, artifact, request/result, metadata, compiler diagnostics and bounded logs/events. |
| `.temper/local/last-run` | Ignored | Most recent run identifier. |
| `.temper/local/lock` | Ignored | Workspace mutation lock. |
| `.temper/local/server.json`, server lock/owner files | Ignored | Private lesson-server session and ownership state. |
| `.temper/local/index-owner.json`, other Git lock ownership records | Ignored | Identity required to reclaim only Temper's abandoned Git locks. |

The global catalogue registry and content-addressed pack cache use XDG locations.
Keep project paths on the WSL Linux filesystem for normal work. Global cache
locations never appear as semantic inputs to qualification. A new clone can
restore from tracked records and an available exact pack; if the pack is missing,
show the required identity and how to register its catalogue.

## `test` and `submit` have different effects

`test` records an attempt and displays feedback. It does not commit, advance,
reset assistance, or silently change the selected stage. The learner can inspect
the full local log and reproduce a case.

`submit` operates on an exact source snapshot. It runs current and predecessor
tests, creates a completion receipt for those exact bytes and pack identity,
and commits the snapshot plus progress to the dedicated exercise repository.
The working tree may acquire newer edits while tests run: those edits must never
be falsely certified. V1 rejects changed source inputs and asks for a rerun;
it does not certify later edits. Fingerprinting streams the owned source paths
without allocating a second snapshot. Capture policy follows the starter's
top-level learner paths, excluding generated directories; see the runner contract.

Stage advancement is part of the successful local commit transaction. A failed
test, cancelled build, missing Git identity or failed commit leaves the stage
unchanged. Repeating submit for an already committed submission must not create
duplicate completion records or advance twice.

## Commit integrity requirements

Use a dedicated exercise repository by default. Never run unrestricted
`git add -A` in an arbitrary parent repository. Select only declared learner
paths and Temper's tracked metadata. Existing unrelated staged changes must
remain untouched; report them if safe isolated committing is unavailable.

The transaction constructs an explicit tree in a temporary index and verifies
the captured source identity, then creates a commit object and publishes it with
a compare-and-swap branch update. It does not certify whatever `git commit`
or a hook happens to leave at HEAD. These are implementation mechanisms, not a
claim that the entire application or its Git refinement has been formally proved.

Journal `prepared`, `commit-created`, `ref-updated` and `state-finalized` with the
submission ID. Recovery checks actual Git objects and the branch reference before
deciding what happened. A created but unreferenced commit is not a submitted
stage. A committed submission whose local state update was interrupted is
reconciled from its tracked receipt; do not retest unchanged qualified bytes
solely to recover the journal. Include failure injection for each boundary.

`TEMPER_FAILPOINT` accepts `prepared`, `commit-created`, `ref-updated`, or
`state-finalized`. By default it returns an injected interruption; add
`TEMPER_FAILPOINT_ACTION=kill` to send the process SIGKILL at that durable boundary
and exercise actual abrupt-crash recovery without destructor cleanup. These
controls are qualification tools, not normal learner workflow.

Git's CAS needs `HEAD.lock` for the current branch's reflog, so Temper acquires
its `HEAD.lock` guard **after** CAS, then revalidates the branch reference and
commit before finalization. Recovery reclaims abandoned Temper-owned index locks
even for an unreferenced-crash path; it never treats a stale PID alone as proof
of ownership or removes an independent Git process's lock.

Never store a commit's own ID inside a file that participates in that same commit.
The tracked receipt contains submission ID, parent commit and source/tree inputs;
the resulting commit ID is stored in the ignored journal/index and can be
rediscovered from Git history. Avoid a self-referential hash contract.

Preexisting edits, index state, branch changes and user Git operations need
explicit tests. The workspace lock serializes Temper operations; it does not
prevent an editor or independent Git process from running. Revalidate those
facts and use Git's locking/CAS primitives. Do not remove another process's lock.
Short lock contention waits for up to five seconds so concurrent resume/lesson
launches serialize rather than fail spuriously. The wait remains interruptible;
longer contention reports `temper::locked`, and Ctrl-C reports cancellation.

The default is commit only. No network action or automatic push occurs. Ordinary
Git remains available for backup, browsing history and branching experiments.

## Assistance and progress

Record hint level and solution reveals immediately in ignored local state; fold
the relevant compact facts into the next submission. A reveal never changes the
test score and a pass after a reveal remains a valid completion with assistance.
Review scheduling can prioritize assisted concepts without shaming the learner.
The CLI cannot prevent reading local solution files; records describe observed
CLI actions and explicit self-report, not surveillance or proof of independence.

`checkpoint -m MESSAGE` uses the same isolated transaction/recovery discipline
but records incomplete work without advancing completion. `note TEXT` saves a
local breadcrumb shown by resume/status. Hint level and solution profile/stage
are recorded before display; the solution is terminal/JSON read-only content,
never an HTTP publication. Status review suggestions explicitly prioritize
solution-assisted, then hint-assisted, then unaided completed concepts.
