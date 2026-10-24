# Sources and scope

This is an original exercise, independently written from public Git format and CLI documentation.
No commercial course text or tester implementation was copied.

- https://git-scm.com/book/en/v2/Git-Internals-Git-Objects — blob representation and loose-object storage.
- https://git-scm.com/docs/git-hash-object — hash and write command context.
- https://git-scm.com/docs/git-cat-file — object reading context.

Inspected 19 October 2026. The local spec defines the supported subset and error behaviour.
No trees, commits, index, branches beyond initial HEAD, clone, networking, packfiles, concurrency,
crash durability or production security claim. These are separate future exercises.

Python and Rust starters, five cumulative solution snapshots per language, and stage-specific
negative controls are supplied. Both profiles are required by author qualification:
starter failure, cumulative passes, next-stage failures and killed mutants.
Qualification receipts outside the immutable pack record the executed results and exact digest.

Rust uses pinned `sha1` 0.10.7 and `flate2` 1.1.9 with committed dependency lockfiles.
Each snapshot is a standalone Cargo project. The build adapter uses `--locked --offline`
with its target directory outside the source snapshot. Populate the Cargo dependency cache
before qualification (for example with `cargo fetch --locked --manifest-path
catalog/packs/git-loose-objects/0.2.0/starters/rust/Cargo.toml`); qualification itself stays offline.

Run `python3 tools/catalog_tool.py verify catalog/packs/git-loose-objects/0.2.0
--out /tmp/git-qualification-FRESH` from the repository root, on one command
line. The output directory must be fresh and outside the pack. The independent oracle
compares both final-stage profiles with real Git hashing and cross-reads loose objects
in both directions. Receipts bind the exact pack bytes and author validator.

Stage boundaries are explicit: s01 initializes only; s02 adds hash-only mode; s03 adds
compressed writes; s04 adds valid-object reads; s05 adds canonical headers, length and
identity checks, and strict compressed-stream consumption. No earlier snapshot includes
all later behavior merely hidden behind a stage constant.

The beginner teaching refresh also consults [Git References](https://git-scm.com/book/en/v2/Git-Internals-Git-References) for HEAD and branch terminology. Its original worked traces, prediction questions and safe experiments draw pedagogical inspiration from [Python Crash Course's fundamentals-to-projects structure](https://nostarch.com/python-crash-course-3rd-edition) and [Software Carpentry's novice lesson structure](https://swcarpentry.github.io/git-novice/01-basics.html), not copied prose or a particular author's voice. All necessary explanations remain in the offline lessons.
