# Validate a frame before emitting its payload

45 minutes • evening 2 • objective: decode a binary length header and reject malformed input without emitting partial payload bytes.

## Carry stage 1 forward {#prerequisites}

Keep copy working exactly as before. You already know how to preserve arbitrary bytes and distinguish success from an argument error. This stage gives the first two bytes a meaning while keeping every payload byte opaque.

In stage 1 you moved a sealed parcel without looking inside. Now you are allowed to read its label, but still not reinterpret its contents. Why add a label? A byte stream does not mark where a message begins and ends. If two messages contain arbitrary bytes, a newline cannot reliably separate them: a newline might belong to either message. A length prefix solves a different problem from text parsing: it tells us how many following bytes belong to a payload, regardless of what those bytes mean.

This exercise deliberately accepts one frame and then EOF, not an endless conversation of frames. The length describes the payload; EOF proves there are no unwanted bytes after it. Those are two different facts. A protocol that permits many frames would need different rules; do not quietly implement that protocol here.

## A length makes a boundary {#framing}

A frame is a header plus a payload. This exercise uses a two-byte unsigned big-endian header. Unsigned means neither byte marks a negative number. Big-endian means the left byte is more significant: `N = 256*H + L`. For example, header `01 02` means 258, not 513. The header is binary; it is not the ASCII text "258".

The first payload byte is at offset 2. A valid frame has exactly N remaining bytes. Do not look for a newline or NUL terminator: both can appear in the payload. Here EOF closes the one-frame input, so any trailing byte makes it invalid. This rule deliberately excludes concatenating multiple frames.

Think of the header as a two-digit number in base 256. In decimal, moving a digit one place left multiplies its contribution by ten. Here it multiplies by 256, because each byte has 256 possible values. For `01 02`, the calculation is 1 × 256 + 2 = 258. Reversing the order gives 2 × 256 + 1 = 513. That reverse convention is called **little-endian**. Neither convention is inherently better; producer and consumer must agree. The frame format chooses big-endian even on a machine whose native integer representation is little-endian.

Both `H` and `L` are unsigned: their possible values are zero through 255, with no negative interpretation. The smallest header is `00 00`, declaring zero bytes. The largest is `ff ff`, declaring 255 × 256 + 255 = 65,535 bytes. Adding the two header bytes explains the exercise's maximum total input of 65,537 bytes. An **offset** is a position counted from zero, so offsets 0 and 1 hold the header, and offset 2 starts the payload.

## Worked example {#example}

Input hex `00 03 41 00 ff` contains five bytes. H=0 and L=3, so N=256*0+3=3. There are 5-2=3 payload bytes. The command emits exactly `41 00 ff`, returns 0, and leaves stderr empty. Header `00 00` with no payload is also valid.

If the input instead ends at `00 03 41 00`, only two payload bytes arrived. It must return 1, emit no stdout bytes, and write `bytepipe: invalid frame\n` on stderr. Never emit the first two payload bytes and then discover that the frame is incomplete.

Now consider `00 03 41 00 ff 42`. The header is complete and its first three payload bytes exist, but one extra byte remains. This is **trailing data**, not permission to silently discard `42`. A shorter input is **truncated**: it ended before delivering what the header promised. Exact equality between declared and actual payload lengths rejects both problems. Testing only “at least three bytes arrived” catches truncation but misses trailing data.

Compare three tiny inputs. No bytes means no header and is invalid. One byte `00` is half a header and is invalid. Two bytes `00 00` are a complete header promising no payload and are valid. They all produce empty stdout, but only the last succeeds. A result is not just its visible output: exit status and stderr carry the distinction.

## Validate, then emit {#diagram}

![A header declares three payload bytes; compare the remaining byte count before choosing success or rejection.](../diagrams/s02.svg)

The two header bytes declare three bytes. The payload row contains three opaque values. The count check controls the output: equality permits the payload write; a missing header or unequal count produces an error with empty stdout. The order matters because stdout cannot be taken back from a downstream command.

This is why validation must precede output. Suppose you write `41 00` while waiting for the third byte, then reach EOF. Returning an error cannot pull those two bytes back out of a pipe or erase what the next program already consumed. Buffering the finite input gives you a simple commit point: before validation, publish nothing; after validation, publish only the payload. This guarantees all-or-nothing output for malformed frames within the exercise's domain, not for excluded operating-system failures such as a broken pipe.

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

The generator's `-c` runs the quoted Python code; `bytes.fromhex` turns the readable hex pairs into raw bytes. `<` supplies stdin and `>` saves stdout, replacing the named file, so use disposable fixture files. `od -An -tx1` shows one-byte hex values without addresses. Expect `41 00 ff`, not the header. For Rust, replace the middle command with `cargo run --quiet -- unframe < frame.bin > payload.bin`; `--` sends `unframe` to your program rather than Cargo.

To observe a rejection, change the generator to `00 03 41 00`, then capture each channel:

```sh
python3 main.py unframe < frame.bin > payload.bin 2> error.txt
echo $?
od -An -tx1 payload.bin
cat error.txt
```

`2>` redirects stderr; `$?` reports the immediately preceding command's status. Expect status 1, no bytes displayed by `od`, and `bytepipe: invalid frame` followed by a newline in the error file. Check the status before running another command. The shell creates or truncates these capture files; your program must not open files itself.

Repeat with `00 03 41 00 ff 42` to catch ignored trailing data. Then compare `00 00`, `00`, and an empty hex string. Finally try `00 02 c3 a9`: the UTF-8 character occupies two bytes, so a length of two is right even though a text display may show one character. An input of `00 01 c3 a9` must fail, not become a one-character success.

For an endianness experiment, use a generator that writes `bytes.fromhex('01 00') + b'A' * 256`. A correct decoder accepts that frame and emits 256 `A` bytes. A reversed decoder reads the header as 1 and rejects the remaining bytes. This is more revealing than `00 00`, whose value is zero in either order.

## Plan the implementation {#implementation}

Keep argument validation first. Both `copy` and `unframe` require exactly one user argument; `unframe extra` is a usage error, even if stdin also happens to be malformed. Preserve the stage 1 copy path rather than passing ordinary copy data through a frame decoder.

For `unframe`, collect the complete finite input. Before indexing either header byte, check that two bytes exist. Decode those two bytes as an unsigned big-endian number. Compare the total byte count to the declared length plus two. Only after equality succeeds should you select and write the bytes from offset 2 onward. Route all malformed-frame paths to the same exact diagnostic and exit status, without any stdout write.

Notice what is absent: no Unicode decoding, newline scanning, NUL scanning, or attempt to repair a bad length. The header is structured; the payload remains opaque. In Rust, convert the decoded `u16` to `usize` before adding two or comparing with a vector length, so the largest valid header does not overflow a 16-bit addition.

## Common mistake {#mistake}

Testing only whether enough bytes arrived allows extra bytes to slip through. Comparing for exact equality detects both truncation and trailing data. The length is a byte count, not a character count: payload `c3 a9` occupies two bytes even though UTF-8 can interpret it as one character.

## Check your understanding {#self-check}

An empty stream and a frame containing only `00 00` both lead to zero stdout bytes. Which one succeeds, and which other observations let a calling program distinguish them?

Answer: `00 00` succeeds because it is a complete promise of zero payload bytes; empty stdin cannot even state a length. The caller distinguishes status 0 with empty stderr from status 1 with the fixed invalid-frame diagnostic. Predict one more case: should `00 00 00 00` yield two empty messages? No. The contract accepts exactly one frame, so the last two bytes are trailing data and the whole input is rejected.

## Get a nudge—or reveal the solution {#assistance}

Use `temper hint` in your learner workspace for the current stage, or choose a level explicitly:

```sh
temper hint --stage s02 --level 1
temper hint --stage s02 --level 2
temper hint --stage s02 --level 3
```

The hints move from boundary reasoning to small Python/Rust decoding snippets and then integration advice. For the complete implementation and a separate explanation, choose your language:

```sh
temper solution show --stage s02 --profile python
temper solution show --stage s02 --profile rust
```

Revealing records assistance but does not overwrite your work. Compare the location of the first output write in your version with the reference: which checks guard it? Then close the reference and retry one malformed fixture. The full implementation is not embedded in this public lesson.
