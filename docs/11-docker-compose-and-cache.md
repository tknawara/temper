# Docker, Compose and BuildKit workflow

The trainer ships as a Linux executable. Docker/Compose support its development,
integration and release workflows; the installed trainer does not need to launch
Compose just to show a lesson or run an ordinary trusted local pack.

## Repository interfaces and owned storage

`Dockerfile` implements `toolchain`, `checks`, `checks-export`, `release-build`,
`release-export`, `formal-toolchain`, `formal-checks` and `formal-export`.
The frontend and builder images are digest-pinned; Rust is 1.98.0.
`compose.yaml` exposes the optional `dev` profile's `tooling` service, reusing
`toolchain`. `.dockerignore` excludes generated state and secrets; the wrapper
also supplies a frozen source context and explicit source/lock identities.

`./dev/build` exports a release by default. Supported `--target` values are
`release-export`, `toolchain`, `checks-export`, `formal-toolchain` and
`formal-export`; check exports require `--gate`, tooling requires `--image TAG`.
`--output`, `--cache-namespace`, `--engine buildx|buildctl`, `--no-cache` and
`--no-cache-filter release-build|checks|formal-checks` select execution details.
Only tooling images can be loaded; release/check results must export files.

Every wrapper uses the existing owned Docker **default** context. Admission
calls `python3 -m ci_infra --state ... storage-check` through the configured
`TEMPER_CI_INFRA` and `TEMPER_CI_STATE`, then checks the observed daemon ID.
The configured existing NVMe Docker store is authoritative: do not hardcode
a new drive, relocate Docker, provision a worker or prune global caches.
BuildKit cache mounts and Compose's project-named `build-cache-v3` volume live
inside that Docker NVMe store. Source, small home/state/evidence files stay in
WSL; no host `target`/Cargo cache bind mount is used by tooling. A future HDD
artifact destination can be selected with `TEMPER_ARTIFACT_DIR`; no such mount
is assumed present.

Buildx explicitly uses the admitted default Docker-driver builder. Optional
`buildctl` requires an existing running container worker, with
`BUILDKIT_HOST=docker-container://NAME` and `TEMPER_BUILDKIT_CONTAINER=NAME`.
Neither route provisions infrastructure. Docker/socket access is trusted
development capability, not a learner sandbox; no socket enters learner runs.
Rootless operation is not promised without platform evidence.

Tooling containers should use the invoking UID/GID where supported, leave no
root-owned source/build exports, receive only needed mounts and avoid credentials
in image layers. Use BuildKit secret/SSH mounts when genuinely needed, never
secret build args or baked-in tokens. Normal pack tests remain local by default.

## Cache design

Use a small stable build context, arrange dependency metadata before frequently
changing source when a dependency build stage actually benefits, and use cache
mounts for Cargo registry/Git downloads and compilation artifacts. Separate
compiled target caches by relevant toolchain, target and profile. Use appropriate
sharing/locking for concurrent writers; qualify concurrent builds instead of
assuming a shared directory is safe.

Current compilation uses `CARGO_BUILD_JOBS=4`. Registry/Git and target mounts
use `sharing=locked`; target keys distinguish Rust 1.98.0, GNU checks,
musl release and formal builds. These are job/concurrency bounds, not a Docker
CPU or memory quota. `dev/common.py` caps each stored process log at **16 MiB**
while continuing to drain output, defaults to a **7200-second** deadline, and
terminates the owned process group with TERM then KILL after **3 seconds**.
Host CLI/smoke gates use 3600 seconds; offline smoke uses 1800 seconds.
Formal tools have their own deadlines (document 12). The container matrix builds
two distinct frozen source workspaces concurrently against one cache namespace,
checks their distinct artifacts, and proves that stopping one Compose project
does not stop the other. These development limits are not learner limits.

Cargo's normal freshness check can reuse stale code when a different checkout's
source timestamps are older than the cached output. `dev/cache_inputs.py` binds
workspace artifacts to source-content and compiler identities. A changed identity
cleans only workspace-member outputs before compilation, retaining dependency
artifacts. The cache marker is not a success receipt. Release, compiled checks,
and formal correspondence use this guard; unchanged inputs retain their cache.
The regression gate changes code while backdating its mtime and checks the actual
compiled program's changed output.
An absent or empty target receives Cargo's standard cache tag. An unrecognized
nonempty target, malformed tag or symlink is refused rather than adopted or
deleted; select a fresh cache namespace instead of bypassing that guard.
The default BuildKit `temper-v2` namespace separates tagged compilation caches
from earlier development caches. Compose's `build-cache-v3` volume additionally
seeds the locked exercise dependencies from its tooling image, so offline Rust
exercise builds work on first use. No old cache is implicitly adopted or pruned.
BuildKit protocol checks fetch those locked exercise dependencies inside the
active registry cache mount before offline adapter checks: an image-layer seed
alone is hidden by that mount.

Do not turn a fake placeholder `main.rs` build into a trusted release artifact.
If a dependency-planning tool is adopted, pin it and prove the real workspace is
rebuilt. Copy the final executable from a mounted Cargo target cache into an
ordinary stage path during the same build step: cache-mount contents are not
automatically part of the resulting layer/export.

Cache data is disposable acceleration. Correctness must hold with empty caches.
`--no-cache` invalidates layer reuse but does not by itself establish empty cache
mounts. The cold gate uses a fresh cache namespace on the admitted builder,
with layer reuse disabled. Do not prune the user's shared global caches.

An optional local/external cache exporter may improve reuse. Version its inputs
and account for concurrent writes; publishing a cache to a registry is not a
default release requirement. Never count a cache hit as newly executed test
evidence. Either reuse an existing valid receipt with matching inputs/tool
identity, or execute the gate in a way that cannot reuse an old test-result layer.

## Compose lifecycle

Validate configuration before use. Use an isolated project name for integration
runs, explicit profiles, health/readiness checks and unique ports/volumes. Depend
on readiness, not a fixed sleep. Capture service logs before teardown and clean
up only resources created by that run. Running two worktrees concurrently must
not stop each other's services or overwrite shared evidence.

Use the wrappers, which validate configuration and storage before execution:

```sh
./dev/compose config --quiet
./dev/compose build tooling
./dev/compose run --rm tooling ./dev/gate test
./dev/compose logs
./dev/compose down
./dev/build
./dev/gate container
```

`./dev/compose` accepts `config`, `build`, `run`, `logs`, `down` and `ps`.
It derives the project name from worktree path and invoking UID, sets UID/GID,
uses `.temper/compose/home`, and writes `.temper/compose/last-command.json`.
The service uses a project-scoped named cache volume, `init: true`, bridge
networking and no published ports. It does not create a BuildKit daemon.
Inside tooling, `./dev/gate` supports build-compatible development checks only;
its output explicitly is **not release qualification**. Run `qualify` on the
owner host so artifact-bound receipts, PTY, install and review are included.

`dev/container_checks.py` owns the matrix below, including cancellation cleanup
and network-disabled smoke. A Compose command receipt or a successful warm
build alone does not satisfy it. `.temper/qualification.json` is the aggregate
evidence boundary described in document 05, not this document.

The offline install smoke uses an explicitly executable temporary filesystem:
Docker's default tmpfs is `noexec`. The container remains nonroot, read-only,
network-disabled, capability-free and `no-new-privileges`; `nosuid` and `nodev`
remain enabled on the installation filesystem.

## Container/cache acceptance matrix

| Scenario | Required evidence |
| --- | --- |
| Empty cache | Fresh cache namespace and disabled layer reuse succeed from declared inputs; missing dependencies are surfaced clearly. |
| Unchanged warm build | Dependency compilation is reused; measured timing/cache evidence retained without inventing a speed target. |
| Source edit | Affected code rebuilds; the exported artifact and receipt match the edited candidate. |
| Lockfile/toolchain/target change | Relevant dependencies/artifacts invalidate; no stale binary crosses the boundary. |
| Concurrent worktrees | Cache locking/namespacing holds; ports, evidence and Compose teardown do not collide. |
| Cached target export | Binary exists in exported output even after cache mounts are absent. |
| Failed/cancelled gate | Nonzero status, preserved bounded logs, no successful receipt or leftover owned services. |
| Clean versus warm release | Same qualified behaviour and declared inputs; only claim bit-for-bit reproducibility after independent clean builds prove matching hashes. |
| Host installation | Exact exported ELF checked and exercised in a private home on actual Linux/WSL. |

Primary references: https://docs.docker.com/build/cache/optimize/ ,
https://docs.docker.com/build/cache/invalidation/ ,
https://docs.docker.com/reference/dockerfile/ and
https://docs.docker.com/compose/ .
