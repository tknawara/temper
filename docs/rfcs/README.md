# Temper RFCs and practice backlog

The design records use the dated filenames, frontmatter and tracking-issue convention in [Gripsack](https://github.com/gripsack-dev/gripsack/tree/main/docs/rfcs) and [Writfold](https://github.com/writfold-dev/writfold/tree/main/docs/rfcs). GitHub issues carry scope, size, dependencies and acceptance. RFCs record decisions. These proposals await grooming.

## Start here

Read the three RFCs, then pick up [#4](https://github.com/tknawara/temper/issues/4). The first usable milestone is **one real AtCoder Vacation attempt** through the native CLI in [#5](https://github.com/tknawara/temper/issues/5): find the card, start it, run a C++ solution, inspect one failing case, record a result and reopen the saved attempt. This proves the common path before expanding the content or terminal screens. The issues are sized by relative delivery effort and integration risk. **S** is a localized review or change, **M** covers one subsystem and its contract tests, and **L** spans several boundaries or a substantial piece of content qualification. The three RFC review sizes cover review work only.

| RFC | Decision | Implementation | Review issue | Size |
| --- | --- | --- | --- | --- |
| [A curated catalogue for short problems and project packs](2026-11-28-practice-catalogue-and-sources.md) | Draft | Not started | [#1](https://github.com/tknawara/temper/issues/1) | S |
| [Daily plans, weekend projects and practice history](2026-11-28-daily-plans-and-progress.md) | Draft | Not started | [#2](https://github.com/tknawara/temper/issues/2) | S |
| [A keyboard-driven practice UI and portable coaching](2026-11-28-terminal-ui-and-coaching.md) | Draft | Not started | [#3](https://github.com/tknawara/temper/issues/3) | S |

## Implementation handoff

| Order | Issue | Size | Depends on |
| --- | --- | --- | --- |
| First | [#4](https://github.com/tknawara/temper/issues/4) Admit short problems and project packs into one searchable catalogue | M | Catalogue decision |
| Then | [#5](https://github.com/tknawara/temper/issues/5) Run C++ short attempts locally and preserve outcome evidence | L | [#4](https://github.com/tknawara/temper/issues/4) |
| Content | [#6](https://github.com/tknawara/temper/issues/6) Qualify the LeetCode and AtCoder starter cards | M | [#5](https://github.com/tknawara/temper/issues/5) |
| Content | [#7](https://github.com/tknawara/temper/issues/7) Qualify the CSES and Codeforces starter cards | L | [#5](https://github.com/tknawara/temper/issues/5) |
| Planning | [#8](https://github.com/tknawara/temper/issues/8) Persist the daily queue and schedule fresh attempts and recall | M | [#4](https://github.com/tknawara/temper/issues/4), [#5](https://github.com/tknawara/temper/issues/5) |
| Projects | [#9](https://github.com/tknawara/temper/issues/9) Resume an existing Temper project as a weekend session | M | [#4](https://github.com/tknawara/temper/issues/4) |
| Interface | [#10](https://github.com/tknawara/temper/issues/10) Build the keyboard-driven Today, Catalogue and Progress screens | L | [#4](https://github.com/tknawara/temper/issues/4), [#5](https://github.com/tknawara/temper/issues/5), [#8](https://github.com/tknawara/temper/issues/8), [#9](https://github.com/tknawara/temper/issues/9) |
| Coaching | [#11](https://github.com/tknawara/temper/issues/11) Add progressive teaching and a portable, previewable coach brief | M | [#5](https://github.com/tknawara/temper/issues/5) |
| Release | [#12](https://github.com/tknawara/temper/issues/12) Qualify the end-to-end practice journeys on a real Temper build | M | [#6](https://github.com/tknawara/temper/issues/6), [#7](https://github.com/tknawara/temper/issues/7), [#8](https://github.com/tknawara/temper/issues/8), [#9](https://github.com/tknawara/temper/issues/9), [#10](https://github.com/tknawara/temper/issues/10), [#11](https://github.com/tknawara/temper/issues/11) |
| Later | [#13](https://github.com/tknawara/temper/issues/13) Evaluate opt-in Codeforces history import by public handle | M | [#4](https://github.com/tknawara/temper/issues/4), [#5](https://github.com/tknawara/temper/issues/5) |

After the first slice, catalogue authors can qualify the remaining cards while the planner and project-resume work proceed. Coaching can use the headless runner before the UI is ready. Finish the offline release at [#12](https://github.com/tknawara/temper/issues/12). [#13](https://github.com/tknawara/temper/issues/13) is a separate follow-up for public-handle history import. A future organization or website is independent of this pickup order.

## Review and closure

Record an adopted or revised decision in the dated file. Use `Refs #N` while implementing a slice and `Closes #N` in the change that satisfies its acceptance checks. Update the registry with the as-built state. An RFC document or design PR alone is not evidence of a delivered feature.
