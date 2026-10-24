# s02 solution walkthrough — deliberately revealed

This private walkthrough accompanies the complete stage-specific Python and Rust solutions. It covers this stage and earlier requirements, not later-stage features. Revealing it records assistance and does not overwrite your workspace.

## Separate framing from meaning

The reference has a connection reader, a frame parser, a command dispatcher, and reply formatting. That separation explains why a malformed length closes a connection while an unknown command does not: the first destroys confidence in the boundary; the second is a well-framed request with unsupported meaning.

## Python walkthrough

Reader owns a bytearray for the connection. receive extends it and raises EOFError on an empty recv. line searches for CRLF while bounding header growth. length checks the prefix, nonempty decimal spelling, leading-zero rule, and maximum before returning a number. frame rejects an empty array, then repeats bulk parsing for the count of arguments.

The key mechanism is exact: refill until enough bytes are available, consume only the requested prefix, and keep everything else. The reference reads size + 2 for a bulk, checks the last two bytes, then removes that terminator from the returned payload. Internal CRLF bytes remain untouched.

```python
# Example buffer after a read; consume only the first payload.
buffer = bytearray(b"abc\r\nNEXT")
body = bytes(buffer[:5])
del buffer[:5]
# body is b"abc\r\n"; buffer still contains b"NEXT".
```

This is a local illustration, not an alternative parser. Keep the actual limit and EOF checks around it. execute normalizes only the command name. bulk uses len(value), which counts bytes, and emits a null reply only for None. ECHO never passes None, including when its payload is empty. handle catches ProtocolError to send the error and return, while EOFError closes without a reply; command errors are ordinary reply bytes and the loop continues.

## Rust walkthrough

The connection keeps one BufReader around a cloned socket handle. The clone refers to the same connection, not a new client; use the buffered handle for all reads and the other handle for writes. Recreating a BufReader for every request would lose read-ahead bytes when the old buffer is dropped.

length parses bounded decimal bytes, exact wraps read_exact, and frame builds Vec<Vec<u8>> for arguments. A FrameError distinguishes disconnected input from protocol violations. execute produces a Reply, keeping byte payloads out of String conversion. The next frame call starts at the current buffered position, which is why pipelining needs no special delimiter beyond RESP itself.

```rust
// Keep this reader outside the per-request loop.
let mut reader = std::io::BufReader::new(stream.try_clone()?);
```

The caller must continue using this same reader. Do not mix direct stream reads with it: the reader may already hold the bytes the direct read is waiting for.

## Compare and retry

Trace the binary ECHO example at offsets 18–23. If CRLF inside the argument is disappearing, the payload path is using line semantics. If only the second pipelined request vanishes, inspect buffer lifetime or over-consumption. If +PING-style input is accepted, inspect the request type marker, not command dispatch. Reimplement one helper at a time, preserving its distinction between need-more-data, EOF, and invalid framing.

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
