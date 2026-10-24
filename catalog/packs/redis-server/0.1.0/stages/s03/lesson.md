# s03 · Share binary-safe key/value state

This is a cumulative educational RESP2 subset, not a production Redis server. No persistence, replication, pub/sub, authentication, TLS or RESP3 is implemented. Readiness, limits and exact errors are pack-specific. Redis is not needed to run the lessons or learner checks.

<a id="objective"></a>
## Objective

Give independent connections a shared byte-keyed store and distinguish absence from an empty value.

<a id="prerequisites"></a>
## Prerequisite recap

Stage 2 produces a sequence of argument byte strings from each complete request. Parsing determines boundaries; dispatch now interprets the command name and argument count. Keep payload bytes out of text decoding.

## Give the desk a shelf

An echo service remembers nothing. A key/value service remembers a value under a key so a later request can retrieve it. Think of the key as a shelf label and the value as its contents. Unlike physical labels, these labels are arbitrary byte sequences: even an empty label or a label containing zero bytes is legal. The metaphor helps with lookup, not with text restrictions.

A map (Python dict or Rust HashMap) associates each distinct key with one value. SET does not append to an existing value; it replaces the association. GET asks what is there now. The server process owns this map. A connection owns its unread input buffer and its socket. Closing a connection discards that conversation's unfinished bytes, not everybody's stored data. This is shared state, not persistence: stopping the server still loses all data because we never write the map to disk.

Draw the ownership before coding: one server map outside the accept loop; one reader created inside each connection handler. If the map sits beside the reader inside the handler, a same-connection SET/GET experiment will pass and a reconnect will mysteriously forget everything. Nothing mysterious happened: the map's lifetime was simply too short.

## Nothing and something empty are different

Suppose a visitor stores an empty parcel under k. The key exists, but its value has zero bytes. A missing key has no association at all. These need different responses, otherwise a client cannot tell whether SET ever happened.

```text
Stored empty value: $0\r\n\r\n
                    length zero, followed by its terminator
Missing key:        $-1\r\n
                    null bulk reply; no payload or extra terminator
Integer count two:  :2\r\n
                    colon identifies a numeric reply
```

The negative null length is allowed in this response, not in requests. Protocol direction matters. Python's None and Rust's Option let you represent absence without stealing the empty-byte value. In Python, a truthiness test such as “if value” is wrong here because empty bytes are false; test absence explicitly. In Rust, distinguish None from Some holding an empty vector.

Now predict EXISTS k k and DEL k k after that SET. EXISTS checks each argument against the map without removing anything: both arguments see k, so the reply is :2\r\n. DEL changes the map as it goes: the first removal succeeds, the second finds nothing, so the reply is :1\r\n. Deduplicating the argument list would accidentally change EXISTS semantics. Counting the number of arguments would accidentally change DEL semantics.

## A reconnect experiment you can inspect

Start a disposable learner server. This tiny client helper builds RESP requests from bytes. The one-line reply reader is suitable for this experiment's simple-string and integer responses only; it is not a general bulk-string parser.

```python
import socket
port = int(input("Server's actual port: "))
def frame(*args):
    return (b"*" + str(len(args)).encode("ascii") + b"\r\n" +
            b"".join(b"$" + str(len(a)).encode("ascii") + b"\r\n" +
                     a + b"\r\n" for a in args))

def one_line(*args):
    with socket.create_connection(("127.0.0.1", port), timeout=2) as client:
        client.sendall(frame(*args))
        with client.makefile("rb") as reader:
            print(reader.readline(128))

one_line(b"SET", b"k", b"")
one_line(b"EXISTS", b"k", b"k")
one_line(b"DEL", b"k", b"k")
one_line(b"EXISTS", b"k")
```

Every call opens and closes a connection. Predict +OK, :2, :1, then :0, each with CRLF. If the second reply is zero, inspect ownership before inspecting RESP encoding. Try separate keys b"K" and b"k": they must remain different. Uppercase only the command name for dispatch, never the full argument array. For a binary payload experiment, use the ECHO-style exact-length receive approach from stage 2 rather than this line reader.

Implement command by command on top of the existing parser. Validate arity before indexing arguments or mutating the map; malformed SET must not half-update a value. Centralize bulk and integer reply formatting so GET and ECHO agree on byte lengths. At this stage sequential clients are sufficient. Shared state means they consult the same map, not that you already need simultaneous workers; that is the next chapter's problem.

<a id="concepts"></a>
## New concepts

A map associates a key with one value. Place the map at server scope so it survives a client disconnect. SET replaces a value; GET observes it. Absence is a state, not an empty byte string. Counting also has command-specific semantics: DEL counts successful removals, while EXISTS checks each argument independently against the unchanged map. Normalize only command names, never keys: key A and key a are distinct.

<a id="example"></a>
## Worked example

```text
A request: *3\r\n$3\r\nSET\r\n$1\r\nk\r\n$0\r\n\r\n
A reply: +OK\r\n; map = {hex 6b: empty bytes}
A disconnects. B sends GET k: $0\r\n\r\n
B sends EXISTS k k missing: :2\r\n; map unchanged
B sends DEL k k: :1\r\n; map = {}
B sends GET k: $-1\r\n
```

Commands written as words after the first request are shorthand for arrays of bulk strings, never inline wire commands. The duplicate EXISTS arguments both see k present. DEL removes k on its first occurrence, so the second occurrence cannot remove it again.

<a id="diagram"></a>
## State and byte flow

![Client A stores an empty value under byte 6b. The server map remains after A disconnects. Client B counts two present arguments with EXISTS, but DEL removes only one stored entry.](../../diagrams/s03.svg)

Client A stores an empty value under byte 6b. The server map remains after A disconnects. Client B counts two present arguments with EXISTS, but DEL removes only one stored entry.

<a id="contract"></a>
## Normative stage contract

Run the provided executable argv followed by --port PORT, where PORT is decimal 0..65535. Bind only 127.0.0.1; 0 requests an OS-assigned port. After listening, flush exactly LISTENING 127.0.0.1:<actual-port>\n to stdout. No other successful stdout output is allowed; replies go to the client socket. Keep serving until terminated. Invalid CLI arguments exit 2 with nonempty stderr and no readiness line. Paths to the executable and its parents need not be UTF-8; in Rust skip argv[0] using args_os before decoding options.

Add SET key value (exactly three array elements), GET key (two), DEL key [key...] and EXISTS key [key...] (at least two, still at most 16 overall). SET replies +OK\r\n; GET replies with a bulk value or $-1\r\n for absence. DEL returns a RESP integer counting removed keys; duplicates count once. EXISTS returns a RESP integer counting present arguments; duplicates count separately. Empty keys and values are valid; all keys and values are opaque bytes. State outlives connections. At s03 and s04, SET accepts no options. Retain s01–s02 requirements.

<a id="protocol"></a>
## Protocol and subset boundaries

Requests are RESP2 arrays of non-null bulk strings. From s02, array count is 1..16 and every bulk length is 0..65536 inclusive. Length fields use canonical unsigned decimal: 0 or a nonzero first digit followed by digits. CRLF means bytes 0d 0a; lengths count bytes, not characters. No inline commands, negative/null lengths, nested arrays or other request types are supported. Commands and options are ASCII case-insensitive; keys and payloads remain opaque bytes. One complete valid frame produces exactly one reply. TCP reads do not define frame boundaries. EOF mid-frame closes that client without a reply. Invalid framing or limits sends -ERR protocol error\r\n then closes that client, not the server. An unknown command sends -ERR unknown command\r\n; wrong arity or options sends -ERR wrong number of arguments\r\n. These command errors leave the connection usable. These limits, exact error spellings and readiness handshake are this pack's contract, not claims about all Redis versions.

<a id="edge-cases"></a>
## Edge cases

Overwriting changes the value, not the identity of the key. GET of a missing key is not an error. DEL of missing keys contributes zero. A NUL or non-UTF-8 byte in a key is just a byte; a byte-keyed map can represent it without loss.

<a id="practice"></a>
## Try it locally

Run your Python entry point as python3 main.py --port 0, or your Rust tinyredis executable with --port 0. Read its flushed readiness line to discover the port; do not reserve a port in a separate process. Use the stage checker to send the exact byte examples and inspect structured diagnostics. When exploring manually, use a binary-capable socket client and encode commands as RESP arrays; a line-oriented terminal or modern Redis client may send unsupported inline commands or handshake commands. Compare raw reply bytes, not stripped text. Stop the server after the experiment.

<a id="mistake"></a>
## Common misconception

“One map per connection is enough.” It passes a local SET/GET sequence but loses state when another client asks. The server owns the map; clients own parser state.

<a id="self-check"></a>
## Check your understanding

After SET k v, what do EXISTS k k and DEL k k return, and why are the counts different?

## Help without losing your work

From your Temper exercise workspace, request the first hint or select a higher level explicitly. --stage selects this chapter. The default is always level 1; --level 2 or --level 3 includes hints up to that level, rather than advancing automatically.

```sh
temper hint --stage s03
temper hint --stage s03 --level 2
temper hint --stage s03 --level 3
```

When you need the complete solution, choose your implementation language:

```sh
temper solution show --stage s03 --profile python
temper solution show --stage s03 --profile rust
```

Revealing a solution records assistance but does not overwrite your files. Full source and its walkthrough are deliberately available through that command, not hidden in this page. Compare one responsibility at a time, close the reference, then implement the idea in your own code. Needing help is not a reason to abandon the experiment.

<a id="hints"></a>
## Progressive hints

### Hint 1

Put one byte-keyed map outside the accept loop and pass it into connection handlers. Buffers belong to connections; stored data belongs to the server. Empty values are present values, not absence.

### Hint 2

Observe absence explicitly. Python (values are always bytes):
```python
value = store.get(key)
if value is None:
    reply = b"$-1\r\n"
```
Rust (store is a HashMap<Vec<u8>, Vec<u8>> and key is a &[u8]):
```rust
let present = store.get(key).is_some();
```
Python None and Rust None mean no association. An empty byte sequence is still present. Format the present branch as a bulk string with its byte length, even when that length is zero.

### Hint 3

Validate arity before mutation. For DEL, remove arguments sequentially and count successful removals; for EXISTS, count each argument's membership without removing or deduplicating. Debug with SET on client A, then GET on a newly connected B. If only B loses the value, inspect map lifetime before changing the parser.
