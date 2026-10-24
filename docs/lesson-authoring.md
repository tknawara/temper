# Lesson authoring standard

## Teach a beginner, not a checklist

Write original, self-contained mini-chapters that make the learner want to try the
next experiment. A short summary of acceptance criteria is not a lesson, even if
it has every expected heading. Assume basic variables and functions; teach the
domain vocabulary before relying on it. Bytes, hexadecimal notation, pipes,
repositories, sockets and clocks are not implicit prerequisites. State any real
prerequisites and give a useful recap rather than sending the learner elsewhere.

Begin with a concrete motivating problem: what is someone trying to preserve,
send or recover, and what goes wrong with the simplest approach? Build a mental
model that answers that problem. A light narrative or playful example can make
the chapter enjoyable, but explain where an analogy stops matching the machine.
Keep the tone patient and conversational, never condescending or padded.

Develop the explanation through a worked trace with exact intermediate values.
Show how input becomes output and why each transformation exists; introduce the
notation, commands and flags before asking the reader to use them. For example,
“hash the blob” leaves a beginner guessing. Teach the distinction between payload
bytes and the header-plus-NUL representation, count bytes rather than displayed
characters, and explain why adding a newline changes the identity. Establish
numeric, hash and byte examples by calculation or an independent oracle; never
invent command output. A labelled diagram should expose the same structure,
layout or state transition as the trace, with an accessible prose equivalent.

Invite a small safe experiment, ask for a prediction before revealing its result,
then explain the observation and a plausible wrong prediction. Provide reasoning
with check-your-understanding answers, not just “correct/incorrect.” Experiments
must identify their working directory, inputs and effects. Use disposable scratch
directories for repository internals and corrupted files; never tell a learner to
edit or delete the managed workspace's `.git`. Distinguish that outer repository
from the exercise's scratch repositories. Explain how to stop local servers and
avoid changing unrelated files or listening publicly.

Only after building understanding, connect the model to an implementation plan:
small operations, useful APIs, invariants, edge cases and likely debugging clues.
Finish with a concise normative CLI/protocol contract. Clearly distinguish the
educational subset from a production implementation. Keep stage IDs, diagnostic
anchors, executable behavior and acceptance requirements stable when improving
prose; do not silently add functionality to make the story more impressive.

Depth is causal explanation, reproducible examples and useful feedback, not a
word count. More headings, repeated definitions, decorative anecdotes or a long
reading list cannot repair missing teaching. Do not add prose-length, required-
phrase or source-wording tests. Automated checks can detect broken links or
invalid examples; they cannot certify clarity, enjoyment or pedagogical quality.
A reviewer must read the chapter as a newcomer and explain what a learner can now
predict, try and debug without outside reading.

## Hints and complete solutions are part of the lesson

Every stage needs progressive `hints.json` entries: first a mental-model nudge;
then a small, concrete Rust snippet and Python snippet explaining the relevant
mechanism; then an actionable integration or debugging hint. Markdown code fences
fit inside the existing JSON strings. Explain the snippets' inputs, APIs and
limitations, keep them stage-specific, and do not turn a hint into the complete
implementation. Match the languages actually supported by the pack.

Make assistance easy to find in the public lesson, with runnable commands using
the actual stage ID. For a stage named `s01` supporting Rust and Python, show:

```sh
temper hint
temper hint --level 2
temper hint --level 3 --stage s01
temper solution show --stage s01 --profile rust
temper solution show --stage s01 --profile python
```

`temper hint` always defaults to level 1; repeating it does not unlock the next
hint. Request level 2 or 3 explicitly; the response includes hints up to that
level. `--stage` selects a particular stage. Without explicit selectors,
`temper solution show` uses the current stage and workspace profile.

Explain that revealing help records assistance, not failure, and does not
overwrite the learner's files. Give permission to use a solution when stuck.
Private `explanation.md` must be a complete-solution walkthrough, not a copy of
the spec: explain the design and trace the cumulative reference implementation
in each supported language, including error paths and language-specific choices.
Suggest comparing one failing behavior, closing the solution, retrying the change
in the learner's own code and testing again. Keep complete runnable solutions
separate from both hints and the public chapter.

## Offline publication and visual design

Ship Markdown sources and pre-rendered HTML/CSS/SVG. All lesson assets must work offline. Preserve
SVG source, or Typst source plus a build receipt. Diagrams require an accessible prose equivalent.
Typst SVG uses glyph outlines, so its text alone is insufficient for accessibility. The exported SVG
must not require the learner to install Typst or the author's fonts. Record Typst/compiler/font inputs
when used; use licensed redistributable fonts or render glyph outlines rather than bundling restricted fonts.

For a single-page Typst figure, the supported route is `typst compile figure.typ figure.svg` with the
author's chosen font path. Pin the actual tool and font inputs in the authoring build.
The supplied packs use hand-authored SVG, not a claimed Typst build.

Keep reference solutions outside the ordinary static lesson publication. A local lesson page must not
contain a hidden full solution in its DOM or link into the solutions tree.
`temper solution show [--stage ID] [--profile NAME]` records assistance and prints
a read-only terminal/JSON view of solution files and explanation. The private
static HTTP server never serves those files. Do not overwrite a learner's work.

Use a readable, system-aware light/dark palette with CSS, not a new JavaScript
theme dependency. Preserve the light theme. Large dark surfaces must be neutral
charcoal rather than green- or blue-tinted canvases. The current palette uses page
`#17181c`, sidebar `#1b1d23`, surface `#22252d`, primary text `#e3e5e8`, secondary
text `#b7bbc6`, borders `#4e5564`, restrained link/focus accents `#9bbcff`, warning
amber `#d4b078`, and code surface/text `#14161b` / `#d4dae5`. Reserve small green
and red highlights for semantic success/failure; do not rely on color alone.
Keep normal text contrast at least 4.5:1 and keyboard focus visible. SVGs must
adapt too: a neutral page surrounding a glaring white diagram is not dark-mode
support.

Inspect actual pages and diagnostic examples in a real browser at desktop and
narrow widths in both color schemes. Check paragraph readability, line length,
code scrolling, diagram labels, focus, links, offline loads and overflow. Record
the browser, viewport, scheme, pages reviewed and concrete findings. Source
inspection, screenshots of only one scheme and an automated link check do not
replace this review. Reconcile every example, assertion and picture with the same
normative specification. Use SVG for diagrams; do not use image generation for
exact byte layouts or technical relationships.

## Current implementation standards and author qualification

Use the repository's current toolchain and coding standards rather than historical receipts as version policy.
The trainer workspace pins Rust **1.98.0** with **edition 2024**; the current
standalone exercise profiles declare **edition 2021**. Respect each manifest's edition.
Supporting Python uses **Python 3**; the pack launch command is `python3`, not a
promise that an arbitrary minor version was qualified. Record the interpreter
actually exercised. Follow the pins in `Dockerfile` and `dev/host_tools.py`:
Ruff is currently **0.14.1**, and host validation uses isolated dependencies
rather than changing global Python installations. Prefer meaningful types,
descriptive names, small functions, structured errors and byte-safe I/O in both
languages. Explain relevant Rust ownership/error handling and Python byte/text
choices without imposing the trainer's architecture on beginner solutions.
See [engineering standards](09-milestones-and-quality.md) and
[build and release](05-build-and-release.md) for the authoritative gate policy.

Author qualification uses `temper pack verify PATH [--out FRESH_DIRECTORY]`;
`temper pack lint PATH` only validates and does not qualify an exercise. Complete
author qualification covers every required profile, not just the easiest one:

- The starter fails the first stage with a learner failure, not a broken harness.
- Each cumulative solution passes all stages through its declared stage.
- Each non-final solution fails the next stage, demonstrating genuinely new work.
- Each profile has stage mutant coverage; negative candidates fail their named
  kill tests, not merely some unrelated assertion.
- Every declared author check passes, including independent oracle and lesson
  checks where supplied, and the pack digest remains unchanged throughout.

Draft profiles are not qualified by default; exercise them explicitly with
`python3 tools/catalog_tool.py verify PATH --out FRESH_DIRECTORY --include-draft`
before making claims about them. The current
catalogue includes `binary-cli`, `git-loose-objects` and `redis-server`, with
Rust/Python profile assets; assets alone do not prove qualification. Keep
digest-bound receipts outside the pack's digest inputs (`catalog/qualifications/`
in this repository), and regenerate them after changing any pack byte, including
lesson prose, diagrams or compiler adapter flags. Receipt status applies only to
the exact profiles and digest exercised. Native author execution is trusted, not
a sandbox.

Keep mechanical qualification separate from recorded teaching/browser review.
Neither substitutes for the other. Preserve all lesson, diagnostic and M0–M4/
P0–P15 acceptance requirements; an author receipt does not substitute for final
executable qualification, release evidence or whole-application proof.

## References and original authorship

Use references to verify facts and offer deeper reading, not to outsource the
chapter. Record source URLs, consulted scope and provenance in the pack's existing
source record. Write original prose and examples; do not copy book text or imitate
a particular author's voice. The following informed this teaching approach:

- [Python Crash Course, third edition (No Starch Press)](https://nostarch.com/python-crash-course-3rd-edition):
  fundamentals, practice and progressively larger meaningful projects. This is
  pedagogical inspiration, not permission to reproduce the book.
- [Software Carpentry: Automated Version Control](https://swcarpentry.github.io/git-novice/01-basics.html):
  a motivating scenario, explicit learning questions and prediction challenges
  with explained answers.
- [Pro Git: Git Objects](https://git-scm.com/book/en/v2/Git-Internals-Git-Objects)
  and [Git References](https://git-scm.com/book/en/v2/Git-Internals-Git-References):
  technical verification for object representation, content addressing and HEAD.

Adapt the teaching principles to the topic. For a Redis subset, for example,
explain streams and partial reads before framing, state lifetime before shared
state, and elapsed monotonic time before expiration. Cite the relevant protocol
sources and state the subset's limits rather than claiming full Redis support.
