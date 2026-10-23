# Copy bytes without interpretation

30 minutes • evening 1 • objective: implement a byte-preserving command whose exit status and error stream are unambiguous.

## Before you start {#prerequisites}

You need functions, conditions, and basic command-line arguments. A process receives separate streams for input, ordinary output, and diagnostics: stdin, stdout, and stderr. A shell pipe connects one process's stdout to another's stdin. Your command's output may be data for another program, so even a friendly extra message can corrupt it.

## Bytes are data, not lines {#bytes}

A byte is an integer from 0 to 255. A bytes sequence can contain NUL (00), a line feed (0a), and values such as ff that are not standalone UTF-8 characters. Text I/O interprets bytes as characters and may translate newlines. Binary I/O preserves their values. For this stage the content is opaque: the program does not need to understand it.

EOF is the end of the input stream, not a byte inside it. A NUL is ordinary data. A final LF is data too: preserve it if present, and do not invent it if absent. Empty input is a valid sequence of zero bytes, not an error.

## Worked example {#example}

Input hex: `41 00 ff 0d 0a`. These are five bytes: ASCII A, NUL, ff, carriage return, and line feed. Reading through EOF yields five byte values. Writing that same sequence must yield stdout hex `41 00 ff 0d 0a`, exit 0, and no stderr bytes. The hex notation is for explanation; the program receives raw bytes, not the printable characters "41".

## Follow the bytes {#diagram}

![Five unchanged bytes pass from stdin to stdout. EOF stops reading; it is not included in the data.](../diagrams/s01.svg)

The diagram separates the byte sequence from the EOF event. The top and bottom rows have the same five bytes in the same order. The middle operation adds no encoding, line splitting, or formatting.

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

The od display should contain `41 00 ff 0d 0a`. The shell redirects and the fixture command create these local files; bytepipe itself must not. Also try an empty file and a file with no final newline. Run the stage tests before continuing.

## Common mistake {#mistake}

A text-oriented implementation can look correct for `hello` yet fail for ff or CRLF. Likewise, print(data) formats an object and appends a newline. Compare raw captured bytes; do not repair a comparison by stripping whitespace.

## Check your understanding {#self-check}

For input hex `41 00 ff 0d 0a`, which byte ends reading? How many stdout bytes should the program emit? Explain why the answer differs from reading one line of text.
