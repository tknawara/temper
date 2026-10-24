# Stage 1 acceptance contract

- Invocation: `bytepipe copy` means exactly one argument, `copy`.
- Read finite stdin until EOF. For every supported input, stdout must equal stdin byte for byte; never append, remove, decode, normalize, or reorder bytes.
- Success: exit 0 and zero stderr bytes. Empty stdin is success with zero stdout bytes.
- Missing command, an unknown command, or any extra argument: exit 2, zero stdout bytes, and exactly `bytepipe: usage\n` on stderr (ASCII with one LF).
- Only `copy` is required in stage 1. Stage 2 later adds `unframe`; cumulative stage 1 tests do not assert that future command is invalid.
- Create, remove, or modify no entries in the current working directory. The program may use its inherited input/output streams.
- Supported input domain: 0 through 65,537 bytes inclusive, delivered on stdin and followed by EOF. Broken pipes, OS I/O errors, and larger inputs are outside this exercise.
- All argument errors use the usage contract even if input bytes are present. No prompts, progress messages, or debug output belong on stdout.
