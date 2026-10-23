# Harness evolution: contract first, small algebra later

Decision: ship the external tester protocol with a mandatory structured diagnostic
SDK first. Keep a future declarative backend behind the same request/result
contract. Do not build a general-purpose test language before real exercises
establish the useful vocabulary.

## What a finite declarative backend could cover

Use immutable, content-addressed fixtures copied into a fresh per-case workspace.
Keep fixture originals outside learner write access. Describe a finite sequence
of typed operations, with finite tables for case expansion:

- `mkdir`, `write_fixture`, `remove` within the case workspace;
- `run_candidate` with an argument array, named input bytes and a deadline;
- `read_file`, `list_dir` and bounded captured stdout/stderr;
- `expect_exit`, `expect_bytes`, `expect_tree`, `expect_json`;
- explicit named observations for subsequent assertions.

There is no arbitrary shell, host executable, inline Python, `eval`, recursion,
unbounded loop or general extension loader in this restricted backend. Keep
fixture setup separate from observations and assertions, and never normalize
significant bytes implicitly. Built-in assertion types construct evidence and
spans automatically; authors still supply stage-specific explanation and help.

This sketch is illustrative, not an accepted pack schema:

```yaml
case: binary-cat
setup:
  - write_fixture: {path: sample.bin, fixture: binary-payload}
steps:
  - run_candidate: {args: [cat, sample.bin], capture: read, timeout_ms: 1000}
assertions:
  - expect_bytes:
      actual: read.stdout
      fixture: binary-payload
      code: temper::bytes::changed-output
      help: Preserve every byte, including NUL and the final byte.
      lesson: {stage_id: s02, anchor: contract}
```

## Where it becomes restrictive

An immutable fixture can represent a corrupt Git object. It is less convenient
for generating many correlated valid/corrupt objects, checking hash properties,
or shrinking property-test failures. A Redis exercise needs process lifetime,
socket readiness, fragmented writes, several connections, deadlines and often
controlled scheduling. A database exercise may need crash/restart and recovery
checks. Adding a custom opcode for each concept can grow a second programming
language that is harder to author than a small tester.

Keep a visibly different trusted external backend for these cases. Never silently
fall back from restricted data to executable hooks. Both backends emit identical
result envelopes and pass the same diagnostic conformance tests. A versioned
capability list is future policy input, not evidence that a pack is safe.

## Do not aim for Turing completeness

A deliberately finite plan is easier to inspect, budget and replay. With no
recursion/unbounded iteration, bounded case expansion and a deadline for every
external operation, the interpreter's control plan can be shown to finish under
the assumption that primitives and cancellation terminate. This is not a proof
of operating-system isolation, test adequacy or real-world wall-clock termination.
Turing completeness would remove a useful restriction without improving lesson
quality. If an exercise needs more computation, its explicit external backend
already provides it.

## Safety is separate from pretty failures

Schema validation guarantees shape, not safety or truth. Eliminating pack-authored
tester code reduces one execution surface, but candidate programs, build scripts
and dependencies still execute. Path checks and a temporary working directory
are not a sandbox. The current authoring tool runs trusted local packs with the
user's normal process privileges; it must not be described as safe for untrusted
downloads.

A future sandbox must cover build, tester and learner execution: restrict mounts,
network, credentials, processes, memory, CPU, time and output. Preserve only the
declared files in/out. Do not treat BuildKit's release pipeline as this runtime
sandbox. Linux/WSL support and the actual threat model need explicit validation.

## Future `temper admit`

Admission is a natural wrapper around lint and qualification: freeze a pack
snapshot, validate assets and capabilities, run every reference/mutant, review
diagnostic output and bind the receipt to the exact content digest and tool
version. Only then atomically register that digest in the catalogue. A later edit
is a new unqualified digest. Admission means conformance to a named policy, not
certification that arbitrary executable code is harmless. This command is deferred.

For now, `tools/catalog_tool.py lint` and `verify` execute the authoring gates;
catalogue registration is a simple filesystem manifest entry. The next product
increment should be the daily start → read → test → local submit loop.

## Related primary sources

- LLVM separates discovery/execution in lit from assertion behaviour such as
  FileCheck: https://llvm.org/docs/CommandGuide/lit.html and
  https://llvm.org/docs/CommandGuide/FileCheck.html . This supports separating
  runner, tester and renderer responsibilities; it does not make shell tests safe.
- Bats explicitly permits ordinary shell commands in tests:
  https://github.com/bats-core/bats-core . A declarative-looking wrapper is not
  itself a restricted execution model.
- CUE demonstrates useful declarative validation without being a general-purpose
  programming language: https://cuelang.org/docs/introduction/ . Temper need not
  adopt CUE or invent an equivalent language to obtain structured results.
