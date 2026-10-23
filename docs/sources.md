# Research and continuity

Inspected on 19 October 2026. These sources informed the design; the pack text,
specifications and tests are original.

- Exercism test-runner interface: https://exercism.org/docs/building/tooling/test-runners/interface
  — executable boundary, writable result directory and structured test facts.
- CodeCrafters public tester template: https://github.com/codecrafters-io/tester-template
  — external executable under test and selected-case metadata.
- BuildKit: https://github.com/moby/buildkit
- Local/tar exporter: https://docs.docker.com/build/exporters/local-tar/
  — exporting application artifacts to a directory rather than requiring an image registry.
- Typst SVG: https://www.typst.app/docs/reference/svg/
  — SVG export, glyph outlines and the need for a separate accessible text equivalent.
- WSL networking: https://learn.microsoft.com/en-us/windows/wsl/networking
  — Windows browser access to Linux-hosted localhost services.
- Miette: https://github.com/zkat/miette
- Indicatif: https://docs.rs/indicatif/latest/indicatif/
  — candidate presentation libraries, not assertions about Gripsack's implementation.
- Git objects: https://git-scm.com/book/en/v2/Git-Internals-Git-Objects
- Git CLI references: https://git-scm.com/docs/git-hash-object and https://git-scm.com/docs/git-cat-file

Continuity sources actually read: `cadence-handover.html`, revision 1, 8 October
2026; `gripsack-architecture-projects-and-nix-gaps.md`, version 5, 23 September
2026, particularly its diagnostics/product API section. Cadence's original TUI
requirement does not apply after the user's explicit change to CLI + browser.
Its Linux/WSL, shared engine, project-owned gates and source-bound evidence
principles still apply. The user's latest instruction supplies the BuildKit
choice and green uv-style output direction.

The live gripsack.dev site and GitHub renderer could not be retrieved through
the web tool. No claim of current visual/library parity is made.
