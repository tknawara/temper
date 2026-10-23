# Validate a frame before emitting its payload

45 minutes • evening 2 • objective: decode a binary length header and reject malformed input without emitting partial payload bytes.

## Carry stage 1 forward {#prerequisites}

Keep copy working exactly as before. You already know how to preserve arbitrary bytes and distinguish success from an argument error. This stage gives the first two bytes a meaning while keeping every payload byte opaque.

## A length makes a boundary {#framing}

A frame is a header plus a payload. This exercise uses a two-byte unsigned big-endian header. Unsigned means neither byte marks a negative number. Big-endian means the left byte is more significant: `N = 256*H + L`. For example, header `01 02` means 258, not 513. The header is binary; it is not the ASCII text "258".

The first payload byte is at offset 2. A valid frame has exactly N remaining bytes. Do not look for a newline or NUL terminator: both can appear in the payload. Here EOF closes the one-frame input, so any trailing byte makes it invalid. This rule deliberately excludes concatenating multiple frames.

## Worked example {#example}

Input hex `00 03 41 00 ff` contains five bytes. H=0 and L=3, so N=256*0+3=3. There are 5-2=3 payload bytes. The command emits exactly `41 00 ff`, returns 0, and leaves stderr empty. Header `00 00` with no payload is also valid.

If the input instead ends at `00 03 41 00`, only two payload bytes arrived. It must return 1, emit no stdout bytes, and write `bytepipe: invalid frame\n` on stderr. Never emit the first two payload bytes and then discover that the frame is incomplete.

## Validate, then emit {#diagram}

![A header declares three payload bytes; compare the remaining byte count before choosing success or rejection.](../diagrams/s02.svg)

The two header bytes declare three bytes. The payload row contains three opaque values. The count check controls the output: equality permits the payload write; a missing header or unequal count produces an error with empty stdout. The order matters because stdout cannot be taken back from a downstream command.

## Acceptance contract {#contract}


Retain every stage 1 guarantee for `copy`. Add exactly one argument form: `bytepipe unframe`.

- Input is one frame: two header bytes followed by a payload. Let the first byte be H and second byte L, both integers 0..255. The declared payload length is `N = 256 * H + L`, so 0 <= N <= 65,535.
- A frame is valid exactly when at least two input bytes exist and the total input length equals `2 + N`. All input must be considered before writing payload bytes.
- Valid input: stdout is exactly the N payload bytes after the header; exit 0 and empty stderr. Do not include the header or add a newline.
- `00 00` is a valid empty frame, yielding zero stdout bytes and success. Empty stdin is a malformed frame.
- Missing header bytes, too few payload bytes, or any trailing byte: exit 1, empty stdout, and exactly `bytepipe: invalid frame\n` on stderr (ASCII plus one LF).
- A second frame counts as trailing bytes and must be rejected. A NUL or newline inside the payload has no delimiter meaning.
- Missing/unknown command or extra arguments still produce exit 2, empty stdout, and exactly `bytepipe: usage\n` on stderr. `unframe extra` is an argument error before frame validation.
- No changes to entries in the current working directory, on success or error. The finite-input domain remains 0..65,537 bytes inclusive. Larger inputs, streaming, and OS I/O failures remain excluded.


## Try it locally {#practice}

```sh
python3 -c "import sys; sys.stdout.buffer.write(bytes.fromhex('00 03 41 00 ff'))" > frame.bin
python3 main.py unframe < frame.bin > payload.bin
od -An -tx1 payload.bin
```

Expect `41 00 ff`. Now remove the final ff from the fixture generator and run the command again. Inspect the exit status with `echo $?` immediately after the unframe command; inspect payload.bin and stderr separately. Repeat with `00 00` and with no input bytes, and explain the difference.

## Common mistake {#mistake}

Testing only whether enough bytes arrived allows extra bytes to slip through. Comparing for exact equality detects both truncation and trailing data. The length is a byte count, not a character count: payload `c3 a9` occupies two bytes even though UTF-8 can interpret it as one character.

## Check your understanding {#self-check}

An empty stream and a frame containing only `00 00` both lead to zero stdout bytes. Which one succeeds, and which other observations let a calling program distinguish them?
