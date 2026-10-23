# Lesson authoring standard

Write every lesson as a self-contained explanation of its concepts, not a reading list.
Use a consistent visual language with diagrams that expose structure, data layout or state change.

Each stage needs: a concrete learning objective; prerequisite recap; explanation of every new concept;
one worked example with exact intermediate values; a meaningful labelled diagram; a normative CLI
contract; edge cases; a common misconception; a check-your-understanding question; progressive hints;
and a separate solution walkthrough. References deepen the lesson, but must not supply missing teaching.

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

Inspect diagrams at desktop and narrow widths, test links and offline loads, check contrast and text
overflow, and reconcile every example, assertion and picture with the same normative specification.
Use SVG for diagrams; do not use image generation for exact byte layouts or technical relationships.

Author qualification uses `temper pack verify PATH [--out FRESH_DIRECTORY]`;
`temper pack lint PATH` only validates. Both embedded exercises (`binary-cli`
and `git-loose-objects`) provide Rust/Python starters, cumulative stage solutions
and negative candidates. Keep digest-bound qualification receipts outside the
pack's digest inputs (`catalog/qualifications/` in this repository), and regenerate
them after changing any pack byte, including compiler adapter flags. Receipt
status applies only to the exact profile and digest actually exercised. Preserve
all lesson, diagnostic and M0–M4/P0–P15 acceptance requirements; an author receipt
does not substitute for final executable qualification or whole-application proof.
