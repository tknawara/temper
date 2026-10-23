# Mandatory diagnostic contract

Pretty diagnostics are part of exercise correctness. A test failure without a
valid structured diagnostic is a broken harness, not an acceptable learner result.
The trainer owns rendering; packs supply semantic facts and labelled evidence.
Packs never emit their own ANSI layout or require the CLI to parse a traceback.

## Required diagnostic fields

| Field | Rule |
| --- | --- |
| `code` | Stable namespaced identifier such as `temper::git::byte-mismatch`. |
| `severity` | `error`, `warning` or `info`; failures normally use error. |
| `title` | A concise statement of the actual problem. |
| `explanation` | Why the observed behaviour violates this stage's contract. |
| `sources` | Captured evidence, with unique ID, display name, encoding, content and SHA-256. |
| `labels` | At least one primary label; each references evidence and an exact byte span. |
| `help` | At least one useful next step, appropriate to the learner's current stage. |
| `lesson` | Exact stage ID and stable page anchor for the relevant concept. |

Every test result has `diagnostics`, even when it is an empty list for a pass.
Every failure and harness error has at least one diagnostic. Overall run identity
binds diagnostics to the candidate and pack snapshot. Diagnostic messages must
not contain a full reference solution or instructions to skip a required check.

## Evidence and spans

An evidence source contains `id`, `name`, `encoding`, `content`, and `sha256`.
Encoding is `utf8` for captured text or `base64` for bytes. Hash the decoded
bytes. Each source is limited to 64 KiB decoded; large outputs use clearly labelled
bounded excerpts, with offsets relative to that excerpt. The Rust protocol limits
aggregate result evidence to 4 MiB and result JSON to 8 MiB; a diagnostic has at
most 16 sources and 64 labels. `temper-protocol` constants and schemas are the
authoritative limits, not an unbounded renderer or a tester's own defaults.

A label contains `source_id`, `start`, `end`, `role`, and `message`. Offsets are
zero-based byte offsets; end is exclusive. Empty spans are permitted at EOF or
an insertion point. UTF-8 spans must land on codepoint boundaries. The validator
rejects unknown sources, changed digests, out-of-range spans, duplicate source
IDs, empty guidance and missing primary labels.

Evidence can be actual source text, expected/actual bytes, a protocol transcript,
an observed directory listing, a structured state rendered as text, or a short
expected/actual fact record. A failed exit-status assertion can label the actual
exit code in that fact record. This is a real span over observed evidence; it is
not a guessed location in the learner's implementation.

Rust compiler diagnostics come from Cargo `--message-format=json` and provide
genuine source labels. The runtime captures source from the attempt snapshot and
translates offsets without reading a later edited workspace file. Behavioural
testers normally use output/fixture evidence. Terminal text snippets and hex
facts consume the same structured evidence as machine reports.

## Author SDK and quality gates

The sample pack's `tests/diagnostics.py` offers `equal_bytes`, `require` and `fact`.
These construct stable structured results rather than plain assertion strings.
Extend the SDK with process, filesystem, JSON, protocol and timeout assertions
as needed; do not weaken the diagnostic requirement to make authoring easier.

For each stage, include deliberately broken candidates exercising its important
failure categories. Qualification must prove that:

1. The intended test fails, rather than setup or the tester crashing.
2. Its diagnostic satisfies the schema and evidence-span invariants.
3. The labelled observation is the fact that actually failed.
4. Its help and lesson anchor are relevant and do not reveal an entire solution.
5. The final renderer is readable at normal/narrow terminal widths, without
   colour and in JSON mode, and survives Unicode/control characters safely.

Render a failure gallery as an author artifact for review. Useful exemplars
include a missing file, wrong bytes, truncated protocol frame, wrong state,
compiler span and timeout. Structure and span validity are enforceable by code;
the clarity and truthfulness of explanations require calibrated cases and review.
Do not claim that a JSON schema alone guarantees a good explanation.

For repository-side author review, generate the gallery from a fresh qualification
directory rather than historical handover output:

```sh
python3 tools/render_failure_gallery.py \
  --pack catalog/packs/git-loose-objects/0.1.0 \
  --evidence /tmp/temper-pack-qualification \
  --output /tmp/temper-failure-gallery.html
```

The renderer checks request/result identities against the selected pack and rejects
empty or stale evidence. The installed CLI embeds its qualifier, not repository
test suites or this optional HTML author-preview utility.

The supplied packs exercise structured validity through their negative matrices.
The Rust terminal renderer and protocol validation are implemented, but final
candidate-bound renderer/release qualification is a separate acceptance gate.
Consult `.temper/qualification.json` and `.temper/receipts/` for actual evidence;
the existence of this document is not a passing receipt or a formal proof.
