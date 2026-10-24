# s04 · Serve clients and increment atomically

This is a cumulative educational RESP2 subset, not a production Redis server. No persistence, replication, pub/sub, authentication, TLS or RESP3 is implemented. Readiness, limits and exact errors are pack-specific. Redis is not needed to run the lessons or learner checks.

<a id="objective"></a>
## Objective

Keep active clients responsive despite idle peers and make signed-64-bit increments indivisible.

<a id="prerequisites"></a>
## Prerequisite recap

Stage 3 gave all connections one map. Serving only one connection at a time now becomes a problem: a client can pause forever halfway through a frame. Concurrent access also means a read followed by a write is not automatically one operation.

## One visitor must not occupy the whole desk

A client can connect and then say nothing. With a single handler running inside the accept loop, that client prevents the server from even reading another visitor's request. The network has not failed; the program is waiting in the wrong place. Concurrency means allowing multiple conversations to make progress during overlapping periods. Parallelism means actually executing work at the same instant. We need the first property even on a single-core machine.

A worker thread per connection is a straightforward teaching design. A thread is an independently scheduled execution path in the same process. The accept loop hands a socket to a worker and goes back for the next client. Each worker keeps its own parser. All workers share the same store. This is not a production resource-management design: an unlimited number of connections would create an unlimited number of workers. You do not need to add pools or a new architecture to solve this stage.

## The lost increment, played slowly

INCR is not merely a GET followed by a SET sent by the client. It is one server-side operation. Atomic means other operations see it as an indivisible state transition: they cannot observe or interrupt a half-finished update.

```text
Broken schedule, starting at 41:
A reads 41
B reads 41
A calculates 42, writes 42
B calculates 42, writes 42
Two successful increments; final value is only 42.
```

Both arithmetic calculations were correct. The mistake was allowing a second operation between lookup and replacement. A mutex, short for mutual exclusion, allows only one worker at a time into a critical section: the code that examines and changes shared state. Locking only the final assignment does not repair the schedule; both workers can still read the same old value first. Protect lookup, syntax/range validation, checked addition, and replacement together.

Do not extend that critical section over network reads or writes. A partial-frame client could otherwise hold the map hostage while waiting for a byte, and a client that stops reading could do the same during a reply. Parse first without the state lock; acquire it to execute the complete command; prepare an owned reply; release it; send the reply. An owned reply is data that remains valid after the map becomes accessible to other workers. Avoid returning a borrowed view of a value that another worker could replace while you send it.

## Integers have a spelling and a range

Stored values remain bytes. INCR interprets those bytes as a signed 64-bit decimal integer, a number between -9223372036854775808 and 9223372036854775807. Canonical means one permitted spelling per value: 1, not +1 or 01; zero is 0, not -0. Check syntax before conversion. General language converters often accept more than the protocol permits.

Python integers can grow beyond this range, so successful int conversion is not sufficient. Rust's i64 parser checks range but addition still needs checked_add rather than wrapping or relying on build-mode overflow behavior. Calculate the prospective result before replacing anything. If syntax, range, or increment overflow fails, the old bytes remain exactly as they were. A missing key acts like zero and becomes the canonical byte string 1, not a special numeric value in your otherwise byte-valued map.

## Try an idle visitor and predict the survivor

With a disposable server running, open Python in a second terminal. This experiment uses only the already-known PING frame so arithmetic cannot distract from scheduling.

```python
import socket
port = int(input("Server's actual port: "))
with socket.create_connection(("127.0.0.1", port), timeout=2) as idle:
    idle.sendall(b"*1\r\n$4\r\nPI")  # deliberately unfinished
    with socket.create_connection(("127.0.0.1", port), timeout=2) as active:
        active.sendall(b"*1\r\n$4\r\nPING\r\n")
        with active.makefile("rb") as reader:
            print(reader.readline(128))
```

The active client should receive +PONG while the idle connection remains open. A timeout points toward serial acceptance or a lock held during input. Closing both sockets at the end prevents the unfinished client from being left behind. Next use the previous chapter's byte-frame helper to SET a counter to 41 and issue INCR from two clients. Predict results 42 and 43, but do not predict which client gets which. Different connections have no global reply-arrival order. The atomic state transitions, not the timing of network delivery, establish correctness.

Finally store 9223372036854775807 and try INCR followed by GET. The error must leave that value unchanged. This is more informative than just checking that an error was printed: it checks the boundary between validation and mutation. Python's interpreter lock is not a substitute for your state lock; the multi-step operation is what must be protected.

<a id="concepts"></a>
## New concepts

Concurrency lets another client make progress while one is waiting on I/O. A worker per connection is one simple design; an event loop is another. Atomicity means a whole operation appears to occur at one point: lookup, integer validation, checked addition and replacement belong in the same critical section. Hold a shared-state lock for state operations, never while waiting for network input or flushing a reply. Integer parsing must validate syntax as well as range; many language conversion routines accept spellings this subset forbids.

<a id="example"></a>
## Worked example

```text
Initial store: counter = bytes "41"
Client A sends INCR counter; client B sends INCR counter.
A acquires state lock: read 41 → checked sum 42 → store "42".
A releases lock; reply :42\r\n.
B acquires state lock: read 42 → checked sum 43 → store "43".
B releases lock; reply :43\r\n.
Final GET counter: $2\r\n43\r\n
If B wins the lock first, B gets 42 and A gets 43.
```

The two clients must receive the set of results {42, 43}, never {42, 42}. Replies on separate connections can arrive in either order. An unrelated idle client holding half a frame must not own the state lock.

<a id="diagram"></a>
## State and byte flow

![Idle client C waits without owning state. A increments 41 to 42 while holding the state lock, then releases it. B increments 42 to 43 under the same lock. Socket replies happen outside the critical section.](../../diagrams/s04.svg)

Idle client C waits without owning state. A increments 41 to 42 while holding the state lock, then releases it. B increments 42 to 43 under the same lock. Socket replies happen outside the critical section.

<a id="contract"></a>
## Normative stage contract

Run the provided executable argv followed by --port PORT, where PORT is decimal 0..65535. Bind only 127.0.0.1; 0 requests an OS-assigned port. After listening, flush exactly LISTENING 127.0.0.1:<actual-port>\n to stdout. No other successful stdout output is allowed; replies go to the client socket. Keep serving until terminated. Invalid CLI arguments exit 2 with nonempty stderr and no readiness line. Paths to the executable and its parents need not be UTF-8; in Rust skip argv[0] using args_os before decoding options.

One idle or partial-frame client cannot block other clients. Add INCR key with exactly two array elements. A missing key behaves as integer 0; a successful increment stores canonical decimal bytes and returns a signed RESP integer. Existing integer syntax is 0 or -?[1-9][0-9]*, within -9223372036854775808..9223372036854775807. Invalid syntax, out-of-range values or increment overflow return exactly -ERR value is not an integer or out of range\r\n and leave state unchanged. INCR is atomic across clients. Keep all previous stage behavior and do not hold the shared-state lock while waiting on sockets.

<a id="protocol"></a>
## Protocol and subset boundaries

Requests are RESP2 arrays of non-null bulk strings. From s02, array count is 1..16 and every bulk length is 0..65536 inclusive. Length fields use canonical unsigned decimal: 0 or a nonzero first digit followed by digits. CRLF means bytes 0d 0a; lengths count bytes, not characters. No inline commands, negative/null lengths, nested arrays or other request types are supported. Commands and options are ASCII case-insensitive; keys and payloads remain opaque bytes. One complete valid frame produces exactly one reply. TCP reads do not define frame boundaries. EOF mid-frame closes that client without a reply. Invalid framing or limits sends -ERR protocol error\r\n then closes that client, not the server. An unknown command sends -ERR unknown command\r\n; wrong arity or options sends -ERR wrong number of arguments\r\n. These command errors leave the connection usable. These limits, exact error spellings and readiness handshake are this pack's contract, not claims about all Redis versions.

<a id="edge-cases"></a>
## Edge cases

Reject +1, 01, -0, whitespace and empty values even if a general-purpose numeric parser accepts them. Incrementing -9223372036854775808 succeeds; incrementing 9223372036854775807 fails without mutation. Missing keys become the bytes 31 (ASCII 1). A slow reader must not hold a state lock during reply transmission.

<a id="practice"></a>
## Try it locally

Run your Python entry point as python3 main.py --port 0, or your Rust tinyredis executable with --port 0. Read its flushed readiness line to discover the port; do not reserve a port in a separate process. Use the stage checker to send the exact byte examples and inspect structured diagnostics. When exploring manually, use a binary-capable socket client and encode commands as RESP arrays; a line-oriented terminal or modern Redis client may send unsupported inline commands or handshake commands. Compare raw reply bytes, not stripped text. Stop the server after the experiment.

<a id="mistake"></a>
## Common misconception

“Locking only the assignment prevents lost updates.” Two clients can both read 41 before either writes 42. Protect the complete read–validate–increment–write transition.

<a id="self-check"></a>
## Check your understanding

Why is a lock around only map insertion insufficient? What must remain stored after attempting to increment the maximum signed-64-bit value?

## Help without losing your work

From your Temper exercise workspace, request the first hint or select a higher level explicitly. --stage selects this chapter. The default is always level 1; --level 2 or --level 3 includes hints up to that level, rather than advancing automatically.

```sh
temper hint --stage s04
temper hint --stage s04 --level 2
temper hint --stage s04 --level 3
```

When you need the complete solution, choose your implementation language:

```sh
temper solution show --stage s04 --profile python
temper solution show --stage s04 --profile rust
```

Revealing a solution records assistance but does not overwrite your files. Full source and its walkthrough are deliberately available through that command, not hidden in this page. Compare one responsibility at a time, close the reference, then implement the idea in your own code. Needing help is not a reason to abandon the experiment.

<a id="hints"></a>
## Progressive hints

### Hint 1

Move socket waiting into independent workers, then protect the entire state transition. A lock around only insertion still lets two workers read the same old counter.

### Hint 2

Compute before committing. Python fragment after canonical syntax validation:
```python
updated = None
if len(raw) <= 20:
    number = int(raw)
    if -(1 << 63) <= number < (1 << 63) - 1:
        updated = str(number + 1).encode("ascii")
```
No signed-64 decimal needs more than 20 bytes, including a minus sign. Bound the length before `int()` so an enormous digit string is rejected normally rather than triggering Python's integer-conversion limit. `None` means return the integer error without changing the stored bytes.
Rust fragment after canonical syntax and i64 conversion:
```rust
let updated = number.checked_add(1); // number: i64
```
Python needs explicit bounds because its integers are not limited to 64 bits. Rust returns `None` on increment overflow. In either language only store the new bytes after all checks succeed.

### Hint 3

Use one shared lock for lookup, integer validation, checked increment, and replacement. Keep input reads before acquiring it and socket writes after releasing it. Prepare reply data that outlives the lock guard. Try an idle partial-frame connection alongside PING, then two INCR clients starting at 41: replies must be 42 and 43 in either client assignment.
