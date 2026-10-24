# Copy bytes without interpretation

30 minutes • evening 1 • objective: implement a byte-preserving command whose exit status and error stream are unambiguous.

## Before you start {#prerequisites}

You need functions, conditions, and basic command-line arguments. A process receives separate streams for input, ordinary output, and diagnostics: stdin, stdout, and stderr. A shell pipe connects one process's stdout to another's stdin. Your command's output may be data for another program, so even a friendly extra message can corrupt it.

Imagine passing a sealed parcel along a conveyor belt. Your job is not to read its contents or tidy them up; it is to deliver exactly what arrived. That is a useful model for `copy`, with one important limit: a stream has no built-in parcels. It is an ordered flow of bytes, and a read can return only part of that flow. A string, by contrast, is a value your program interprets as text. Reading a stream into a string adds a decision about how bytes represent characters—a decision this command must not make.

The three standard streams are independent. **stdin** is where data arrives; **stdout** is where the answer goes; **stderr** is where diagnostics go. A fourth signal, the exit status, tells the caller whether the command succeeded. Zero means success here. Keeping those channels separate means a caller can save your output as a file without accidentally saving “All done!” as part of its contents.

## Bytes are data, not lines {#bytes}

A byte is an integer from 0 to 255. A bytes sequence can contain NUL (00), a line feed (0a), and values such as ff that are not standalone UTF-8 characters. Text I/O interprets bytes as characters and may translate newlines. Binary I/O preserves their values. For this stage the content is opaque: the program does not need to understand it.

Hexadecimal, usually shortened to **hex**, is just a compact way for humans to write byte values. Its digits run from `0` to `9`, then `a` to `f` for ten through fifteen. Each pair represents one byte: `41` means 4 × 16 + 1 = 65; `ff` means 15 × 16 + 15 = 255. Spaces separate the pairs on the page but are not extra input bytes. Do not build a hex parser into `copy`: the fixture generator below converts this readable notation into the actual bytes first.

Characters and bytes are not interchangeable. UTF-8 represents the character `é` with two bytes, `c3 a9`; other characters use other lengths. The byte `ff` cannot stand alone as valid UTF-8 at all. A program that decodes everything as text therefore cannot copy every allowed input. Even readable text can change if a text API replaces the two-byte Windows newline `0d 0a` with the single-byte newline `0a`.

EOF is the end of the input stream, not a byte inside it. A NUL is ordinary data. A final LF is data too: preserve it if present, and do not invent it if absent. Empty input is a valid sequence of zero bytes, not an error.

NUL is the name for byte zero. Some formats use it as a terminator, but that is a rule of those formats, not a property of the byte. EOF means the producer has finished: there is no special “EOF byte” to copy. If your terminal seems to wait forever, it may simply still be accepting input. Redirecting a finite fixture avoids that confusion. A line-reading function is the wrong boundary: it can stop at a newline while more bytes remain in the stream.

## Worked example {#example}

Input hex: `41 00 ff 0d 0a`. These are five bytes: ASCII A, NUL, ff, carriage return, and line feed. Reading through EOF yields five byte values. Writing that same sequence must yield stdout hex `41 00 ff 0d 0a`, exit 0, and no stderr bytes. The hex notation is for explanation; the program receives raw bytes, not the printable characters "41".

## Follow the bytes {#diagram}

![Five unchanged bytes pass from stdin to stdout. EOF stops reading; it is not included in the data.](../diagrams/s01.svg)

The diagram separates the byte sequence from the EOF event. The top and bottom rows have the same five bytes in the same order. The middle operation adds no encoding, line splitting, or formatting.

Trace the example with a finger: take `41`, then `00`, then `ff`, then `0d`, then `0a`. The next event is EOF; it contributes nothing to the output. There are still five bytes, not six. Buffering this small finite input until EOF is a straightforward approach. It also makes the next lesson easier, because you will have all the bytes available before deciding what to emit.

## Acceptance contract {#contract}


- Invocation: `bytepipe copy` means exactly one argument, `copy`.
- Read finite stdin until EOF. For every supported input, stdout must equal stdin byte for byte; never append, remove, decode, normalize, or reorder bytes.
- Success: exit 0 and zero stderr bytes. Empty stdin is success with zero stdout bytes.
- Missing command, an unknown command, or any extra argument: exit 2, zero stdout bytes, and exactly `bytepipe: usage\n` on stderr (ASCII with one LF).
- Only `copy` is required in stage 1. Stage 2 later adds `unframe`; cumulative stage 1 tests do not assert that future command is invalid.
- Create, remove, or modify no entries in the current working directory. The program may use its inherited input/output streams.
- Supported input domain: 0 through 65,537 bytes inclusive, delivered on stdin and followed by EOF. Broken pipes, OS I/O errors, and larger inputs are outside this exercise.
- All argument errors use the usage contract even if input bytes are present. No prompts, progress messages, or debug output belong on stdout.


## Try it locally {#practice}

From your learner directory, create a binary fixture without putting NUL bytes into shell arguments:

```sh
python3 -c "import sys; sys.stdout.buffer.write(bytes.fromhex('41 00 ff 0d 0a'))" > input.bin
python3 main.py copy < input.bin > output.bin
od -An -tx1 output.bin
```

The `-c` option asks Python to run the quoted code. `bytes.fromhex` makes bytes from the hex pairs, and the binary stdout write emits them without a newline. The shell's `>` saves stdout to a file (replacing that file if it exists); `<` supplies a file as stdin. Use disposable fixture names, not your source filename. `od` displays bytes rather than trying to render them as text: `-An` suppresses addresses, and `-tx1` requests one-byte hexadecimal values. Expect `41 00 ff 0d 0a`.

For Rust, replace the middle command with `cargo run --quiet -- copy < input.bin > output.bin`. Cargo's `--` separates Cargo options from the arguments given to your program; `--quiet` reduces Cargo's own messages. The lesson's name `bytepipe` refers to the program you are implementing, not a second required installed tool.

Now change the generator's hex string to `41`, then `41 0a`, then the empty string `''`. Predict the output before each run. These cases should produce one, two, and zero bytes respectively. If both of the first two produce two bytes, look for a printing function that adds a newline. If the empty case fails, check whether you accidentally equated “nothing to copy” with an error.

The shell redirects and fixture generator create these local files; bytepipe itself must not create files. To inspect all three result channels, run `python3 main.py copy < input.bin > output.bin 2> error.txt`, then run `echo $?` immediately. Here `2>` captures stderr and `$?` is the previous command's exit status. Success means status 0, an empty error file, and exactly preserved output. Do not run `od` before checking the status: you would then be checking `od` instead.

## Plan the implementation {#implementation}

First inspect the complete command-line argument list: there must be exactly one user argument, `copy`. Reject a missing command, a typo, or an extra filename before processing the input. The executable name is not a user argument. Keep the usage-error branch separate from the data path so that it cannot accidentally print a prompt or copy some input.

Next read bytes until EOF, then write all of them through a binary output API. In Python the `.buffer` streams bypass text decoding. In Rust use a `Vec<u8>` rather than `String`; the `Read` and `Write` traits supply byte-oriented operations. A single low-level read or write need not transfer everything, so use the operations that explicitly read to the end and write all bytes. You do not need a complicated streaming system for the stated input bound.

## Common mistake {#mistake}

A text-oriented implementation can look correct for `hello` yet fail for ff or CRLF. Likewise, print(data) formats an object and appends a newline. Compare raw captured bytes; do not repair a comparison by stripping whitespace.

## Check your understanding {#self-check}

For input hex `41 00 ff 0d 0a`, which byte ends reading? How many stdout bytes should the program emit? Explain why the answer differs from reading one line of text.

Answer: none of those five bytes ends reading. EOF does. The output contains five bytes; a line-oriented operation would attach meaning to the line feed that this exercise does not give it. If a byte comparison fails, inspect the first differing hex value and the total lengths rather than calling `strip()`: stripping would hide the very defect you are trying to find.

## Get a nudge—or reveal the solution {#assistance}

From your Temper learner workspace, `temper hint` requests a hint for the current stage. Choose a specific level when you want a more concrete nudge:

```sh
temper hint --stage s01 --level 1
temper hint --stage s01 --level 2
temper hint --stage s01 --level 3
```

Level 1 helps with the model; level 2 includes small Python and Rust snippets; level 3 helps integrate and debug them. If you are stuck, the complete solution and its separate walkthrough are available explicitly:

```sh
temper solution show --stage s01 --profile python
temper solution show --stage s01 --profile rust
```

Run the command for your language. Revealing a solution records assistance but does not overwrite your files. Compare one decision at a time—argument handling, binary input, binary output—then return to your implementation. The complete solution is deliberately not embedded in this lesson page.
