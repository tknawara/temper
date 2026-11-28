---
rfc: "2026-11-28-practice-catalogue-and-sources"
title: "A curated catalogue for short problems and project packs"
status: draft
implementation: not-started
authors:
  - codex
created: 2026-11-28
updated: 2026-11-28
issue: https://github.com/tknawara/temper/issues/1
milestone: null
supersedes: []
superseded_by: []
blocked_on: []
---

# RFC: A curated catalogue for short problems and project packs

## Motivation

A learner who spends Friday on AtCoder and Saturday implementing Git should be able to find both from the same terminal. The existing runtime already knows how to qualify and pin project packs. Short problems need a source identity, a judge-compatible entry point, original teaching material and an attempt history that survives changing websites.

## Proof obligations and evidence

- Catalogue admission must preserve provider-qualified identity. A title, translated slug or link change cannot merge two problems. Witnesses include two providers using the same numeric ID and one provider changing its slug.
- A local check observes a particular source snapshot against a particular case set. It cannot mint a provider verdict. Each recorded verdict carries its evidence source. Delete the source discriminator in a negative control and the acceptance suite must fail.
- An existing installed project retains its pinned digest after browsing, upgrading the short catalogue or changing the repository owner. Exercise an old workspace through the native CLI. These are proposed admission and runtime checks. Temper's existing formal claims and their scope are recorded in [formal/policy.json](../../formal/policy.json).

## Decision and ownership

Expose an application-level catalogue view with two item kinds. A **project** refers to an installed pack and its qualified profiles and stages. A **short problem** has an independently versioned card and a qualified judge adapter. Reuse Temper's source capture, process supervision, diagnostic protocol and evidence store where the contracts match. Adding a short card should require assets and author qualification, with runtime changes reserved for a genuinely new adapter. Start in the existing Rust crates and measure any need for a new crate during implementation.

| Field | Contract |
| --- | --- |
| Logical ID | For example `leetcode:560`, `codeforces:279/B`, `atcoder:dp/dp_c`, `cses:1660`. Project identity comes from the existing pack. GitHub owner, display title and judge handle play no part in the key. |
| Revision | Record the content version and digest for each attempt. Preserve historical identities and attribution when a source moves or an entry is withdrawn. |
| Discovery | Display title, official URL, kind, author-selected topic tags, language profiles, time band and optional source difficulty with its original scale. An absent difficulty is unknown. |
| Teaching assets | Original brief and constraints, local harness contract, progressive hints, worked example, invariant, complexity, common error and separately revealed reference code. Mark source, authorship, origin of local fixtures and qualification evidence. |
| Observation | Local checks retain snapshot and case identities. Manual verdicts can include a user-supplied submission link. Later imports add the provider submission ID and observed verdict. |

### Sources and accounts

| Source | What to curate | Stable key and runner | Account workflow |
| --- | --- | --- | --- |
| [LeetCode](https://leetcode.com/problemset/) | Public interview problems with focused method signatures. Select the problem manually and keep its canonical slug URL alongside its ID. | Public problem number. C++ `Solution` method with a small typed local driver. | Open the judge in the user's browser. Submit there and record the verdict in Temper. |
| [Codeforces](https://codeforces.com/problemset) | Finished contest problems with useful transfer exercises. Preserve the provider's rating when present. | Contest ID and problem index. Standard input/output. | Same manual flow at launch. Later, evaluate public-handle history via [`user.status`](https://codeforces.com/apiHelp/methods#user.status) and optional metadata via [`problemset.problems`](https://codeforces.com/apiHelp/methods#problemset.problems). |
| [AtCoder](https://atcoder.jp/contests/) | Educational DP and selected Beginner Contest tasks. | Contest and task IDs. Standard input/output. | Official task and submissions in the browser. Track outcomes locally. |
| [CSES](https://cses.fi/problemset/) | Topic-organized problems that pair naturally with a problem on another judge. | Numeric task ID. Standard input/output. | Official task and submission in the browser. Track outcomes locally. |
| Temper | Installed systems projects, beginning with Git loose objects, Redis and Bytepipe. | Pack ID, version, profile, digest and stage. Existing project runner. | Local Git submission through Temper. |

An account is useful when submitting to a judge. Browsing, planning, local tests, explanations and project stages work offline after installation. Credentials stay with the user's browser. Publish official links and independently authored notes, examples, diagrams, tests and reference code. Reproducing a third-party statement, editorial or test set requires a recorded basis for redistribution. Otherwise keep that material on the source site. A broken link or unavailable judge keeps the learner's historical attempt intact.

### First catalogue edition

The first playable slice is **Vacation** with C++20. Grow to these ten cards. The teaching objective in this table belongs in catalogue browsing and in curator metadata. Today conceals topic tags on a fresh assignment.

| Source task | Teaching objective and a useful contrast |
| --- | --- |
| [AtCoder DP C · Vacation](https://atcoder.jp/contests/dp/tasks/dp_c?lang=en) | Build the next DP row from yesterday's row. Trace days where today's greedy choice loses. |
| [AtCoder DP D · Knapsack 1](https://atcoder.jp/contests/dp/tasks/dp_d?lang=en) | Descending-capacity updates preserve single use. Include a 64-bit value total. |
| [LeetCode 3041 · Maximize Consecutive Elements](https://leetcode.com/problems/maximize-consecutive-elements-in-an-array-after-modification/) | Reason about two writes involving the same input. A singleton exposes accidental reuse. |
| [LeetCode 560 · Subarray Sum Equals K](https://leetcode.com/problems/subarray-sum-equals-k/) | Count prefix frequencies for signed values. All zeroes expose insert-before-query. |
| [CSES 1660 · Subarray Sums I](https://cses.fi/problemset/task/1660) | Strict positivity makes a sliding window work. Pair with LeetCode 560 to test that assumption. |
| [CSES 1141 · Playlist](https://cses.fi/problemset/task/1141) | A repeat outside the current window must leave its start in place. |
| [CSES 1674 · Subordinates](https://cses.fi/problemset/task/1674) | Aggregate a tree bottom-up even when employee IDs are out of traversal order. |
| [CSES 1130 · Tree Matching](https://cses.fi/problemset/task/1130) | Derive the free-root and best-subtree states. A star exposes shared-edge endpoints. |
| [Codeforces 279B · Books](https://codeforces.com/problemset/problem/279/B) | Maximize the length of a feasible window. Include the exact time-budget boundary. |
| [Codeforces 580C · Kefa and Park](https://codeforces.com/problemset/problem/580/C) | Carry state down each root-to-leaf path. An unmarked vertex resets a consecutive run. |

For each card, test the starter, the reference and at least one intentionally faulty solution through the actual adapter. Cross-check small generated inputs with an independent oracle and retain the input/seed and digest. A qualified stdin sample cannot qualify a LeetCode method driver. Status on an unqualified language profile must say so. Add further languages per profile, after executing their checks.

## Alternatives and later work

A live feed would increase coverage but would couple the offline practice loop to provider uptime and mix raw tasks with reviewed teaching. Use reviewed, digest-bound content first. Treat optional Codeforces import as evidence enrichment. Preview, deduplicate and reconcile by submission ID, handle rejudgments and leave imported assistance unknown. For other judges, add an integration only after documenting a supported access path and its maintenance cost. There is no need to create accounts or add a deployment dependency to build the catalogue.

## Delivery and decision log

Start with [#4](https://github.com/tknawara/temper/issues/4) and [#5](https://github.com/tknawara/temper/issues/5). Qualify the remaining cards in [#6](https://github.com/tknawara/temper/issues/6) and [#7](https://github.com/tknawara/temper/issues/7). Optional Codeforces history import is [#13](https://github.com/tknawara/temper/issues/13). See [Daily plans, weekend projects and practice history](2026-11-28-daily-plans-and-progress.md) for how attempts affect planning. RFC review is **S**. The implementation sizes are recorded on each issue.

2026-11-28 — Proposed for maintainer review. The first edition uses hand-curated cards and manual verdict recording. Automated imports can be scheduled separately.
