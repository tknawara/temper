# Product and CLI

## Daily interaction

Run `temper` in the exercise repository. It finds `.temper/`, reads the current
stage, starts or reuses a private loopback lesson server, opens the corresponding
page, prints a short stage summary and returns the shell prompt. Do not require
an interactive terminal dashboard. `temper --no-open` prints the URL instead.

The learner reads an explanation, inspects its diagram, edits code in their own
editor, runs `temper test`, and uses `temper submit` when ready to checkpoint.
After a successful submission, the next invocation opens the next stage. The
submission summary also prints its URL; `submit --open` explicitly opens it.
The last stage produces an exercise-completed summary rather than a nonexistent
next-stage link.

| Command | Contract |
| --- | --- |
| `temper catalog add /path/to/catalog` | Register a local catalogue root. Validate metadata; do not execute a pack. |
| `temper catalog list` | Show available exercises, versions, profiles and qualification status. |
| `temper start git-loose-objects --profile rust --dir ./my-git` | Create a dedicated exercise repo, copy a starter, pin the pack and make an initial commit. Draft profiles are clearly labelled. |
| `temper` / `temper resume` | Open the pinned current lesson and show the last breadcrumb. |
| `temper test` | Build a captured candidate and run current plus prerequisite tests; record attempt; never advance or commit. |
| `temper test --stage s02` | Rerun an earlier available stage; no implicit progress change. |
| `temper submit` | Recheck the exact submitted snapshot, commit it with a compact receipt, then advance. |
| `temper checkpoint -m 'working on binary input'` | Commit incomplete work without recording stage completion. |
| `temper hint --level 1 [--stage s02]` | Record a hint reveal and print hints through that level. |
| `temper solution show [--stage s02] [--profile rust]` | Record a reveal and print stage solution files and explanation read-only in the terminal (or JSON); never overwrite work or serve solutions over HTTP. |
| `temper status` | Show current stage, recent attempts, assistance and upcoming revisits. |
| `temper note 'Next: test an empty blob'` | Save a short resumption breadcrumb. |
| `temper doctor --json` | Diagnose platform, tools, catalogue pins, server and release prerequisites. |
| `temper server status` / `temper server stop` | Inspect or stop the authenticated owned lesson server safely. |
| `temper pack lint /path` | Validate content without executing it. |
| `temper pack verify /path [--out PATH]` | Execute author qualification into a fresh evidence directory; never call lint results qualification. |
| `temper logs --last` / `temper logs --run ID` | Read the current log segment; use `--json` for parsed records or `--jsonl` for event lines. |
| `temper debug bundle --run ID --output PATH` | Create a new local allowlisted JSON bundle; never upload. |

These interfaces are implemented by the Rust CLI. `start` also accepts `--version`
and defaults `--profile` to `rust`; `--dir` is required. Global flags are `--json`
and `--jsonl` (mutually exclusive), `--no-open`, `--color auto|always|never`,
`--progress auto|always|never`, and `--minutes 1..240` (default 30).
Use `--minutes 10` for a small-step session. Standard `--help` and `--version`
describe the installed binary. No submit requires a hosted server or GitHub push;
ordinary `git push` remains the learner's choice.

The binary embeds `binary-cli` and `git-loose-objects` 0.1.0 with Rust and Python
profiles and their authoring assets. Catalogue qualification status is digest-bound:
inspect the receipt for the exact installed bytes, not an earlier build's success.
Pack qualification is not final executable/release qualification.

## Training behaviour

Session duration is a planning hint, not a completion criterion. `status` reports
recent events, the saved note, assistance and completed-stage review suggestions.
The explicit heuristic ranks solution-assisted completions before hint-assisted
ones, then unaided completions; it is not a mastery estimate or a spaced-repetition
clock. A pass, an unaided revisit and a solution reveal remain different facts.

No editor spying, clipboard monitoring or punitive streaks. The learner can read
any page, inspect local tests and reveal solutions. The programme relies on the
learner's intent to practise. Browser navigation alone cannot submit a stage.

## Browser and server

Serve a read-only publication built from `pages/` and `diagrams/` only, bound to
127.0.0.1 on an ephemeral port. Use an unguessable per-process URL prefix and
strict Host/path checks; no directory listing, symlink traversal or execution
endpoints. Do not serve the repository root, `.temper/`, solutions, tests,
credentials or arbitrary filesystem paths. Default lessons contain no JavaScript
and use only local CSS/SVG. Add a restrictive CSP and no external font/CDN calls.

The Rust application owns a small background server mode, not a system service.
Record process/session identity, port, workspace identity and idle deadline in
ignored local state. Verify ownership before reuse or shutdown; a stale PID
alone is not ownership. Use a lock to deduplicate concurrent starts. Preserve
the shell prompt after launch. Idle exit is configurable; a later `temper`
recreates the server and opens the correct lesson. The default idle timeout is
1800 seconds; `TEMPER_SERVER_IDLE_SECONDS` accepts 1 through 604800.

Under WSL, available WSL-aware openers take precedence, then `TEMPER_BROWSER`
(a JSON executable argv array, with the URL appended; no implicit shell), then
the desktop fallback. Always print the URL. WSL localhost forwarding is an
environment capability checked by `doctor`, not grounds to bind to the LAN.

The private server authenticates ownership/control probes as well as protecting
lesson URLs with its unguessable prefix. Static teaching pages have no progress
database or submission API. Authentication here is local process/URL ownership,
not a hosted user-account system. A lesson-server or opener warning after
`start` or `submit` does not undo an already committed success: the saved state
remains authoritative and `temper --no-open` can retry the preview.
