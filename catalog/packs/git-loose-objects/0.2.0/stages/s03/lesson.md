# Write a compressed loose object

## A label is useful only if we can find the envelope again

The last stage calculated the identity of some bytes and then forgot them. That is useful for comparison, but not for recovering a recipe tomorrow. Now we put objects in the database created by `init`. The key idea is to keep two decisions separate: **identity** comes from the complete uncompressed object representation; **storage** uses a compressed encoding of that representation.

Git calls an object stored in its own file a **loose object**. Loose does not mean unchecked or temporary; it means this storage form keeps objects separately rather than combining many into a packfile. Full Git has packfiles and other space-saving machinery. We are building only the loose-object route, which lets us inspect one object at a time.

Keep the envelope metaphor from s02, but do not take it literally: the file on disk is not readable header text with a payload sitting behind it. Both header and payload are compressed together. We must undo compression before we can inspect either.

## From forty characters to a filesystem path

For the five payload bytes `hello`, we already calculated:

```text
identifier: b6fc4c620b67d95f953a5c1c1230aaab5db5a1b0
prefix:     b6
remainder:    fc4c620b67d95f953a5c1c1230aaab5db5a1b0
path:       .git/objects/b6/fc4c620b67d95f953a5c1c1230aaab5db5a1b0
```

Take the first two *hex characters* for the directory name and the remaining thirty-eight for the filename. Do not drop those first two from the identity itself: directory and filename together still spell the full identifier. The split is called **fanout**. Two hex digits have 16 × 16 = 256 possibilities, from `00` to `ff`, so the database can spread filenames across up to 256 directories rather than placing all of them directly under `objects`.

Create only the prefix directory you need. There is no requirement to make 256 empty directories at initialization. Use path-joining operations rather than fragile string assumptions about separators. The identifier here is computed by your own hash library and rendered as lowercase ASCII, so slicing at characters 2 and 40 is well-defined. Later, when identifiers come from user input, you will need a validation boundary before using them as paths.

## Compression changes storage, not identity

**Lossless compression** encodes data so that decompression recovers exactly the original bytes. Some inputs become smaller; very short or incompressible inputs can become larger because the compressed format has overhead. Successful compression does not promise a smaller file.

Git loose objects use a **zlib stream**: a defined wrapper around compressed DEFLATE data, with framing and a checksum. DEFLATE is the compression method. zlib is not the same wrapper as gzip, and a ZIP archive is a different container format that can hold named members. A generic “compress” helper might choose any of these; choose the zlib API deliberately. A `.gz` file renamed to a forty-character identifier does not become a Git object.

The flow forks after building the object representation:

```text
payload: hello
    |
    v
raw object: blob 5 + NUL + hello
    |                         |
    v                         v
SHA-1 -> identifier           zlib compression -> stored file bytes
    |
    v
fanout path selects where those compressed bytes go
```

Hash the raw object, not the compressed bytes. Compression settings and library implementations can encode the same raw data differently. If the compressed encoding determined identity, merely changing compression level could rename an unchanged recipe. Instead, decompressing any valid encoding should recover the same twelve bytes, and hashing those twelve bytes produces the same identifier.

This explains why there is no single “expected compressed hex dump” in this lesson. The invariant is the decoded content, not agreement with one compressor's exact output. Compressing only `hello` is wrong too: it would discard the header, so decompression would not recover the complete Git representation.

## A safe write has an order

Add `-w` to the previous command to request a write:

```sh
printf 'hello' | tinygit hash-object -w --stdin
```

The pipe and `--stdin` mean the same thing as in s02. `-w` means “store the object,” not “use a different hash.” With or without it, the identifier must agree. In write mode, `.git/objects` must already be a directory in the current working directory. Do not helpfully initialize a missing repository: that would hide a wrong working directory and change the contract.

Plan the write as a sequence. Build the raw object and calculate its identifier. For write mode, require the object database, derive the fanout path, and create the missing prefix directory. If the destination already exists, preserve it. Otherwise compress the full raw object, finish the zlib stream, and write those compressed bytes. Only after the required storage work succeeds should stdout announce the identifier.

“Finish” matters for streaming compression libraries. Feeding the last payload byte to an encoder does not necessarily emit its final framing bytes. In Rust, `ZlibEncoder::finish` returns the completed byte buffer and can report an error. In Python, `zlib.compress` returns a completed stream. Do not treat partially produced bytes as a completed object.

This is a sequential exercise, not a production storage engine. Checking existence before writing does not prevent another process from racing between the two steps. A direct file write can leave incomplete data after a crash. Real implementations need stronger publication and durability techniques; those are not additional requirements here. Within the stated scope, avoid needless damage by preserving existing files, completing compression before writing, and not printing a success identifier before a failed write.

## Why the second write should do less work

Same payload, same header, same raw bytes, same identifier, same path. Storing the same content again therefore needs no second object. This is **deduplication**: identical content shares one stored object, even if many filenames might eventually refer to it.

There is an extra preservation rule: leave the existing file's bytes alone. A different compression level could produce an equally valid encoding, but rewriting it would still violate this stage's contract. This rule is stronger than “the second run prints the same hash.” It requires avoiding the overwrite, not merely reproducing a valid object afterward.

What if the existing file is damaged? This stage does not repair or replace it. Integrity checking comes later. Do not turn a write operation into an unrequested repair tool. Preservation and validation answer different questions.

## Store one object and open the envelope

Use the `tinygit` launcher from s01 so your program's location stays absolute while its working directory changes. The Python inspection below works for either implementation; it is an independent reader, not your future `cat-file` command. In the same shell as that launcher, run:

```sh
(
  scratch=$(mktemp -d)
  cd "$scratch" || exit 1
  pwd
  tinygit init
  printf 'hello' | tinygit hash-object -w --stdin
  python3 - <<'PY'
from pathlib import Path
import hashlib
import zlib

path = Path('.git/objects/b6/fc4c620b67d95f953a5c1c1230aaab5db5a1b0')
raw = zlib.decompress(path.read_bytes())
print(repr(raw))
print(len(raw))
print(hashlib.sha1(raw).hexdigest())
PY
)
```

The parentheses isolate the directory change; `mktemp -d` creates a fresh directory; `cd ... || exit 1` stops if entering it fails; and `pwd` shows the scratch location. Never run the initialization or later storage experiments against Temper's own `.git`. The temporary directory remains for inspection.

`python3 -` reads Python program text from stdin. `<<'PY'` is a quoted *here-document*: the shell supplies the lines up to the final `PY` without expanding their contents. This stdin carries the inspection program, not a blob payload. `Path.read_bytes` retrieves the compressed file as bytes; `zlib.decompress` recovers the representation. `repr` prints a readable description, escaping nonprinting NUL as `\x00`, rather than writing raw control bytes to the terminal.

Ignoring the variable scratch path and any unspecified `init` message, the write command and inspection produce these lines:

```text
b6fc4c620b67d95f953a5c1c1230aaab5db5a1b0
b'blob 5\x00hello'
12
b6fc4c620b67d95f953a5c1c1230aaab5db5a1b0
```

Notice that the Python display includes quotes and `b`; those are descriptions, not bytes in the object. Twelve is the uncompressed byte count, not a promise about the compressed file size. The final hash agrees with the path because we hashed the entire decompressed object, not just `hello`.

To explore preservation, stay in a disposable scratch repository and save `path.read_bytes()` before a second identical write, then compare afterward. Comparing before/after bytes is valid here because the rule explicitly says preserve an existing file. Comparing a *new* file with an arbitrarily chosen compressor's output would be too strict. A stronger experiment replaces only this scratch object's encoding with another valid zlib compression level before the second write; TinyGit must leave that encoding alone too.

## Implementation choices and debugging clues

Keep one shared raw-object construction path for hash-only and write modes. If you construct the header twice independently, one branch can accidentally count characters while the other counts bytes. Python can join a `Path` with `oid[:2]` and `oid[2:]`, then use `zlib.compress(raw)`. Rust can join the corresponding string slices and feed `raw` to `flate2::write::ZlibEncoder`. These are building blocks; the staged hints show focused snippets when you want them.

If decompression fails immediately, check for a plain uncompressed file, a gzip wrapper, or an unfinished stream. If decompression yields only the payload, the header was left outside compression. If decompression yields correct bytes but the path is wrong, check that you hashed those raw bytes and split at two hex characters, not two digest bytes. Two digest bytes would occupy four hex characters.

If a missing repository prints an identifier before failing, move success output after storage. Failure here means exit code 1, a nonempty message on stderr, and no stdout. If hash-only mode suddenly fails outside repositories, your repository check escaped the `-w` branch. If a repeat write changes bytes, inspect whether the existence decision happens before opening or truncating the destination.

## Predict, then explain

**Question:** Two zlib streams decompress to exactly `b"blob 5\0hello"` but have different bytes on disk. Must they have different object addresses? May a second write replace the first with the other encoding?

**Answer:** Both belong at the same address because the uncompressed representation determines identity. But a second write must not replace an existing encoding in this exercise: preservation is a separate requirement. This is the difference between “another valid representation exists” and “this operation is allowed to rewrite existing state.”

## Your implementation contract

Add `tinygit hash-object -w --stdin`. Require `.git/objects` to exist. Compute the same identifier as s02. Compress the complete header-plus-payload with zlib and write it to `.git/objects/<first two hex characters>/<remaining 38>`. Print the identifier and LF, exit 0. The compressed byte sequence need not match a particular zlib level; decompressed bytes must match. Preserve an existing object at that identifier. Missing repository returns exit 1, nonempty stderr, and empty stdout. No crash durability or concurrent writer guarantee is claimed by this stage.

## Work, hints, and a full solution

Return to the Temper learner workspace for:

```sh
temper test
temper hint
temper hint --level 2 --stage s03
temper hint --level 3 --stage s03
temper solution show --stage s03 --profile python
temper solution show --stage s03 --profile rust
temper submit
```

`temper hint` always requests level 1 for your current stage; repeated calls do not advance it. `temper hint --level 2 --stage s03` shows hints through level 2, including concrete snippets. `temper hint --level 3 --stage s03` includes all three hints, adding integration and debugging guidance. `--stage s03` selects this stage explicitly. Choose the `solution show` command for your language to see a full cumulative implementation and walkthrough. Without explicit stage or profile options, that command uses your workspace's current stage and profile. Revealing it records assistance but **does not overwrite your files**. Compare the order of operations, then close the solution and explain why the success print comes last. `temper test` checks your current work; `temper submit` records an attempt when ready. Viewing a lesson is not stage advancement.

## Further reading, not required homework

[Pro Git: Git Objects](https://git-scm.com/book/en/v2/Git-Internals-Git-Objects) demonstrates the same header, hashing, fanout, and zlib storage relationship. This chapter supplies everything needed for our deliberately smaller writer.
