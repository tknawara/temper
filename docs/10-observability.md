# Tracing and agent-readable JSONL

Observability is part of M0 and every subsequent command. A failed practice
attempt must be explainable from bounded local evidence without reproducing it
under a debugger. Pretty terminal output and machine-readable logs come from
the same operation facts, with separate renderers.

## Event contract

The Rust runtime's `tracing` layer writes Temper's versioned JSONL schema, rather
than treating `tracing-subscriber`'s default format as the stable API. Each physical
line contains one complete JSON object, with multiline messages escaped and
typed numbers/booleans preserved.

Each event contains:

| Field | Rule |
| --- | --- |
| `schema_version` | Integer event schema version. |
| `timestamp` | RFC 3339 UTC wall time. |
| `elapsed_ms` | Monotonic elapsed time since the process session began. |
| `level`, `target`, `event` | Severity, component and stable event kind; `event` is not free-form prose. |
| `session_id`, `sequence` | Process session identity and increasing sequence local to that session. |
| `command_id`, `run_id` | Command correlation; run ID when a build/test attempt exists. |
| `span_id`, `parent_span_id` | Causal operation span; preserve correlation across spawned tasks and child envelopes. |
| `pack_digest`, `candidate_digest` | Exact inputs when established; absence before capture is explicit. |
| `fields` | Typed event-specific facts, such as stage ID, case ID, phase, exit status, elapsed duration or byte counts. |
| `error` | On error: stable code, source chain and evidence references; no swallowed cause or unbounded traceback dump. |

Fields that do not apply are omitted according to the schema, not filled with
invented IDs. IDs need not implement a distributed tracing standard in v1.
Do not claim a wall-clock total order across several processes; reconstruct
causality with IDs and per-session sequence. Capture subprocess stdout/stderr
separately as bounded raw evidence and log references plus hashes, not arbitrary
child output as if it were a trusted Temper event.

Required span tree: command → catalogue/snapshot/build/test/submit/lesson;
test → case; submit → prepare/tree/commit/ref-update/finalize. Link request,
result, diagnostic and submission IDs. Instrument meaningful operation boundaries,
not every loop iteration. Explicitly propagate spans to spawned async tasks.

## Required events

Emit command start/end; input identities; build start/end; test start/end and
case outcome; protocol rejection; child exit/timeout/cancellation; output
truncation; submission journal transitions; recovery decision; lesson server
start/reuse/stop; and cleanup failure. An interrupted process may lack a final
event: a later reader must identify that incomplete session rather than infer
success. Flush on ordinary completion and handled cancellation; abrupt kill
cannot promise a final flush.

Keep learner failure, build failure, tester failure, malformed result and runner
failure distinct. A nice terminal message must retain the same error code and
correlation IDs in logs. Include file/line of Temper's own event optionally for
developer builds; never substitute that for a learner diagnostic span.

Process outcomes encode `termination` as `exited`, `timed_out` or `cancelled`,
with exit `code`, `signal` and separate capture `truncated` metadata. A tester's
successful process exit still says nothing about its individual case outcomes.
Attempt reports retain bounded causal chains; ordinary terminal failures,
browser/server warnings and doctor workspace errors preserve those causes.
Default debug bundles deliberately omit free-form causal messages for redaction.

## Locations, volume and useful commands

- Command sessions write `$XDG_STATE_HOME/temper/logs/<session-id>/events.jsonl`
  (default `~/.local/state/temper/logs/`). Build/test attempts additionally write
  `.temper/local/runs/<run-id>/events.jsonl` and run metadata in the workspace.
- Informative lifecycle events and failures are the default; `TEMPER_LOG` accepts
  a tracing filter for debug/trace. There is no separate CLI log-level flag.
- Default budgets are 64 KiB per event, 10 MiB per rotated segment, and 100 MiB
  or 14 days of ordinary logs. `TEMPER_LOG_SEGMENT_BYTES`,
  `TEMPER_LOG_TOTAL_BYTES` and `TEMPER_LOG_RETENTION_SECONDS` configure storage
  limits; the event bound is fixed. Active sessions and incomplete recovery
  evidence must remain protected. Truncation and dropped-record counts are visible.
- The bounded queue holds 1024 records and drops the newest record on overflow.
  Finish is a flush barrier that reports loss or storage failure rather than
  claiming complete capture. Transaction durability comes from SQLite/Git,
  never from best-effort logs. Subprocess stdout and stderr each retain at most
  1 MiB; protocol result JSON is separately capped at 8 MiB.
- Implemented commands: `temper logs --last --jsonl`,
  `temper logs --run ID --jsonl`, `temper doctor --json`, and
  `temper debug bundle --run ID --output PATH`. Export is local only.

`--json` command output is a stable result envelope on stdout. JSONL event logs
are a separate stream/file. Progress goes to the terminal renderer, normally
stderr; no spinner, ANSI sequence or incidental debug print can contaminate
machine output. `--jsonl` explicitly requests event records. Attempt outcomes use
exit 0 for pass, 1 for learner failure, 2 for error and 130 for cancellation;
CLI/argument errors are not learner failures.

Normal `--json` reports include `schema_version`, `command`, `ok`, session identity
and either command data or an error. `--jsonl` emits events instead of that final
envelope. If logging cannot initialize or finish, the fallback `report.error`
event sets `fields.log_available` to false and omits unavailable correlation IDs;
`schemas/event.schema.json` explicitly permits this exception. Never fabricate
IDs to make a failed logger look like a complete session.

`temper logs --json` keeps every parseable line in `data.events`, lists malformed
lines in `data.corrupt_lines`, and reports `complete` rather than discarding a
whole log after one corrupt line. `--jsonl` returns the stored event bytes.

## Evidence and redaction

Allowlist environment facts such as tool versions and target. Do not log the
entire environment, credential contents, authorization headers or unrestricted
command-line secrets. Hash/reference source snapshots by default rather than
dumping learner code or solutions into every event. `debug bundle` writes one
new JSON file (not an archive), capped at 16 MiB. Its explicit allowlist includes
run identities, validated case status/diagnostic codes, compiler summary and
up to 256 current-segment event summaries. `evidence_root` is the exact local run
directory, encoded as a UTF-8 string or `{"unix_bytes":[...]}`; evidence `path`
entries are relative to it. Byte counts and hashes identify omitted artifacts
without exporting their contents.
It excludes raw output, source snapshots, solutions, environment, unrestricted
argv, diagnostic source contents and free-form messages. There is no implicit
upload and no expanded-evidence flag. Escape controls for human display without
altering preserved raw evidence.

## Acceptance gates for observability

1. Parse every emitted line against the schema for success, learner failure,
   build error, tester error, timeout, Ctrl-C and recovery journeys.
2. Starting from a reported run ID, locate source/pack hashes, failing case,
   diagnostic, child outcome and relevant log/artifact paths without guessing
   from prose or timestamps.
3. Verify escaped newlines/control characters, binary output references, long
   errors, concurrent events and stable numeric types.
4. Test rotation, output truncation, a full queue, an unwritable log directory,
   abrupt process termination and disk/write failures where practical. Preserve
   transaction correctness and expose incomplete diagnostic capture honestly.
5. Check seeded fake secrets never enter logs or default bundles. Ensure solution
   assets stay out. Verify no automatic network request occurs during export.
6. Hand an independent investigator a real failure bundle and the schema;
   require correct identification of the failing phase and evidence. This is
   an investigation usability check, not proof of complete observability.

Primary references:
https://docs.rs/tracing-subscriber/latest/tracing_subscriber/fmt/format/struct.Json.html
and https://docs.rs/tracing-subscriber/latest/tracing_subscriber/fmt/struct.SubscriberBuilder.html .
