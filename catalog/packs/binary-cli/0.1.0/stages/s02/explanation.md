# Stage 2 solution walkthrough — deliberately revealed

The full cumulative implementations are in solutions/python/s02/main.py and solutions/rust/s02/src/main.rs. Their copy branches retain stage 1. Their unframe branches first read all finite input, then reject a header shorter than two bytes. This avoids confusing empty input with the valid zero-length frame.

The solution decodes exactly two bytes with int.from_bytes, big byte order, and signed=False. It takes the remaining bytes as the payload and requires len(payload) == size. One equality rejects both truncation and trailing bytes, including a second frame. Only after all checks pass does it write the payload. This ordering ensures that rejected input cannot leak a partial result into a downstream command.

Rust uses `u16::from_be_bytes([raw[0], raw[1]])` only after the two-byte header check. Converting that unsigned length to `usize` allows comparison with `raw.len()`: require exactly `size + 2` bytes. Only then does `write_all(&raw[2..])` publish the payload. In both languages, argument validation precedes all frame processing.

Two-byte length values fit the entire 0..65,535 range. There is no text decoding, delimiter search, or character counting. Buffering one small finite frame is deliberate: it makes the all-or-nothing stdout contract direct. A streaming implementation would need staging storage or another protocol design to make the same promise.

For 00 03 41 00 ff, the length calculation is 256*0+3=3; the observed payload length is 5-2=3. It emits 41 00 ff. For 00 03 41 00, the observed length is two, so it returns 1 with no stdout. The little-endian, partial-output, ignored-tail, and empty-is-error mutants isolate these distinct mistakes.

Self-check answer: 00 00 succeeds with empty stdout; an empty stream fails with status 1. Stdout alone cannot distinguish them, so callers must inspect exit status and stderr.
