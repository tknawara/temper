# s02 · Parse a continuous byte stream

This is a cumulative educational RESP2 subset, not a production Redis server. No persistence, replication, pub/sub, authentication, TLS or RESP3 is implemented. Readiness, limits and exact errors are pack-specific. Redis is not needed to run the lessons or learner checks.

<a id="objective"></a>
## Objective

Parse bounded RESP frames across arbitrary TCP fragments and answer pipelined requests in order.

<a id="prerequisites"></a>
## Prerequisite recap

Stage 1 separated the listener from each connected socket and encoded a simple-string reply. Now keep a connection open for many requests. TCP preserves byte order but has no message boundaries.

## TCP is a ribbon, not a stack of envelopes

The first chapter's desk could answer one simple greeting. Now a client wants several replies without reconnecting. It may send the next request before receiving the previous reply; this is called pipelining. It saves waiting between requests, but does not change the order of bytes or commands. Your parser, the part that recognizes structured messages, must recover the same frames regardless of how the operating system divides reads.

Suppose a client writes two requests at once. One server read might contain both, only the first few bytes, or the first request plus half the second. Conversely, three client writes may arrive in one read. TCP preserves order, not write boundaries. Do not add sleeps to make a parser work: a different machine can change the grouping again.

## Walk a cursor through the stream

A cursor is simply “the next byte to consume.” For an array, first read its count. For each element, read the dollar marker and length header, consume exactly that many payload bytes, and then require two terminator bytes. Header parsing and payload parsing are different jobs. A header ends at CRLF; a payload ends at its declared byte count, even when its contents include CRLF.

Here is the binary ECHO example below, expanded into positions. Offsets are decimal, byte values are hexadecimal. The argument contains a zero byte, ff (not valid by itself as UTF-8 text), and CRLF.

```text
00..03: 2a 32 0d 0a             array of two
04..07: 24 34 0d 0a             four-byte command
08..13: 45 43 48 4f 0d 0a       E C H O, then terminator
14..17: 24 34 0d 0a             four-byte argument
18..21: 00 ff 0d 0a             argument itself
22..23: 0d 0a                   argument terminator
24..37: 2a 31 0d 0a 24 34 0d 0a 50 49 4e 47 0d 0a
                                next complete PING frame
```

Read A in the worked example stops after offset 9. The parser still needs H and O, not a new header. Read B ends after offset 19. Read C begins with the last two payload bytes; treating those as the terminator would shift every subsequent boundary. Once offset 23 is consumed, emit the ECHO reply and start the next frame at offset 24. No additional socket read is needed if those bytes are already buffered.

There are three outcomes, not two: complete, incomplete, and invalid. Incomplete means wait for bytes; it is not yet evidence of a protocol error. EOF means the peer has ended its sending stream: an unfinished frame then closes without a reply. Invalid means an observed byte or length already violates the contract. Send the exact protocol error and close that connection because guessing where the next frame starts would be unsafe. A fully parsed unknown command is different: you know its boundary, so send its command error and continue.

## Try two requests, then disturb the delivery

Use a fresh instance of your learner server and the port input from stage 1. This client sends two frames together and collects the entire expected reply rather than assuming one recv returns it all.

```python
import socket
port = int(input("Server's actual port: "))
parts = [b"*2\r\n$4\r\nEC", b"HO\r\n$4\r\n\x00\xff",
         b"\r\n\r\n*1\r\n$4\r\nPING\r\n"]
with socket.create_connection(("127.0.0.1", port), timeout=2) as client:
    client.sendall(b"".join(parts))
    reply = bytearray()
    while len(reply) < 17:
        part = client.recv(17 - len(reply))
        if not part:
            break
        reply.extend(part)
    print(bytes(reply))
```

Predict the result: ten bytes for the bulk ECHO reply, then seven for PONG. Now replace the one sendall with a loop calling sendall for each part. The result must be unchanged. This experiment deliberately changes writes, but cannot force particular read boundaries; use the trace to reason about every split, not just those observed once. A UTF-8 decoder is unnecessary here and will reject ff. Keep the payload as bytes all the way through.

For implementation, keep one reader for the whole connection, not one per command. Validate canonical decimal fields and their limits before reserving payload storage. In particular, a header cannot grow without bound while you wait for its CRLF. Length zero is valid for a bulk string, but not for the array count. After parsing, check command arity separately. This separation makes debugging much friendlier: wrong bytes mean framing trouble; a correct frame with the wrong number of arguments means dispatch trouble.

<a id="concepts"></a>
## New concepts

A parser needs a cursor: first consume a CRLF-terminated count, then each bulk length, exactly that many payload bytes and its terminator. A payload may itself contain CRLF, so searching for a newline cannot find its end. Retain unconsumed bytes when one read contains multiple frames. Incomplete input is not malformed input: wait for more bytes unless EOF occurs. Bound lengths before allocating or reading payloads. Distinguish parser failure (the stream can no longer be trusted) from a valid frame containing an unsupported command.

<a id="example"></a>
## Worked example

```text
Read A: *2\r\n$4\r\nEC
Read B: HO\r\n$4\r\n\x00\xff
Read C: \r\n\r\n*1\r\n$4\r\nPING\r\n
After A: ECHO payload has 2 of 4 bytes; no reply.
After B: ECHO complete; its argument has 2 of 4 bytes.
After C: argument = hex 00 ff 0d 0a; next CRLF terminates it.
Reply 1: $4\r\n\x00\xff\r\n\r\n
Reply 2: +PONG\r\n
```

The first CRLF in read C completes the four-byte binary payload; the second terminates that bulk string. The PING frame is already buffered and must not be dropped. Reply 1 is ten bytes: four header bytes, four payload bytes and two terminator bytes.

<a id="diagram"></a>
## State and byte flow

![Three reads contribute to one ECHO frame. Read A stops inside ECHO; B stops inside its binary argument; C completes the argument and contains a complete PING. The parser emits a bulk reply before PONG.](../../diagrams/s02.svg)

Three reads contribute to one ECHO frame. Read A stops inside ECHO; B stops inside its binary argument; C completes the argument and contains a complete PING. The parser emits a bulk reply before PONG.

<a id="contract"></a>
## Normative stage contract

Run the provided executable argv followed by --port PORT, where PORT is decimal 0..65535. Bind only 127.0.0.1; 0 requests an OS-assigned port. After listening, flush exactly LISTENING 127.0.0.1:<actual-port>\n to stdout. No other successful stdout output is allowed; replies go to the client socket. Keep serving until terminated. Invalid CLI arguments exit 2 with nonempty stderr and no readiness line. Paths to the executable and its parents need not be UTF-8; in Rust skip argv[0] using args_os before decoding options.

Apply the full protocol contract below and keep valid connections open. PING takes exactly one array element and returns +PONG\r\n. ECHO takes exactly two elements and returns its argument as a bulk string: $<byte-length>\r\n<payload>\r\n. Empty, NUL-containing, CRLF-containing and non-UTF-8 payloads are valid. Consume arbitrary fragmentation and multiple pipelined frames; preserve reply order. All s01 behavior remains required.

<a id="protocol"></a>
## Protocol and subset boundaries

Requests are RESP2 arrays of non-null bulk strings. From s02, array count is 1..16 and every bulk length is 0..65536 inclusive. Length fields use canonical unsigned decimal: 0 or a nonzero first digit followed by digits. CRLF means bytes 0d 0a; lengths count bytes, not characters. No inline commands, negative/null lengths, nested arrays or other request types are supported. Commands and options are ASCII case-insensitive; keys and payloads remain opaque bytes. One complete valid frame produces exactly one reply. TCP reads do not define frame boundaries. EOF mid-frame closes that client without a reply. Invalid framing or limits sends -ERR protocol error\r\n then closes that client, not the server. An unknown command sends -ERR unknown command\r\n; wrong arity or options sends -ERR wrong number of arguments\r\n. These command errors leave the connection usable. These limits, exact error spellings and readiness handshake are this pack's contract, not claims about all Redis versions.

<a id="edge-cases"></a>
## Edge cases

An empty ECHO argument returns $0\r\n\r\n, not $-1\r\n. *0, *17, $65537 and $01 length fields are protocol errors. A declared payload cut short by EOF causes a close without reply. A valid unknown command permits a following PING on the same connection.

<a id="practice"></a>
## Try it locally

Run your Python entry point as python3 main.py --port 0, or your Rust tinyredis executable with --port 0. Read its flushed readiness line to discover the port; do not reserve a port in a separate process. Use the stage checker to send the exact byte examples and inspect structured diagnostics. When exploring manually, use a binary-capable socket client and encode commands as RESP arrays; a line-oriented terminal or modern Redis client may send unsupported inline commands or handshake commands. Compare raw reply bytes, not stripped text. Stop the server after the experiment.

<a id="mistake"></a>
## Common misconception

“One recv equals one request.” A read can end halfway through a header or contain several complete requests. Neither read size nor packet size is part of RESP.

<a id="self-check"></a>
## Check your understanding

If a payload length is 4 and its first two bytes are CRLF, how many more payload bytes must be consumed before checking the terminator?

## Help without losing your work

From your Temper exercise workspace, request the first hint or select a higher level explicitly. --stage selects this chapter. The default is always level 1; --level 2 or --level 3 includes hints up to that level, rather than advancing automatically.

```sh
temper hint --stage s02
temper hint --stage s02 --level 2
temper hint --stage s02 --level 3
```

When you need the complete solution, choose your implementation language:

```sh
temper solution show --stage s02 --profile python
temper solution show --stage s02 --profile rust
```

Revealing a solution records assistance but does not overwrite your files. Full source and its walkthrough are deliberately available through that command, not hidden in this page. Compare one responsibility at a time, close the reference, then implement the idea in your own code. Needing help is not a reason to abandon the experiment.

<a id="hints"></a>
## Progressive hints

### Hint 1

Track a position in the stream, not the number of recv calls. Headers end at CRLF; payloads end after a validated byte count. Retain all bytes beyond the current frame for the next request.

### Hint 2

After validating a bulk length n, read exactly n bytes. Python fragment, where reader is your connection's Reader:
```python
payload = reader.exact(n)
terminator = reader.exact(2)
```
Rust fragment, where reader is the persistent buffered reader:
```rust
use std::io::Read;
let mut payload = vec![0u8; n];
reader.read_exact(&mut payload)?;
let mut terminator = [0u8; 2];
reader.read_exact(&mut terminator)?;
```
Reader.exact is a helper you implement, not a socket method: refill until enough bytes exist, preserve the suffix, and signal EOF if necessary. In both languages require the terminator to equal CRLF. The Rust fragment assumes an io::Result context; map I/O failures into your parser's disconnected outcome.

### Hint 3

Keep the same buffer across the connection's request loop. Validate canonical decimal headers and their bounds before allocation, including bounded header growth. On EOF mid-frame close without replying; on invalid framing send the protocol error then close. Only after a complete array exists should dispatch check PING/ECHO arity. A command error must not discard the next pipelined frame.
