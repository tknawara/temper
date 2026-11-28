---
rfc: "2026-11-28-terminal-ui-and-coaching"
title: "A keyboard-driven practice UI and portable coaching"
status: draft
implementation: not-started
authors:
  - codex
created: 2026-11-28
updated: 2026-11-28
issue: https://github.com/tknawara/temper/issues/3
milestone: null
supersedes: []
superseded_by: []
blocked_on: []
---

# RFC: A keyboard-driven practice UI and portable coaching

## Motivation

The current shell and editor workflow works well inside a project. It takes several separate decisions to find an exercise, pick today's workload and reconstruct enough context for a coach. Add an optional native Rust `temper ui` that also works before a workspace has been opened. The learner can leave it for the editor or the regular CLI at any time.

## Proof obligations and evidence

- Navigation, filtering, preview and refresh are reads. Only explicit commands can create an attempt, reveal teaching, run a test, launch a coach or submit a stage. Exercise each command from a real PTY against the same application services used by the CLI.
- The runtime owns workspace snapshots, tests, submissions and their recovery. A TUI refresh after a CLI submission must show exactly the status the CLI returns.
- A coach export is a deliberately assembled local document. The default debug bundle already has a narrower contract. Keep these as distinct operations. Test the actual bytes with sentinel hidden hints, unrevealed reference code, unrelated files and environment values. The logic that marks assistance must distinguish preview, cancel, actual help and full reveal.
- Terminal restoration, screen size, editor launches and process availability are host behavior to exercise on Linux/WSL. Existing formal claims remain scoped as described in [Temper's formal policy](../../formal/policy.json).

## Screens and interactions

These are design mockups. The weekday and weekend rows show examples with existing history. Status data comes from the local runtime.

### Today on a weekday

![Weekday plan with AtCoder Vacation and an optional LeetCode recall](practice-ui/today-weekday.svg)

Select the main exercise or optional recall. Show session kind, time estimate, source and the reason for the pick. Hide topic tags on a fresh daily card. Change time, kind or count without losing the saved default plan.

### Today on a weekend

![Weekend session resuming the Git blob identifier stage](practice-ui/today-weekend.svg)

Show the current stage, language, completed stage count, last note and workspace path. Enter resumes the lesson. A separate action links an existing workspace or starts a new one. The learner can explicitly switch to shorts.

### Catalogue

![Search results for trees across Codeforces and CSES](practice-ui/catalogue.svg)

Incremental multi-term search matches title, tag, source, kind and language. Keep the selected row, query and scroll position when returning from a card. Examples include `codeforces trees`, `leetcode dp` and `rust protocols`. Cards display official links and qualification per language profile. The Progress tab shows site/topic filters, unique problems, recent attempts, evidence source, assistance and next review. Selecting a row opens its underlying history.

### A learner asks for help

![A debugging preview with the failing input and expected and actual output](practice-ui/coach.svg)

The pictured candidate reports 109 on Vacation. A useful first question is “Which pair of activities gives 109, and is that pair allowed on consecutive days?” The coach should wait for the answer and continue from the learner's reasoning.

| Action | Context and behavior |
| --- | --- |
| Hint | Reveal one authored hint at a time and record the level. Hints work offline. |
| Debug my solution | Include the learner's approach, selected current source and most recent relevant failure. Start with a concrete case and the first divergent state. If there is no failing case, ask for one or help construct it. |
| Walk me through it | Work one small example together. Ask the learner to state an invariant, derive the update, then explain complexity. Pause after each step. |
| Reveal solution | On explicit confirmation, record the reveal and open the worked explanation and reference source read-only. A later retry receives a fresh starter. |

### Keyboard and accessibility

Use visible selection plus text labels so color is optional. Support arrow keys, Enter, Escape and discoverable help. For 80×24, stack metadata beneath the selected title and collapse the preview into a detail view. Longer lines scroll or wrap. On resize, keep selection and focus. Suspend raw mode for the editor or external assistant and restore the terminal on normal exit, cancellation and launch failure. A non-TTY invocation points to the equivalent ordinary CLI commands.

## Coach contract

Represent each walkthrough skill as versioned, portable teaching instructions and a mode. The service assembles a preview of the exact handoff before export or launch. Include card ID/revision and public link, language, active attempt, the code the learner selected, learner-selected notes, prior outcomes, hints already seen and bounded relevant diagnostics. Identify the tested snapshot alongside the current source. If they differ, mark the evidence as stale and offer a retest. Normalize terminal controls in rendered diagnostics.

Default to exporting a local brief. A configured terminal assistant can read the same brief on explicit launch. Use a fixed executable and argument vector, and send the content through a file or standard input. Leave raw source and notes out of general logs and debug bundles. The generated brief excludes hidden hints, full solutions, judge credentials and unrelated files. Once delivered to an external assistant, these pedagogical instructions guide its behavior; the enforceable product checks cover Temper's own export, assistance log and reveal operation.

## Alternatives and rollout

A separate Python trainer demonstrated the daily loop and basic selection in a pilot. Keeping two progress writers long-term would make it difficult to resume a project accurately. Build the native optional command on shared application services; leave the stable headless commands available for scripts, accessibility and tests. Keep UI-only state such as focus and scroll local to the renderer. Evaluate a Rust terminal library against the static musl build, notices, PTY behavior and dependency footprint before adding it. The website or a future organization can link to the catalogue independently of this work.

Implement the screens in [#10](https://github.com/tknawara/temper/issues/10), portable coaching in [#11](https://github.com/tknawara/temper/issues/11) and real-binary qualification in [#12](https://github.com/tknawara/temper/issues/12). The data and planning contracts are [catalogue and sources](2026-11-28-practice-catalogue-and-sources.md) and [daily plans](2026-11-28-daily-plans-and-progress.md). RFC review is **S**.

## Decision log

2026-11-28 — Proposed for grooming with four terminal mockups. The terminal assistant and native UI are optional entry points. The established local CLI workflow remains supported.
