# Terminal output and diagnostics

The user's Gripsack/uv reference is a quality requirement. The current Gripsack
handover states that diagnostics are a product API with causal IDs, source origin,
structured JSON and readable terminal output. Its live renderer could not be
fetched here; do not claim pixel parity or invent its implementation libraries.

## Output design

- Deep green for active/successful work, muted secondary text and normal terminal
  foreground for content. A small spinner for unknown-duration work; a real
  completed/total bar only when the denominator is known.
- Stage identity and a short verb: Building, Testing, Committing. No elaborate
  banners or full-screen redraws. Collapse successful repetitive details and
  retain a concise final summary with counts, duration and next command.
- Pause/clear progress animation before rendering diagnostics. Never interleave
  compiler output into an active progress line. Cap redraw rate.
- Human progress/diagnostics go to stderr. `--json` emits one versioned final
  report to stdout without ANSI or a spinner; mutually exclusive `--jsonl`
  emits correlated event records rather than that report.
- Respect non-TTY output, `NO_COLOR`, `TERM=dumb`, `--color` and `--progress`.
  Plain output must retain all meaning. Narrow terminals wrap gracefully.
- Green does not substitute for text labels. Sanitize terminal control sequences
  in user output, paths and catalogue messages before rendering them.

The Rust CLI implements terminal progress in `progress.rs` and captured source/
byte rendering in `render.rs`; it does not depend on Gripsack's renderer. Typed
domain errors and a single presentation boundary keep styling separate from facts.

## Diagnostic data

Each diagnostic has a stable code, severity, concise title, causal run/test IDs,
plain explanation, zero or more labelled locations, and optional help/lesson links.
Both JSON and terminal rendering consume the same object.

Locations can describe:

1. An actual source span supplied by a compiler or manifest parser. Identify the
   captured file and digest; offsets are UTF-8 byte offsets with an exclusive end.
2. A range in actual/expected stdout, stderr or fixture bytes. Show a small hex or
   escaped-text comparison and the first mismatch offset.
3. A lesson/spec anchor or named invariant when no source location is known.

A black-box test cannot infer which Rust source line caused a wrong output.
Do not fabricate a source span. If the learner has edited the file since the test,
show the captured snippet or flag that its location belongs to an earlier snapshot.

Example semantic failure: `temper::object::length_mismatch`, title "The blob header
declares 4 bytes, but the payload contains 5", with a byte-range label on the
header and a link to the stage's byte-length explanation. Example compile failure:
preserve Rust's real labels and suggested fix, plus the build/run context.

Rust pack build adapters invoke Cargo with `--message-format=json`. The runtime
extracts compiler messages from bounded captured output, retaining real source
text from the attempt snapshot and valid compiler spans rather than re-reading
the edited workspace. Captured sources are limited to 64 KiB and compiler
diagnostics to 16 per attempt. The renderer presents textual labelled snippets
and binary/hex evidence facts; it does not invent implementation locations from
black-box output. Raw stdout/stderr remain separate bounded local artifacts.

Diagnostics distinguish learner failure, bad catalogue, missing dependency,
compiler error, timeout, cancellation, protocol mismatch and Git conflict.
Do not tell the learner to fix code when the tester itself failed.

## Lesson visual system

Light palettes retain the Git course's restrained green/serif design and the
other courses' blue technical design. All use generous reading measure,
monospace examples and responsive SVGs. Lessons, diagrams and diagnostic
galleries follow `prefers-color-scheme`. Dark mode uses neutral charcoal surfaces,
soft foreground text, restrained blue/periwinkle accents and amber warnings;
green/red remain small semantic highlights rather than an overall canvas tint.
Theme changes are CSS-only and do not relax publication policy or load remote
assets. Verify both schemes at desktop and narrow widths.

Use the same concept terminology in lesson, test names and diagnostics. Make
every diagram explain a relationship, state transition or byte layout. Preserve
text equivalents and avoid relying on colour alone. Keep solutions separate.
