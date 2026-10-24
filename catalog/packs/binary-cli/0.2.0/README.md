# Bytepipe: two evenings of binary CLI work

Prerequisites: basic functions, conditions, byte arrays, slices, and a terminal in Python or Rust. Start with `starters/python/main.py` or the complete Cargo project in `starters/rust`; use a separate learner directory. Implement stage 1 in about 30 minutes and stage 2 in about 45 minutes, allowing extra time on each evening for experiments and diagnosis.

1. Read `pages/s01.html` or `stages/s01/lesson.md`. Implement the `copy` command.
2. Read `pages/s02.html` or `stages/s02/lesson.md`. Keep `copy` and add `unframe`.
3. Use the stage hints before revealing `stages/sNN/explanation.md` and the cumulative snapshot under `solutions/python/sNN` or `solutions/rust/sNN`.

Example invocation: `python3 main.py copy < input.bin > output.bin`. The Rust artifact runs as `bytepipe copy < input.bin > output.bin`. Rust uses `Read::read_to_end`, `Write::write_all`, and, in stage 2, `u16::from_be_bytes`; neither profile decodes input as text.

The manifest is the installation contract. From the repository root, use `python3 tools/catalog_tool.py verify catalog/packs/binary-cli/0.2.0 --out /tmp/bytepipe-qualification` with a fresh output directory outside the pack. Both Rust and Python are required: the matrix verifies meaningful starter failures, cumulative solution passes, next-stage failures and named mutant kills. Actual digest-bound receipts establish qualification; source availability alone does not. Normal learners use `temper test`, `temper hint --level 2`, and `temper solution show` from their workspace. The solution view is complete and read-only.

The static publication includes only pages/*.html, pages/*.css, and diagrams/*.svg. Reference solutions, explanation walkthroughs, test internals, starter files, and evidence are not part of that publication. Qualification receipts must be kept outside this pack. No catalogue registration or learner Git submission is performed by this deliverable.
