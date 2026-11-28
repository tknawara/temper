---
rfc: "2026-11-28-daily-plans-and-progress"
title: "Daily plans, weekend projects and practice history"
status: draft
implementation: not-started
authors:
  - codex
created: 2026-11-28
updated: 2026-11-28
issue: https://github.com/tknawara/temper/issues/2
milestone: null
supersedes: []
superseded_by: []
blocked_on: []
---

# RFC: Daily plans, weekend projects and practice history

## Motivation

A short session needs a decision the learner can act on immediately. A weekend session needs a reliable pointer back into a project. The existing `status` command already reports the pinned workspace, current stage, completed stages, assistance and note. Extending this into a daily plan should preserve those facts across CLI and TUI use.

## Proof obligations and evidence

1. The same local date, saved plan options and learner profile resolve to the same ordered item IDs across restarts. An item's status can change during the day. Selection writes use a unique key and transactional initialization so two clients converge.
2. Each plan has distinct logical IDs and fits its requested item cap. Completion in the planner never implies a passing project stage or verified judge verdict. Test with a locally green, manually rejected attempt.
3. Assistance is monotonic within an attempt. A new attempt owns new learner files. An imported verdict with unknown assistance cannot count as independent. Exercise correction, replay and concurrent-open fixtures.
4. Read project status through the project runtime. Watch a stage advance via the ordinary CLI, then reopen Today. Remove or rename the workspace and verify clean recovery. Map affected claims to [Temper's formal policy](../../formal/policy.json) during implementation. Date arithmetic and UI snapshots need deterministic fixtures.

## Decision

Proposed headless entry points include `temper today --json`, `temper today --mode short --count 4` and `temper today --mode project`. The TUI calls the same application services. Take the clock, local calendar date, time budget and policy version as explicit planner inputs. Persist the first plan for a local date and explicit settings. Keep an existing plan when adding catalogue content. Missing or superseded cards remain identifiable. Surface an unavailable item and allow an explicit replacement. Record the reason for each pick.

| Session | Selection |
| --- | --- |
| Weekday default | One main problem. Prefer an unfinished short attempt, then a fresh qualified card that fits the budget, then a due review. Add at most one optional, distinct due recall. |
| Weekend default | Offer the most recently used resumable workspace for one stage. New users see one suitable starter project, with Git loose objects as the Rust default when available. Start and link are explicit. |
| Explicit short session | A learner may request 1–4 slots and a time budget on any day. Reserve a due recall slot when appropriate, then fill from eligible cards. Stop when the budget or candidate pool is exhausted. Show the actual count. |
| Time and tie breaks | Use elapsed calendar days in the learner's local timezone. Order due recalls by oldest due date then stable item ID. Break fresh-card ties by curated curriculum order then stable ID. Missing days produce no accumulated workload. |
| Empty or unavailable | Show caught up, a smaller session, or a link/relink action. Starting a new plan or changing a mode is explicit. A failed lookup cannot advance a project or consume an attempt. |

### What progress means

An attempt records problem/profile and pinned content revision, a start/end, source snapshots, local-check results, assistance events and optional external verdict with provenance. “Practised locally”, “stuck”, “manual judge accepted” and “imported verdict” answer different questions. Distinguish a non-accepted external submission from a completed solve. Show totals by site and topic, count unique problems separately from attempts, and offer the underlying history. Assistance has independent, hinted/coached, solution-viewed and unknown cases. A claim of independence requires a finished attempt and an explicit learner declaration. Use an event or correction record for external help discovered after the fact.

| Highest applicable condition on the finished attempt | Earliest recall |
| --- | --- |
| Stuck, judge rejected without a subsequent solve on this attempt, or full solution viewed | In 1 day |
| Hinted/coached acceptance or local-only practice | In 3 days |
| Consecutive independently declared accepted attempts on that problem | After 7, then 14, then 30 days, capped at 30 |
| Imported acceptance with unknown assistance | Historical evidence. Offer a fresh local attempt to establish recall evidence. |

Choose the earliest applicable interval. A correction from independent to assisted recomputes future eligibility. A saved plan remains stable. Preparing or previewing a coach brief alone does not record assistance. A user can log outside help. Use different fields for provider verdict and learning outcome so that a wrong submission followed by an independent acceptance remains intelligible.

### Worked journeys

- **Friday, 35 minutes.** With an eligible Vacation card and an existing due LeetCode 3041 recall, offer both. An empty profile gets just the main problem. No hard-coded account history enters a fresh install.
- **Saturday, 60 minutes.** A linked Git workspace finished `s01`. Offer its real next stage `s02 · Compute a Git blob identifier` and last note. If the learner runs `temper submit` in another shell, the TUI reflects the new state on refresh. If the path moved, offer relinking with identity verification.
- **Monday after a missed week.** Show the current daily cap. Carry any open attempt, add one due recall if it fits, and leave other due work visible in Progress.
- **Offline after solving elsewhere.** Record a manual verdict with the optional judge URL. A subsequent import may attach a provider observation; it cannot rewrite the learner's source or infer hint use.

## Alternatives, compatibility and rollout

A randomized daily feed makes resuming unpleasant. A single mastery percentage hides whether a learner could reproduce an answer unaided. The proposed history exposes the actual evidence and keeps the review intervals editable as policy evolves. Use the repository's local transactional storage conventions for new state. Keep the project workspace as the source of truth for its stage and Git submissions; the cross-workspace index stores where to find it. If an index entry is lost, the user can relink the workspace.

The contracts are [A curated catalogue for short problems and project packs](2026-11-28-practice-catalogue-and-sources.md) and [A keyboard-driven practice UI and portable coaching](2026-11-28-terminal-ui-and-coaching.md). Implement attempts in [#5](https://github.com/tknawara/temper/issues/5), plan/history in [#8](https://github.com/tknawara/temper/issues/8) and project resumption in [#9](https://github.com/tknawara/temper/issues/9). Exercise their integration in [#12](https://github.com/tknawara/temper/issues/12). RFC review is **S**.

## Decision log

2026-11-28 — Proposed defaults. Session length and recall intervals are design estimates to tune after real use. No release date is assigned.
