# Stage 2 acceptance contract

Retain every stage 1 guarantee for `copy`. Add exactly one argument form: `bytepipe unframe`.

- Input is one frame: two header bytes followed by a payload. Let the first byte be H and second byte L, both integers 0..255. The declared payload length is `N = 256 * H + L`, so 0 <= N <= 65,535.
- A frame is valid exactly when at least two input bytes exist and the total input length equals `2 + N`. All input must be considered before writing payload bytes.
- Valid input: stdout is exactly the N payload bytes after the header; exit 0 and empty stderr. Do not include the header or add a newline.
- `00 00` is a valid empty frame, yielding zero stdout bytes and success. Empty stdin is a malformed frame.
- Missing header bytes, too few payload bytes, or any trailing byte: exit 1, empty stdout, and exactly `bytepipe: invalid frame\n` on stderr (ASCII plus one LF).
- A second frame counts as trailing bytes and must be rejected. A NUL or newline inside the payload has no delimiter meaning.
- Missing/unknown command or extra arguments still produce exit 2, empty stdout, and exactly `bytepipe: usage\n` on stderr. `unframe extra` is an argument error before frame validation.
- No changes to entries in the current working directory, on success or error. The finite-input domain remains 0..65,537 bytes inclusive. Larger inputs, streaming, and OS I/O failures remain excluded.
