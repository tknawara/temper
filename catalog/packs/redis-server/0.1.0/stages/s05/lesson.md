# s05 · Expire values with monotonic deadlines

This is a cumulative educational RESP2 subset, not a production Redis server. No persistence, replication, pub/sub, authentication, TLS or RESP3 is implemented. Readiness, limits and exact errors are pack-specific. Redis is not needed to run the lessons or learner checks.

<a id="objective"></a>
## Objective

Treat expiry as a state rule observed consistently by every command, with TTL-preserving increments.

<a id="prerequisites"></a>
## Prerequisite recap

Stage 4 made a state transition atomic. Now each stored entry may also carry a deadline. Time checks and state changes must agree within that transition; socket activity must still stay outside the state lock.

## Put an expiry date on the association

Sometimes the shelf should remember a value only briefly: a temporary reservation, for example. TTL means time to live. Our PX option expresses that duration in milliseconds, and PTTL asks for the remaining lifetime in milliseconds. Expiration belongs to the key/value association, not to the client that created it. Disconnecting does not cancel its timer, and keeping a connection open does not extend it.

The tempting implementation is to subtract one from every countdown once per millisecond. But threads do not wake exactly on schedule, and scanning every entry would be needless work. Instead record a deadline once: now plus the requested duration. Later, compare the current time to that deadline. No ticking variable and no background expiry thread are necessary for this exercise.

## Choose a stopwatch, not a calendar

A wall clock answers “What date and time is it?” Its reading may jump when a user or time synchronization service corrects it. If a ten-second lifetime depends on that clock, moving it backward could keep the key alive longer than ten seconds. A monotonic clock is a stopwatch-like source whose readings do not go backward because someone adjusted civil time. Its absolute number is not meaningful as a calendar date; differences between its readings are useful durations.

Python provides time.monotonic_ns(), an integer count of nanoseconds. One millisecond is 1,000,000 nanoseconds. Rust provides Instant and Duration, keeping timestamps and intervals as distinct types. Store a deadline in the same clock domain used for comparisons. Never subtract a wall-clock timestamp from a monotonic reading, and never serialize an Instant as if it were a portable date.

An entry is either persistent (no deadline) or expiring (has a deadline). For an expiring entry, now equal to the deadline already means absent. A live entry can nevertheless report PTTL zero: with half a millisecond remaining, rounding down gives zero even though the deadline has not arrived. The absent result -2 is therefore not interchangeable with zero. The persistent result -1 means “no timer,” not “expired one millisecond ago.”

## Expiration is a lookup rule

Lazy expiration means remove expired data when an operation encounters it rather than running a cleanup thread. The bytes may remain physically allocated until a lookup, but no command may report them as live after the deadline. Put the expiration rule near shared-state access, not in GET's response formatter. Otherwise GET may claim absence while EXISTS still counts the key or INCR increases a dead value.

Take one time reading for a state operation while holding the state lock. Use it consistently for the keys that operation observes, including duplicates in EXISTS. For each touched key, discard an expired association before interpreting its value. Then perform the command. An expired counter behaves like a missing counter: INCR creates persistent 1. A live counter preserves its existing deadline during INCR. SET is different: it replaces the association, so SET without PX clears the old deadline and SET with PX chooses a new one.

Validation must precede mutation. If a live value has a deadline and SET supplies PX 0, report the duration error without replacing either field. If the option is not PX, report the arity/options error instead. Do not implement this as “store first, then attach a deadline if parsing works”: failure would already have destroyed the old entry.

## Try observing a transition, not a stopwatch race

Use the frame and one_line helpers from stage 3 against a fresh learner server. These commands have one-line replies, so that limited helper is appropriate. Run them in the same Python session where those helpers are defined.

```python
import time
one_line(b"SET", b"ticket", b"7", b"PX", b"1500")
one_line(b"PTTL", b"ticket")
one_line(b"INCR", b"ticket")
one_line(b"PTTL", b"ticket")
time.sleep(1.7)
one_line(b"PTTL", b"ticket")
one_line(b"INCR", b"ticket")
one_line(b"PTTL", b"ticket")
```

Before running, predict the categories, not exact timing: if the first four operations finish within the lifetime, they show OK, a nonnegative TTL, 8, and another nonnegative TTL. A slow or paused terminal may already see expiration; that is not a broken clock. After waiting longer than the duration, expect -2; INCR then returns 1 and PTTL returns -1. The last value is persistent because the expired association was absent when INCR ran. The sleep is an exploration convenience, not a precise scheduling guarantee or a way to implement expiration.

For another prediction, SET ticket 9 with no PX while the original entry is still live. PTTL should become -1 immediately, not keep counting down. Conversely, INCR on the live entry must not grant it another 1500 milliseconds. These two mutations look similar if you focus only on value bytes; thinking of an entry as value plus optional deadline makes the difference explicit.

<a id="concepts"></a>
## New concepts

A monotonic clock measures elapsed time without jumping when the wall clock is adjusted. Store a deadline, not a countdown. An entry is live only while now is strictly less than its deadline. Lazy expiration removes expired entries on access; no background cleanup thread is necessary. Every key-observing command must use the same rule, including mutation and counting commands. PTTL reports whole milliseconds remaining, rounded down, so zero can describe a still-live key with less than one millisecond remaining.

<a id="example"></a>
## Worked example

```text
Conceptual monotonic clock, in milliseconds:
t=1000.0: SET k 7 PX 250 → +OK\r\n; deadline=1250.0
t=1100.5: PTTL k → :149\r\n (floor(149.5))
t=1101.0: INCR k → :8\r\n; deadline remains 1250.0
t=1249.6: PTTL k → :0\r\n; key is still live
t=1250.0: GET k → $-1\r\n; PTTL k → :-2\r\n
Later: SET k 9 → +OK\r\n; PTTL k → :-1\r\n
```

These are exact hypothetical clock readings for reasoning, not a promise that real socket operations finish at predetermined times. Commands are shorthand for RESP arrays. Deadline equality means absence; a live zero-millisecond TTL is different from the absent sentinel -2.

<a id="diagram"></a>
## State and byte flow

![SET at monotonic millisecond 1000 chooses deadline 1250. INCR changes only the value. At 1249.6 the key is live with a whole-millisecond TTL of zero. At exactly 1250 it becomes absent and PTTL returns minus two.](../../diagrams/s05.svg)

SET at monotonic millisecond 1000 chooses deadline 1250. INCR changes only the value. At 1249.6 the key is live with a whole-millisecond TTL of zero. At exactly 1250 it becomes absent and PTTL returns minus two.

<a id="contract"></a>
## Normative stage contract

Run the provided executable argv followed by --port PORT, where PORT is decimal 0..65535. Bind only 127.0.0.1; 0 requests an OS-assigned port. After listening, flush exactly LISTENING 127.0.0.1:<actual-port>\n to stdout. No other successful stdout output is allowed; replies go to the client socket. Keep serving until terminated. Invalid CLI arguments exit 2 with nonempty stderr and no readiness line. Paths to the executable and its parents need not be UTF-8; in Rust skip argv[0] using args_os before decoding options.

Extend SET to SET key value [PX milliseconds], with either three or five array elements. PX is ASCII case-insensitive; duration must be canonical decimal 1..86400000 inclusive. Invalid duration returns -ERR invalid expire time\r\n without changing state. Unknown options or wrong arity use -ERR wrong number of arguments\r\n. SET without PX clears any old TTL; SET with PX resets it. Add PTTL key (two elements): return :-2\r\n for absent/expired, :-1\r\n for persistent, otherwise remaining whole milliseconds rounded down, at least zero. At now >= deadline the entry is absent. GET, DEL, EXISTS and INCR must observe expiry; INCR preserves a live entry's existing TTL. Use a monotonic clock; background expiry is not required. All previous requirements remain in force.

<a id="protocol"></a>
## Protocol and subset boundaries

Requests are RESP2 arrays of non-null bulk strings. From s02, array count is 1..16 and every bulk length is 0..65536 inclusive. Length fields use canonical unsigned decimal: 0 or a nonzero first digit followed by digits. CRLF means bytes 0d 0a; lengths count bytes, not characters. No inline commands, negative/null lengths, nested arrays or other request types are supported. Commands and options are ASCII case-insensitive; keys and payloads remain opaque bytes. One complete valid frame produces exactly one reply. TCP reads do not define frame boundaries. EOF mid-frame closes that client without a reply. Invalid framing or limits sends -ERR protocol error\r\n then closes that client, not the server. An unknown command sends -ERR unknown command\r\n; wrong arity or options sends -ERR wrong number of arguments\r\n. These command errors leave the connection usable. These limits, exact error spellings and readiness handshake are this pack's contract, not claims about all Redis versions.

<a id="edge-cases"></a>
## Edge cases

PX 0, PX 01, PX -1 and PX 86400001 fail without replacing the old value or its deadline. SET with an unknown option is an arity/options error, not a duration error. INCR on an expired key starts at zero and creates a persistent value 1. DEL never counts an expired key, and duplicate EXISTS arguments never resurrect it.

<a id="practice"></a>
## Try it locally

Run your Python entry point as python3 main.py --port 0, or your Rust tinyredis executable with --port 0. Read its flushed readiness line to discover the port; do not reserve a port in a separate process. Use the stage checker to send the exact byte examples and inspect structured diagnostics. When exploring manually, use a binary-capable socket client and encode commands as RESP arrays; a line-oriented terminal or modern Redis client may send unsupported inline commands or handshake commands. Compare raw reply bytes, not stripped text. Stop the server after the experiment.

<a id="mistake"></a>
## Common misconception

“Only GET needs to check expiry.” Then EXISTS counts dead entries and INCR updates dead values. Expiry belongs in shared key lookup/state handling, not just one reply formatter.

<a id="self-check"></a>
## Check your understanding

A key has a live deadline and SET k 8 is executed without PX. What should PTTL return? How does that differ from INCR k on the original live entry?

## Help without losing your work

From your Temper exercise workspace, request the first hint or select a higher level explicitly. --stage selects this chapter. The default is always level 1; --level 2 or --level 3 includes hints up to that level, rather than advancing automatically.

```sh
temper hint --stage s05
temper hint --stage s05 --level 2
temper hint --stage s05 --level 3
```

When you need the complete solution, choose your implementation language:

```sh
temper solution show --stage s05 --profile python
temper solution show --stage s05 --profile rust
```

Revealing a solution records assistance but does not overwrite your files. Full source and its walkthrough are deliberately available through that command, not hidden in this page. Compare one responsibility at a time, close the reference, then implement the idea in your own code. Needing help is not a reason to abandon the experiment.

<a id="hints"></a>
## Progressive hints

### Hint 1

Represent each entry as value bytes plus an optional monotonic deadline. All commands that observe a key must first treat now >= deadline as absent; a physically retained map entry need not be logically live.

### Hint 2

Build deadlines from durations, not wall-clock dates. Python, after validating milliseconds:
```python
from time import monotonic_ns
now = monotonic_ns()
deadline = now + milliseconds * 1_000_000
```
Rust, after validating milliseconds as a u64:
```rust
use std::time::{Duration, Instant};
let now = Instant::now();
let deadline = now + Duration::from_millis(milliseconds);
```
Use the same clock for later comparisons. For a live Python entry, remaining whole milliseconds are (deadline - now) // 1_000_000. Rust's duration_since(now).as_millis() also rounds down; establish that the entry is live first.

### Hint 3

Validate SET's arity, option and duration before replacing either value or deadline. SET without PX chooses no deadline; SET with PX resets it. INCR carries a live entry's deadline forward, but an expired entry behaves as missing and becomes persistent 1. Capture time within the state lock and use that same observation for a command's lookups and PTTL calculation. Never make GET the only expiry-aware command.
