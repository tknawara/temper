# Sources and scope

The lesson prose, worked traces, hints and hand-authored SVGs are original teaching material. They explain a deliberately limited Redis-style exercise, not a redistribution of Redis documentation or an implementation claiming full compatibility. No external reading is required to understand or run a lesson. These primary references deepen the concepts and identify the upstream command semantics that motivated the subset:

- [Redis serialization protocol specification](https://redis.io/docs/latest/develop/reference/protocol-spec/): RESP2 arrays, length-prefixed binary bulk strings, simple strings, errors, integers, null bulk replies, stream framing and pipelining (s01–s05).
- [PING](https://redis.io/docs/latest/commands/ping/): liveness reply (s01). This pack requires only the argument-free command, not upstream PING's optional message.
- [ECHO](https://redis.io/docs/latest/commands/echo/): return a supplied binary string (s02).
- [SET](https://redis.io/docs/latest/commands/set/): replacement and millisecond expiry through PX (s03, s05). Only plain SET and, at s05, SET with PX are supported here.
- [GET](https://redis.io/docs/latest/commands/get/): bulk value or absence (s03).
- [DEL](https://redis.io/docs/latest/commands/del/): count removed keys (s03).
- [EXISTS](https://redis.io/docs/latest/commands/exists/): count present arguments, including repeated keys (s03).
- [INCR](https://redis.io/docs/latest/commands/incr/): signed-64-bit increment, missing-key zero and preservation of value on integer failure (s04).
- [PTTL](https://redis.io/docs/latest/commands/pttl/): remaining milliseconds, -1 for a persistent key and -2 for an absent key (s05).
- [EXPIRE](https://redis.io/docs/latest/commands/expire/): TTL lifetime and how replacing versus modifying values affects it. EXPIRE itself is not a supported command in this pack.

## Deliberate subset boundaries

The normative source for this exercise is each `stages/sNN/spec.md`, also included under the stable `contract` and `protocol` anchors in its lesson. Upstream Redis supports more commands, request forms, options, limits and configuration. In particular:

- Only arrays of non-null bulk strings are accepted as requests from s02. No inline commands, nested arrays, null request values, other request types or RESP3 negotiation are supported.
- Arrays have 1..16 elements and bulk strings have 0..65536 bytes. Length spellings are canonical unsigned decimal. These are educational resource limits, not Redis's general bulk-size limit.
- Command and option names are ASCII case-insensitive. Keys and payloads are opaque, case-sensitive bytes. Redis client libraries may send unsupported setup commands; raw subset requests are the reliable interoperability boundary.
- The exact errors `-ERR protocol error\r\n`, `-ERR unknown command\r\n`, `-ERR wrong number of arguments\r\n`, `-ERR value is not an integer or out of range\r\n` and `-ERR invalid expire time\r\n` are this pack's fixed spellings. Do not infer these complete strings from all upstream Redis versions. Framing errors close only the offending client; command errors do not.
- Stored integer syntax is `0` or `-?[1-9][0-9]*`, within signed-64-bit bounds; there is no automatic whitespace, plus-sign or leading-zero normalization. INCR cannot wrap.
- The sole expiry option is PX with canonical duration 1..86400000 inclusive. Remaining milliseconds are floored. At the deadline the entry is absent; a live key with less than one millisecond remaining reports zero. A monotonic clock and lazy expiry are the exercise's implementation contract, not a statement about Redis's internal clock or cleanup implementation.
- The executable name, `--port` CLI, loopback-only listener, port-zero readiness handshake, exact stdout discipline and invalid-CLI exit status are Temper pack interfaces, not upstream Redis startup behavior.
- Stage 1 permits closing a connection after its single valid PING reply. Persistent connections and full bounded framing become mandatory at s02. No future-stage behavior is silently required by an earlier lesson.

No persistence, replication, clustering, authentication, TLS, pub/sub or production-use guarantee is provided. An author-side real-Redis oracle compares supported successful command behavior; it does not redefine this pack's malformed-input policy or make Redis a learner runtime dependency. Independent execution receipts, not citations, establish qualification.

## Asset provenance

Diagrams are hand-authored SVG source with local system-font fallbacks, explicit labels, title/description text and CSS color-scheme palettes. There is no Typst build, bundled font, remote font, external image, script or generated-image provenance claim. HTML uses a local stylesheet following the existing Temper lesson palette and focus conventions. Both Markdown and pre-rendered HTML ship with the pack.

## Teaching approach

The substantial beginner chapters, worked byte traces and prediction/feedback exercises are original. [No Starch's Python Crash Course description](https://nostarch.com/python-crash-course-3rd-edition) informs the progression from explained fundamentals to meaningful projects; [Software Carpentry's novice lesson design](https://swcarpentry.github.io/git-novice/01-basics.html) informs motivating questions and reasoned answers. No book prose or distinctive author voice is reproduced. Code-assisted hints and private Python/Rust solution walkthroughs follow Temper's current authoring standard.

