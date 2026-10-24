# s01 solution walkthrough — deliberately revealed

This private walkthrough accompanies the complete stage-specific Python and Rust solutions. It covers this stage and earlier requirements, not later-stage features. Revealing it records assistance and does not overwrite your workspace.

## Follow the two output paths

The reference is intentionally small: valid one-element PING, case-insensitive matching, and sequential reconnects. It does not hide later-stage commands behind a flag. First locate listener creation, then locate the connected-socket reply. The readiness line is not a RESP message and never belongs on that socket.

## Python walkthrough

Read listen, handle, and main in that order. listen validates the two option arguments, binds loopback, starts listening, and reports the actual port with flushing. main keeps accepting. handle owns only one connection and accumulates a bytearray until the fixed required request is available. This is why fragmentation does not require a special second code path: incomplete input simply means the accumulation loop continues.

```python
request = bytearray()
# Each received chunk extends request; it does not replace it.
request.extend(b"*1\r\n$4\r\nPI")
request.extend(b"NG\r\n")
```

Those fragments together contain the fourteen-byte request. Command matching operates on bytes; no payload text decoder is needed. sendall handles short writes. The context manager closes this client on return, while main's listener remains alive. A closed client is a local event, not a reason to exit the server.

## Rust walkthrough

serve uses a fourteen-byte array and Read::read_exact. That method may internally perform several reads and returns an error if the connection ends before the buffer is filled. The comparison checks the frame structure and the command's ASCII case, then Write::write_all sends the reply. The question-mark operator returns a connection error to its caller rather than manufacturing an incomplete response.

```rust
let mut frame = [0u8; 14];
stream.read_exact(&mut frame)?;
```

The surrounding function returns io::Result and imports Read. This fixed-size choice is appropriate only because this stage requires that one fixed valid request shape. Later requests require a parser rather than a bigger guessed buffer. port_argument starts with args_os().skip(1): skipping the executable name before decoding prevents a non-UTF-8 executable path from breaking otherwise valid options. local_addr supplies the chosen port when the requested port was zero.

## Compare and retry

If your reply differs, compare raw bytes first: plus marker, uppercase PONG, then CR and LF. If reconnect fails, draw which scope owns the listener. If the client times out while your terminal prints PONG, follow the destination of that write. Close this reference and reproduce just the accept/handle separation in your own code before moving on. A complete solution is a reasoning aid, not a requirement to copy its function names.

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
