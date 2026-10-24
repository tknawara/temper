# Explanation — Write a compressed loose object

## Open the cumulative reference without replacing your work

From the learner workspace, choose one profile:

```sh
temper solution show --stage s03 --profile python
temper solution show --stage s03 --profile rust
```

Revealing a solution records assistance and does not overwrite source files. Without explicit options, the solution command uses the workspace's current stage and profile. For progressive help, `temper hint` always requests level 1, not the next unread hint. `temper hint --level 2 --stage s03` includes levels 1 and 2; request `--level 3` to include all three.

This solution retains both earlier commands and adds `hash-object -w --stdin`. Read the implementation as a sequence of boundaries: raw object construction, identity, optional storage, success output. The same construction must feed both the hash and the compressor.

## The complete sequence and why it is ordered this way

Read stdin as bytes and construct the same header-plus-payload representation as s02. Compute its SHA-1 identifier. In hash-only mode, skip all storage work. In write mode, require `.git/objects` to be a directory, use the first two identifier characters for a child directory and the remaining thirty-eight for the filename, and create the prefix directory as needed. If the destination already exists, do not rewrite it. Otherwise finish zlib compression of the entire representation and write the resulting stream. Print the identifier with LF only after optional storage succeeds.

Computing an identifier alone is not evidence of a successful write. Printing it before `write_object` would leak success-shaped output even when the repository is absent. The missing-repository requirement is precise: exit 1, some diagnostic text on stderr, no stdout. The particular wording of the diagnostic is not part of this contract.

## Python walkthrough

`main` dispatches the three supported command forms. The hash-only form calls `hash_object()` with its default `write=False`; the write form calls `hash_object(write=True)`. The common function reads bytes, calls `object_data`, computes `oid`, optionally calls `write_object`, and finally prints. This structure prevents the two modes from developing different header rules.

`write_object` begins with `Path(".git") / "objects"`. `is_dir()` distinguishes a usable database directory from a missing path or a regular file with the same name. Failure raises `ValueError`, which reaches the outer handler, prints to stderr, and exits 1. There has been no stdout print yet.

The fanout and preservation decisions are:

```python
target = root / oid[:2] / oid[2:]
target.parent.mkdir(parents=True, exist_ok=True)
if not target.exists():
    target.write_bytes(zlib.compress(raw))
```

The slices are characters in the already computed lowercase hexadecimal string, not raw digest bytes. The parent creation is repeatable. The existence condition precedes both compression and writing, so an existing object's byte sequence remains untouched and unnecessary recompression is avoided. `zlib.compress` returns a complete zlib stream; its argument is `raw`, not `payload` and not `oid.encode()`.

Python evaluates the argument to `write_bytes` before performing the file write, so compression completes first. This does not make the subsequent write crash-safe. The outer handler converts filesystem and zlib errors to a diagnostic and nonzero status rather than printing an identifier after failed storage.

## Rust walkthrough

The command matcher calls `hash_object(false)` or `hash_object(true)`. That function shares the s02 byte reading and raw construction, then uses `write_object(&oid, &raw)?` only for the write form. Borrowing lets the storage helper inspect the identifier and raw bytes without taking ownership. The `?` returns immediately if storage fails, before the final `println!`.

`write_object` uses `Path::new(".git/objects")` and rejects a non-directory. It joins `&oid[..2]` to choose the prefix directory and `&oid[2..]` for the filename. Rust string slices require valid character boundaries; these slices are safe because this identifier is generated ASCII hex, not unvalidated user text. `create_dir_all` tolerates the already created fanout directory.

For a missing target, the encoder sequence is:

```rust
let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
encoder.write_all(raw)?;
fs::write(target, encoder.finish()?)?;
```

`ZlibEncoder`, rather than a gzip or raw DEFLATE encoder, chooses the required framing. `write_all` consumes the complete input slice or returns an error. `finish` closes the compressed stream and returns its bytes; it must succeed before `fs::write` receives a buffer. Omitting `finish` can leave an incomplete stream even if all the input was fed to the compressor. `Compression::default()` is one valid choice, not an exact on-disk byte sequence that every implementation must reproduce.

The outer `main` renders errors with `eprintln!` and exits 1. The initializer and hash-only route remain unchanged in behavior, so later functionality does not make earlier commands depend on a repository unexpectedly.

## Work the example backward

For `hello`, the identifier is `b6fc4c620b67d95f953a5c1c1230aaab5db5a1b0`, so the file belongs at `.git/objects/b6/fc4c620b67d95f953a5c1c1230aaab5db5a1b0`. Reading and decompressing it must recover `b"blob 5\0hello"`, twelve bytes. Hashing those twelve bytes recovers the identifier. Hashing only the five payload bytes or the compressed file itself does not implement the required identity rule.

Different zlib levels may produce different valid encodings of those twelve bytes. On a first write, compare decompressed content, not an arbitrary compressor's output. On a repeat write, compare the already existing file before and after: unchanged bytes are now an explicit requirement. These two comparison rules are different because they answer different questions.

## Comparison and retry workflow

Use a disposable scratch repository for storage experiments. Do not replace objects or HEAD in Temper's own workspace. In scratch, initialize, write `hello`, decompress it with an independent zlib reader, and repeat the write. For a sharper preservation case, arrange for the existing file to contain another valid encoding of the same raw object, then confirm your writer leaves it alone. The lesson's read-back example explains each command and expected output.

When comparing against the reference, find the first wrong decision: repository check outside the write branch; path split after four hex characters rather than two; payload-only compression; incomplete stream; unconditional destination opening; or printing before error-prone storage. Fix that boundary, close the solution, and explain why the corrected order satisfies the contract before invoking `temper test` in the learner workspace.

The reference intentionally does not repair corrupt existing objects, defend against simultaneous writers, or provide crash durability. An existence check followed by a write can race. A direct write can be interrupted. Those are real limitations of this educational scope, not reasons to silently add unrelated machinery or claim production-grade guarantees.
