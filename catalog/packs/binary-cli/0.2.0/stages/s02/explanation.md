# Stage 2 solution walkthrough — deliberately revealed

The full cumulative implementations are in solutions/python/s02/main.py and solutions/rust/s02/src/main.rs. Their copy branches retain stage 1. Their unframe branches first read all finite input, then reject a header shorter than two bytes. This avoids confusing empty input with the valid zero-length frame.

The solution decodes exactly two bytes with int.from_bytes, big byte order, and signed=False. It takes the remaining bytes as the payload and requires len(payload) == size. One equality rejects both truncation and trailing bytes, including a second frame. Only after all checks pass does it write the payload. This ordering ensures that rejected input cannot leak a partial result into a downstream command.

Rust uses `u16::from_be_bytes([raw[0], raw[1]])` only after the two-byte header check. Converting that unsigned length to `usize` allows comparison with `raw.len()`: require exactly `size + 2` bytes. Only then does `write_all(&raw[2..])` publish the payload. In both languages, argument validation precedes all frame processing.

Two-byte length values fit the entire 0..65,535 range. There is no text decoding, delimiter search, or character counting. Buffering one small finite frame is deliberate: it makes the all-or-nothing stdout contract direct. A streaming implementation would need staging storage or another protocol design to make the same promise.

For 00 03 41 00 ff, the length calculation is 256*0+3=3; the observed payload length is 5-2=3. It emits 41 00 ff. For 00 03 41 00, the observed length is two, so it returns 1 with no stdout. The little-endian, partial-output, ignored-tail, and empty-is-error mutants isolate these distinct mistakes.

Self-check answer: 00 00 succeeds with empty stdout; an empty stream fails with status 1. Stdout alone cannot distinguish them, so callers must inspect exit status and stderr.

## Python walkthrough: guards before publication

Read the reference in control-flow order. The first guard accepts only the complete lists `["copy"]` and `["unframe"]`. It does not read input to decide whether an invalid command deserves status 2. After the binary read, `copy` writes the unchanged buffer and returns immediately; the new parser never sees that branch's data.

For `unframe`, the short-header guard must precede `int.from_bytes`. Python would happily decode a one-byte slice, so the decoder cannot establish that the header was complete. `raw[:2]` means the bytes at offsets 0 and 1; the ending index is excluded. `raw[2:]` selects everything after the header. Since these are bytes, `len(payload)` counts bytes, including NUL and newline, not displayed characters.

The payload slice can be prepared before validation because creating a local value does not publish output. Writing it to stdout is different. The reference rejects unequal length before its first unframe stdout write. This lets the same equality reject both `00 03 41 00` (two instead of three) and `00 03 41 00 ff 42` (four instead of three). Do not replace the comparison with “less than”: that would silently accept the second case.

## Rust walkthrough: bounds, integer size, and borrowing

The reference obtains native command-line arguments through `args_os`; a command argument that cannot convert to text takes the usage path rather than panicking. Once argument validation succeeds, the same `Vec<u8>` read serves either command.

The `raw.len() < 2` guard protects both indexes in `[raw[0], raw[1]]`. The array passed to `u16::from_be_bytes` is exactly two bytes; the function interprets them in the format's byte order, not the host machine's order. The reference then converts that `u16` to `usize`, the type used for buffer lengths. Do the conversion before adding two: 65,535 fits a `u16`, but 65,537 does not.

After checking `raw.len() == size + 2`, `&raw[2..]` borrows the payload as a slice of the existing buffer. It does not allocate a second payload vector. `write_all` then publishes the complete slice without formatting or adding a newline. At length zero, that slice is empty and the successful branch still returns 0. An empty buffer cannot reach this point because it failed the earlier header guard.

## Why waiting for EOF is necessary here

After seeing `00 03 41 00 ff`, a decoder knows the declared payload exists, but does not yet know whether another byte will follow. Since any trailing byte is invalid in this one-frame format, it must consider all input before emitting. Buffering the bounded finite input makes this simple. A network service parsing an ongoing sequence of messages would have a different contract; this solution is not a general network framing engine.

## Compare, close, retry

Reveal with `temper solution show --stage s02 --profile python` or `temper solution show --stage s02 --profile rust`. Your files remain unchanged and assistance is recorded. Locate the first payload output operation in each implementation. Trace backward: does every path reaching it establish a complete header and exact length? That is the most useful comparison, not whether variable names match.

Close the reference and retry the valid frame, the truncated frame, and the trailing-byte frame. Expect payload `41 00 ff` only for the first. Then try `00 00`, empty stdin, and `00 00 00 00`; only the first succeeds. If all three appear identical, inspect status and stderr instead of judging by stdout alone. Finally exercise `copy` again with arbitrary bytes to ensure adding structure to one command did not accidentally impose it on the other.
