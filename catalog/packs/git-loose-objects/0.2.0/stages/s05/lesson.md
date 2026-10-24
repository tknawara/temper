# Detect corrupted objects

## A readable parcel can still be the wrong parcel

Your reader can now unwrap an object and return its payload. But what if the file was cut short during a copy? What if someone put a different object under the requested filename? A storage program should not confidently return whichever bytes happen to emerge from decompression.

Continue the parcel model: an outer wrapper can be intact while the label inside is wrong. A correct label can describe the wrong contents. Even a completely valid parcel can have been put in the wrong locker. This chapter turns each claim into a separate check. Only after every check passes does the payload leave your program.

An invariant is a fact that must hold for an accepted result. Here the invariants concern the compressed stream, the object header, the payload length, and the object's identity. Their overlap is useful, but none is a substitute for the others. Our goal is not to make errors disappear; it is to reject an invalid object with exit 1, an explanation on stderr, and no stdout bytes at all.

## Gate one: did the wrapping really finish?

A zlib stream is more than a bag of compressed data. It has framing and a checksum around compressed content. A decoder may produce a useful-looking prefix before reaching the end marker and checksum. Thus “I obtained some bytes” does not mean “I decoded a complete stream.” Even obtaining the entire expected payload is not enough if the final compressed framing is missing.

Require exactly one complete zlib stream, consuming the entire stored file. There are three different failures to consider. Damaged compressed data can cause a decoder error. A truncated stream can stop without reaching completion. A valid stream can finish with extra bytes still unread. The last case includes both plain trailing rubbish and a second complete zlib stream concatenated after the first. This exercise rejects all of them.

Some convenience decoding APIs stop at the end of the first stream and tolerate what follows. Select an API that lets you inspect completion and input consumption. In Python, a `zlib.decompressobj()` exposes `eof` and `unused_data`. Here EOF means the compressed stream ended properly, not merely that your input file ran out. `unused_data` contains bytes after that completed stream. `unconsumed_tail` instead concerns input not processed because of an output limit; it is not another name for trailing data.

In Rust, `flate2::Decompress` exposes a status and cumulative byte counters. `Status::StreamEnd` says the stream finished; comparing `total_in()` with the file length tells you whether anything follows it. A decoding loop also needs to notice no progress: if neither input consumption nor output production changes and the stream has not ended, repeating the same call will not magically repair truncated input.

## Gate two: is this a canonical blob header?

After decompression, split at the first NUL, as before. A missing delimiter is an error. The bytes before it must describe the kind of object and its declared length. This training tool accepts only headers matching `blob (0|[1-9][0-9]*)` in their entirety.

Read that pattern in ordinary language: the literal word `blob`, exactly one space, then either a single zero or a digit from one through nine followed by zero or more digits. Parentheses group alternatives; `|` means “or”; square brackets describe an allowed character range; `*` means “zero or more.” A whole-header match matters: `blob 5junk` must not pass just because it begins well.

This is a canonical spelling rule: each allowed length has one textual representation. `blob 0` and `blob 12` are valid spellings. `blob 00`, `blob 05`, `blob +5`, `blob -1`, `blob 5 `, and `blob ` are not. A general integer parser may accept some spellings you do not want, so validate the digit syntax before interpreting the number. In Rust, a decimal length too large for `usize` must produce an error, not wrap around or panic.

Why reject `tree 5`? Git has more object types than blobs, but your reader does not implement their interpretation. Supporting a byte layout is not the same as supporting every object type that uses it. Check the type explicitly rather than silently treating every decompressed object as a blob.

## Gates three and four: count, then identify

Count the payload bytes and compare the result with the declared decimal length. Count bytes, not Unicode characters, lines, or visible symbols. `blob 5\0hello` is consistent. `blob 6\0hello` claims six bytes but contains five. The separator is not part of the payload count, nor is the header.

Next, compute SHA-1 over the complete decompressed representation, including the original header and its NUL separator, and compare its lowercase hexadecimal result with the requested identifier. Do not hash only the payload, the compressed file, or a newly reconstructed header. The question is whether the bytes you read are the bytes named by that address.

A fragment of the Python identity check looks like this:

```python
actual_oid = hashlib.sha1(raw).hexdigest()
```

The Rust counterpart, with `sha1::{Digest, Sha1}` imported, is:

```rust
let actual_oid = format!("{:x}", Sha1::digest(&raw));
```

These expressions calculate evidence; they do not authorize output on their own. Compare that evidence to the requested address only after the other structural requirements have been satisfied.

## Put suspicious objects through the gates

Use `blob 5\0hello` as the good representation. In the examples below, “compress” always means create a valid zlib stream unless a compressed-stream defect is specifically mentioned. `\0` denotes one NUL byte. Consider the checks in this order: stream, delimiter/header/type, payload length, identity.

First, remove the final byte of the compressed good representation. The decoder may have already produced `hello`, but it cannot establish a complete zlib stream. The stream gate rejects it. This is why decoding directly to stdout is unsafe even before we discuss hashes.

Second, append the literal byte `X` to a complete compressed good representation. The first stream still decompresses correctly, and all of its inner bytes are unchanged. The stream gate rejects the unused input. Appending another compressed object fails for the same reason: two streams are not one stream consuming the whole file.

Third, compress `blob 05\0hello` and imagine storing it under the SHA-1 of those exact decompressed bytes. The stream is complete. Converting `05` to an integer would produce the correct count, and the hash would match its filename. Nevertheless, the canonical-header gate rejects the leading zero. Hash matching does not imply a permitted format.

Fourth, compress `tree 5\0hello` under its own matching identifier. Compression and identity can be valid, but the type is unsupported. The header/type gate rejects it. This does not mean all tree objects in real Git are corrupt; it means this tool promises only blobs.

Fifth, compress `blob 6\0hello` under its own matching identifier. Its header spelling is canonical and its identity can match. The length gate rejects it because five is not six. A digest faithfully identifies malformed bytes too.

Sixth, put compressed `blob 5\0jello` at the address originally computed for `blob 5\0hello`. Stream, header, and length all pass. The identity gate detects that the requested content has been replaced. The same-length substitution is deliberately chosen to show why counting alone is insufficient.

Finally, compress `blob 5hello`, which has no NUL. There is no reliable header/payload boundary. Reject it at the delimiter check, rather than guessing that the first six or seven bytes must be a header. Headers have variable-length decimal counts, so fixed offsets are not a general parser.

Several checks can fail on one object. You need not promise a particular diagnostic sentence or report every defect. The contract is the observable outcome: failure, a useful nonempty stderr message, and empty stdout.

## A safe experiment without touching any repository

This Python experiment constructs suspicious bytes in memory. It neither edits `.git` nor runs your reader. Its purpose is to expose the evidence a decoder provides, not to supply a complete solution.

```sh
python3 - <<'PY'
import zlib
raw = b"blob 5\0hello"
encoded = zlib.compress(raw)
cases = {
    "complete": encoded,
    "cut short": encoded[:-1],
    "extra byte": encoded + b"X",
    "second stream": encoded + zlib.compress(raw),
}
for label, candidate in cases.items():
    decoder = zlib.decompressobj()
    recovered = decoder.decompress(candidate)
    print(label, "raw matches:", recovered == raw,
          "finished:", decoder.eof,
          "trailing bytes:", len(decoder.unused_data))
PY
```

`python3 -` reads the program from standard input; the shell's quoted `PY` marker encloses that program. `[:-1]` takes every byte except the last. `+` concatenates byte strings. Each case gets a fresh decoder because a decoder carries state about its current stream.

Before running, predict which cases reach completion and which leave trailing bytes. The complete case reaches EOF with zero trailing bytes. The cut-short case cannot reach EOF, even if the recovered representation already matches. The extra-byte case reaches EOF with one unused byte. The second-stream case reaches EOF for the first stream but leaves the entire second stream unused. There is no need to know the exact compressed length to understand why that last result must be rejected. This also explains why an end-of-input condition is not interchangeable with a decoder's end-of-stream condition.

## Delay publication, not just the error message

Picture a pipeline: your reader feeds a second program that saves incoming bytes. If you write `hello` and then discover a hash mismatch, the second program has already received the bytes. Printing an error or exiting 1 does not pull them back. Some consumers inspect exit status; some do not. The reader's promise should not depend on their care.

For these bounded local fixtures, keep the decompressed representation in memory while validating it. Treat it as a candidate, not a result. Locate the payload within it, finish every check, and make the stdout write the final successful action. Rust can borrow a payload slice from the raw buffer; there is no need to clone it. Python can keep bytes throughout. Debugging messages belong on stderr, never between decompressed chunks on stdout.

This design is not a production recipe for unbounded hostile input: a small compressed file can expand dramatically. Resource limits and hostile filesystem handling remain out of scope. Nor does delayed publication make an operating-system output failure reversible. It establishes the promised boundary for rejected object data: no candidate bytes are emitted before validation.

## Integrity is not authenticity

Integrity asks, “Do these bytes satisfy the format and match the identifier I requested?” Authenticity asks, “Who supplied or approved them, and why should I trust that person?” A matching hash answers the first kind of question, not the second. Someone who can replace both an object and the identifier you trust can present a different internally consistent object. SHA-1 also has known collision weaknesses; this exercise uses it for compatibility with the specified Git object format, not as a modern security recommendation.

You now have a strict loose-blob reader, not full Git verification. You have not checked tree relationships, commit signatures, history, packfiles, or authorization. The educational tool deliberately rejects trailing compressed data and malformed headers under its stated contract; do not infer that every Git command reports every malformed file in exactly the same way.

## Predict, then explain

If a malformed `blob 05` object is renamed to its own correct hash, is it repaired? No. Its identity is now consistent with its address, but the header still violates canonical spelling. A hash can identify any byte sequence, including one that your format forbids.

If `hello` becomes `jello` without changing the length, which check notices? Not the length check. With a fresh valid compressed stream and unchanged old address, only the identity comparison distinguishes that replacement after the earlier gates pass. If instead you append bytes after a valid compressed stream, the inner hash remains unchanged; stream-consumption checking is what catches the extra data.

## Hints, full solutions, and a deliberate retry

The assistance commands run from your Temper learner workspace:

```sh
temper hint
temper hint --level 2 --stage s05
temper hint --level 3 --stage s05
temper solution show --stage s05 --profile python
temper solution show --stage s05 --profile rust
```

`temper hint` shows level 1 every time; it does not advance automatically. Request `--level 2` or `--level 3` to receive all hints up to that level. Use the solution command for your chosen profile when you need the complete implementation. Revealing it records assistance and does not overwrite your files. Full solutions are available through the CLI, not hidden in this page. Read the private walkthrough beside the implementation, then close both and explain which invariant each branch protects. Rebuild the missing part yourself and choose a corrupt input that would expose its absence.

## Your implementation contract

Strengthen `cat-file -p`. Before emitting any payload, require exactly one complete zlib stream with no trailing bytes; a header matching `blob (0|[1-9][0-9]*)`; a decimal length equal to the payload byte count; and a SHA-1 digest of the complete decompressed representation equal to the requested identifier. Return exit 1, nonempty stderr and empty stdout on any violation. Validate before writing stdout. This is a deliberately stricter corruption-checking contract for this training tool; it is not a promise to duplicate every error behaviour of Git. Exercise fixtures are bounded local inputs; production decompression limits and hostile filesystem handling are out of scope.

## Work, test, then submit

```sh
temper test
temper submit
```

Keep all earlier valid behavior working. Add an edge case that targets one specific invariant, and be ready to explain why passing the other checks cannot compensate for failing that one.
