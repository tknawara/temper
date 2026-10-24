# s01 · Listen and speak RESP

This is a cumulative educational RESP2 subset, not a production Redis server. No persistence, replication, pub/sub, authentication, TLS or RESP3 is implemented. Readiness, limits and exact errors are pack-specific. Redis is not needed to run the lessons or learner checks.

<a id="objective"></a>
## Objective

Accept loopback TCP clients and send an exact RESP reply without confusing socket output with process output.

<a id="prerequisites"></a>
## Prerequisite recap

You need functions, byte sequences and command-line arguments. A process has stdout and stderr; a TCP listener is a separate endpoint. A connected client socket is not the listener itself.

## A conversation needs an address

Imagine a tiny parcel desk: a visitor asks “Are you there?” and the desk answers “Yes.” Before adding shelves or stock, make that exchange dependable. The desk is our server process: a running program. A client is another program asking it to do something. Neither role requires another computer; both can run on your laptop.

An IP address identifies a network destination. Here 127.0.0.1 means loopback: traffic comes back to this machine. A port is a numbered endpoint at that address, allowing several services to coexist. Binding only to loopback keeps this exercise off your external network interfaces. Port 0 is a request to the operating system to choose an available port, not a port clients should connect to. Ask the bound listener for its actual port and publish it after listening.

A socket is the operating system's handle for network communication. The listening socket receives connection attempts; accepting one creates a connected socket for that conversation. Keep those lifetimes separate. Closing a visitor's conversation should not close the front door. The metaphor stops there: TCP does not deliver envelopes with preserved boundaries. It delivers an ordered stream of bytes, and your protocol must identify messages within that stream.

## Read the first fourteen bytes

A byte is a number from 0 through 255. ASCII assigns some of those numbers to familiar characters: P is 80. Hexadecimal writes byte values compactly with digits 0–9 and a–f; 50 in hex is 80 in decimal. You do not need to convert every letter by hand. What matters is that text notation and wire bytes are different things.

```text
Offset:  00 01 02 03 04 05 06 07 08 09 10 11 12 13
Hex:     2a 31 0d 0a 24 34 0d 0a 50 49 4e 47 0d 0a
Meaning:  *  1 CR LF  $  4 CR LF  P  I  N  G CR LF
```

Offsets here are decimal positions starting at zero; the hex row is byte notation. CR and LF mean carriage return and line feed, the two-byte terminator written as \r\n in code. RESP is the serialization format: rules for turning values into bytes and back. The star says “array,” 1 says “one element,” and the dollar sign says that element is a length-prefixed bulk string. Its four payload bytes spell PING. The plus sign in +PONG\r\n instead marks a simple-string reply. A request array and a simple-string response need not have the same type.

There are also two output destinations. stdout is the process output Temper watches for readiness. The connected socket carries the response the client watches for. Printing PONG may make a terminal look reassuring while the client waits forever. Send seven bytes to the socket, with a complete-write operation, and reserve stdout for the one flushed readiness line.

## Your first safe conversation

Start your learner server with --port 0 as described below. In a second terminal run python3, then enter this client snippet. Replace the input with the actual port printed by that server; no Redis installation is needed. The timeout bounds a mistake rather than leaving the terminal waiting indefinitely.

```python
import socket
port = int(input("Server's actual port: "))
with socket.create_connection(("127.0.0.1", port), timeout=2) as client:
    client.sendall(b"*1\r\n$4\r\nPING\r\n")
    reply = bytearray()
    while len(reply) < 7:
        part = client.recv(7 - len(reply))
        if not part:
            break
        reply.extend(part)
    print(bytes(reply))
```

Predict before running: should you see a plus sign? Yes: it is part of the RESP type marker, not decoration. Python's bytes display shows escaped control characters, so b'+PONG\r\n' represents the seven-byte reply rather than literal backslashes. Repeat with pInG and a new connection. The reply should be identical because only the command's ASCII case is ignored. Stop your own server afterward with Ctrl-C; do not connect these experiments to an existing data service.

Build the solution in small responsibilities: keep the starter's argument validation and readiness handshake, accumulate the required valid frame, recognize PING, then write its reply and return to accepting clients. Even this fixed-size first frame can arrive in pieces. A single recv is not a promise of fourteen bytes. Stage 2 will generalize that lesson; this stage does not require inventing the entire Redis protocol.

<a id="concepts"></a>
## New concepts

Binding chooses a local address; listening makes connections possible; accepting yields one connected socket. Port 0 delegates port selection to the OS, so report the actual bound port only after listening. RESP tags tell the receiver how to interpret a reply: + introduces a simple string terminated by CRLF. A successful write may be partial, so publish all reply bytes. A closed client does not mean the server should exit.

<a id="example"></a>
## Worked example

```text
Request: *1\r\n$4\r\nPING\r\n
Array header *1\r\n: 4 bytes
Bulk header $4\r\n: 4 bytes
Payload PING: 4 bytes; trailing CRLF: 2 bytes
Total request: 14 bytes
Reply: +PONG\r\n (7 bytes)
Client closes; the next client sends pInG and receives +PONG\r\n.
```

The command has one array element, not four. The bulk length describes PING only; neither its header nor its trailing CRLF belongs in the length. The displayed escapes stand for bytes, not literal backslashes.

<a id="diagram"></a>
## State and byte flow

![A loopback listener accepts client A. A sends the fourteen-byte PING frame and receives the seven-byte PONG reply. Closing A leaves the listener available for client B.](../../diagrams/s01.svg)

A loopback listener accepts client A. A sends the fourteen-byte PING frame and receives the seven-byte PONG reply. Closing A leaves the listener available for client B.

<a id="contract"></a>
## Normative stage contract

Run the provided executable argv followed by --port PORT, where PORT is decimal 0..65535. Bind only 127.0.0.1; 0 requests an OS-assigned port. After listening, flush exactly LISTENING 127.0.0.1:<actual-port>\n to stdout. No other successful stdout output is allowed; replies go to the client socket. Keep serving until terminated. Invalid CLI arguments exit 2 with nonempty stderr and no readiness line. Paths to the executable and its parents need not be UTF-8; in Rust skip argv[0] using args_os before decoding options.

Only valid one-element PING frames are required at s01. Recognize ASCII case variants and reply exactly +PONG\r\n. Serve multiple sequential client connections. Closing each connection after its one reply is permitted at this stage; later stages require persistent connections. Do not infer a requirement for ECHO or malformed-frame handling yet. The starter already listens and reports readiness: your work is the reply semantics.

<a id="protocol"></a>
## Protocol and subset boundaries

At s01 only the valid one-element PING path is required; the following bounded parser contract becomes mandatory at s02.

Requests are RESP2 arrays of non-null bulk strings. From s02, array count is 1..16 and every bulk length is 0..65536 inclusive. Length fields use canonical unsigned decimal: 0 or a nonzero first digit followed by digits. CRLF means bytes 0d 0a; lengths count bytes, not characters. No inline commands, negative/null lengths, nested arrays or other request types are supported. Commands and options are ASCII case-insensitive; keys and payloads remain opaque bytes. One complete valid frame produces exactly one reply. TCP reads do not define frame boundaries. EOF mid-frame closes that client without a reply. Invalid framing or limits sends -ERR protocol error\r\n then closes that client, not the server. An unknown command sends -ERR unknown command\r\n; wrong arity or options sends -ERR wrong number of arguments\r\n. These command errors leave the connection usable. These limits, exact error spellings and readiness handshake are this pack's contract, not claims about all Redis versions.

<a id="edge-cases"></a>
## Edge cases

A disconnected client must not stop acceptance of later clients. Port 0 is valid, but the readiness line must contain the actual nonzero bound port. CRLF is two bytes; a lone LF is not the specified reply.

<a id="practice"></a>
## Try it locally

Run your Python entry point as python3 main.py --port 0, or your Rust tinyredis executable with --port 0. Read its flushed readiness line to discover the port; do not reserve a port in a separate process. Use the stage checker to send the exact byte examples and inspect structured diagnostics. When exploring manually, use a binary-capable socket client and encode commands as RESP arrays; a line-oriented terminal or modern Redis client may send unsupported inline commands or handshake commands. Compare raw reply bytes, not stripped text. Stop the server after the experiment.

<a id="mistake"></a>
## Common misconception

“I printed PONG, so I replied.” Printing writes to stdout, where only the readiness handshake belongs; the RESP reply must be written to the accepted socket.

<a id="self-check"></a>
## Check your understanding

Why are there 14 request bytes but only four payload bytes? After the first client disconnects, which socket must remain open?

## Help without losing your work

From your Temper exercise workspace, request the first hint or select a higher level explicitly. --stage selects this chapter. The default is always level 1; --level 2 or --level 3 includes hints up to that level, rather than advancing automatically.

```sh
temper hint --stage s01
temper hint --stage s01 --level 2
temper hint --stage s01 --level 3
```

When you need the complete solution, choose your implementation language:

```sh
temper solution show --stage s01 --profile python
temper solution show --stage s01 --profile rust
```

Revealing a solution records assistance but does not overwrite your files. Full source and its walkthrough are deliberately available through that command, not hidden in this page. Compare one responsibility at a time, close the reference, then implement the idea in your own code. Needing help is not a reason to abandon the experiment.

<a id="hints"></a>
## Progressive hints

### Hint 1

Keep two lifetimes in mind: the listener survives many clients; each connected socket serves one conversation. The readiness line goes to stdout, but PONG goes to that connected socket.

### Hint 2

Use complete-write operations rather than assuming one write sends everything. Python (client is the accepted socket):
```python
client.sendall(b"+PONG\r\n")
```
Rust (stream is the accepted TcpStream, inside an io::Result-returning function):
```rust
use std::io::Write;
stream.write_all(b"+PONG\r\n")?;
```
These handle partial writes. They do not parse the request for you; send the response only after recognizing the valid PING frame.

### Hint 3

Accumulate all fourteen request bytes before examining the four command bytes. Compare the command using ASCII case-insensitive matching. A disconnect or failed client write should return to accepting another client, not end the listener. Keep the starter's flushed readiness handshake unchanged.
