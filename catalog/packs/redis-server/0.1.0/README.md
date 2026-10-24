# Tinyredis: a five-stage Redis-style server

Build a small, binary-safe TCP server in Python or Rust. This is an educational RESP2 subset, not Redis itself and not a production server. There is no persistence, replication, pub/sub, authentication, TLS or RESP3. The only listener is IPv4 loopback. Redis installation is not required for learning or candidate checking.

Prerequisites: functions, conditions, byte arrays/slices, a terminal, and basic maps. Later stages introduce connection workers, locks, checked arithmetic and monotonic deadlines from first principles. Python uses only its standard library; Rust uses only std and an offline Cargo project. Start from a copy of `starters/python` or `starters/rust`, not a reference solution.

## Learning path

1. **s01 — Listen and speak RESP:** distinguish process readiness output from socket replies; accept repeated clients. Read `pages/s01.html` or `stages/s01/lesson.md`.
2. **s02 — Parse a continuous byte stream:** parse bounded arrays of binary bulk strings, fragmentation and pipelining; add ECHO. Read `pages/s02.html`.
3. **s03 — Share binary-safe key/value state:** SET, GET, DEL and EXISTS share one server-owned map. Read `pages/s03.html`.
4. **s04 — Serve clients and increment atomically:** an idle client cannot monopolize service; INCR is checked signed-64-bit arithmetic and one atomic state transition. Read `pages/s04.html`.
5. **s05 — Expire values with monotonic deadlines:** SET PX and PTTL use one consistent expiry rule; INCR preserves a live TTL. Read `pages/s05.html`.

Every stage retains earlier behavior. Each has a Markdown lesson, an HTML page, a labelled SVG with an accessible prose equivalent, an exact worked example, a normative `spec.md`, three progressive hints and a separately revealed solution walkthrough. Each walkthrough has distinct Python and Rust sections. Earlier solution snapshots intentionally do not implement future functionality.

## Runtime and workflow

Run `python3 main.py --port 0` or the compiled `tinyredis --port 0`. The server binds `127.0.0.1` and flushes `LISTENING 127.0.0.1:<actual-port>\n` after listening. Read this line to discover the port; replies go to sockets, never stdout. Invalid CLI arguments exit 2 with nonempty stderr and no readiness line. Stop the server when finished.

Use Temper's stage check on your learner copy, inspect structured diagnostics and consult the linked page anchor before revealing hints. `temper solution show --stage s01 --profile python` (or `--profile rust`) reveals the private reference material and records assistance; it does not replace your work. The manifest is the authoritative installation and profile interface. The exact runtime, request limits and error spelling are specified in each stage contract, not inferred from upstream Redis or a Redis client library's default handshake.

## Offline publication and author checks

Only `pages/*.html`, `pages/*.css` and `diagrams/*.svg` belong in static publication. Pages link only within those trees. They contain no scripts, hidden full solutions, external assets or links into solution trees. Markdown sources, private walkthroughs, implementations and test internals remain outside publication. CSS and hand-authored SVGs support light/dark preference, narrow viewports, keyboard focus and prose diagram descriptions; no font downloads or diagram compiler are needed.

Authors can run `python3 tools/check_lessons.py` from this pack directory to check actual local references, anchors, publication boundaries, worked-example source parity and diagram structure. This does not establish visual quality: inspect every stage in narrow and desktop layouts, both color schemes and keyboard navigation. The harness checks and independent Redis oracle are separate author tools; Redis is not a learner dependency. Qualification must exercise both profiles and all source-bound stage/mutation matrices, with fresh receipts outside the pack. Source files alone are not evidence of qualification. See `SOURCES.md` for primary-source attribution and the deliberate differences from Redis.
